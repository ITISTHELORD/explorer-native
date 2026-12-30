//! Read-only mount metadata. Never enumerate files or interpret AutoRun data.
use super::arrivals::{self, Probe};
use std::{mem::{size_of,offset_of},ptr::{null,null_mut}};
use windows_sys::Win32::{
    Foundation::{CloseHandle,INVALID_HANDLE_VALUE},
    Storage::FileSystem::*,
    System::{IO::DeviceIoControl, Ioctl::*, WindowsProgramming::{DRIVE_FIXED,DRIVE_REMOVABLE}},
};

fn eligible(kind:u32,bus:Option<i32>)->Probe{
    if !matches!(kind,DRIVE_FIXED|DRIVE_REMOVABLE){return Probe::Ignore;}
    match bus {
        Some(b) if [BusTypeVirtual,BusTypeFileBackedVirtual,BusTypeiScsi,BusTypeSpaces].contains(&b)=>Probe::Ignore,
        Some(b) if [BusTypeUsb,BusTypeSd,BusTypeMmc,BusType1394].contains(&b)=>Probe::External,
        _ if kind==DRIVE_REMOVABLE=>Probe::External,
        Some(b) if b!=BusTypeUnknown=>Probe::Ignore,
        _=>Probe::Later,
    }
}

fn bus(volume:&str)->Option<i32>{
    let name=super::wide(&format!(r"\\.\{}", &volume[..2]));
    unsafe {
        // No access to volume contents is requested. Query the public storage descriptor.
        let h=CreateFileW(name.as_ptr(),0,FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE,
            null(),OPEN_EXISTING,0,null_mut());
        if h==INVALID_HANDLE_VALUE{return None;}
        let query=STORAGE_PROPERTY_QUERY{PropertyId:StorageDeviceProperty, QueryType:PropertyStandardQuery, ..Default::default()};
        let mut data=[0u32;1024];
        let mut size=0;
        let ok=DeviceIoControl(h,IOCTL_STORAGE_QUERY_PROPERTY,(&query as *const STORAGE_PROPERTY_QUERY).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,data.as_mut_ptr().cast(),size_of::<[u32;1024]>() as u32,
            &mut size,null_mut());
        CloseHandle(h);
        let at=offset_of!(STORAGE_DEVICE_DESCRIPTOR,BusType);
        if ok==0||size<(at+4) as u32||data[1]<(at+4) as u32{return None;}
        Some(data[at/4] as i32)
    }
}

pub fn probe(index:u8)->Probe {
    let root=arrivals::root(index);
    let drive=super::wide(&root);
    let kind=unsafe{GetDriveTypeW(drive.as_ptr())};
    if kind<=1 {return Probe::Later;}
    if kind!=DRIVE_FIXED && kind!=DRIVE_REMOVABLE {return Probe::Ignore;}
    // A drive-letter alias (SUBST) isn't a newly mounted volume.
    let mut dest=[0u16;512];
    let short=super::wide(&root[..2]);
    if unsafe{QueryDosDeviceW(short.as_ptr(),dest.as_mut_ptr(),dest.len() as u32)}==0 {return Probe::Later;}
    if dest.starts_with(&[92,63,63,92]) {return Probe::Ignore;}
    match eligible(kind,bus(&root)) {
        Probe::External=>{
            let mut total=0;
            if unsafe{GetDiskFreeSpaceExW(drive.as_ptr(),null_mut(),&mut total,null_mut())}==0 || total==0 {
                Probe::Later
            } else {Probe::External}
        }
        other=>other,
    }
}

#[cfg(test)]mod tests{
    use super::*;
    #[test] fn usb_ssds_and_removable_media(){
        for bus in [BusTypeUsb,BusTypeSd,BusTypeMmc,BusType1394] {
            assert_eq!(eligible(DRIVE_FIXED,Some(bus)),Probe::External);
        }
        assert_eq!(eligible(DRIVE_REMOVABLE,None),Probe::External);
        assert_eq!(eligible(DRIVE_FIXED,None),Probe::Later);
    }
    #[test] fn never_auto_browse_network_optical_ram_virtual_or_internal(){
        for kind in [0,1,4,5,6,9] {assert_eq!(eligible(kind,Some(BusTypeUsb)),Probe::Ignore);}
        for bus in [BusTypeVirtual,BusTypeFileBackedVirtual,BusTypeSata,BusTypeNvme,BusTypeiScsi,BusTypeSpaces,BusTypeAta] {
            assert_eq!(eligible(DRIVE_FIXED,Some(bus)),Probe::Ignore);
        }
    }
}
