//! The sign-in shortcut starts the same small listener as this menu.
//! Pausing auto-open never changes Windows AutoPlay or other shell settings.
use super::*;
const LISTENER:&str="Explorer Native Drives.exe";
const CLASS:&str="ExplorerNative.VolumeEvents.2";
const VOLUMES:u32=WM_APP+47;
fn volumes(wnd:HWND,mode:usize)->bool{
    let mut result=0;
    unsafe{SendMessageTimeoutW(wnd,VOLUMES,mode,0,SMTO_ABORTIFHUNG,500,&mut result)!=0 && result==1}
}
fn paused()->PathBuf{mixed_marker().with_file_name("pause-usb")}
fn companion()->Option<PathBuf>{env::current_exe().ok().map(|p|p.with_file_name(LISTENER))}

fn local_window(exe:&Path)->Result<Option<HWND>,()>{
    unsafe {
        let hwnd=FindWindowW(w(CLASS).as_ptr(),ptr::null());
        if hwnd.is_null() {return Ok(None);}
        if !belongs_to(hwnd,exe) {return Err(());}
        Ok(Some(hwnd))
    }
}

pub(crate) fn belongs_to(hwnd:HWND,exe:&Path)->bool{
    use windows_sys::Win32::System::Threading::{OpenProcess,PROCESS_QUERY_LIMITED_INFORMATION,QueryFullProcessImageNameW};
    unsafe {
        let mut pid=0;
        GetWindowThreadProcessId(hwnd,&mut pid);
        if pid==0 {return false;}
        let handle=OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid);
        if handle.is_null(){return false;}
        let mut name=vec![0u16;32768];
        let mut n=name.len() as u32;
        let ok=QueryFullProcessImageNameW(handle,0,name.as_mut_ptr(),&mut n);
        CloseHandle(handle);
        if ok==0{return false;}
        let full=PathBuf::from(String::from_utf16_lossy(&name[..n as usize]));
        full.as_os_str().eq_ignore_ascii_case(exe.as_os_str())
    }
}

fn start(h:HWND,app:&Path){
    let Some(directory)=app.parent() else{return;};
    if !app.is_file() || std::process::Command::new(app).current_dir(directory).spawn().is_err() {
        warn(h,"Keep Explorer Native Drives.exe next to Explorer Native.exe to open external drives automatically.");
    }
}

pub fn menu(h:HWND) {
    let Some(exe)=companion() else {return;};
    let Ok(window)=local_window(&exe) else {
        warn(h,"Another copy of the drive listener is running. Use its matching Explorer Native window to manage it.");
        return;
    };
    let disabled=paused().is_file();
    let listening=window.is_some_and(|wnd|volumes(wnd,0));
    let mut entries=vec![(1,if disabled {"Enable automatic opening"}else{"Turn off automatic opening"})];
    if !disabled {
        entries.push((2,if listening{"Pause until next sign-in"}else{"Resume automatic opening"}));
    }
    entries.push((3,"Show sign-in shortcuts"));
    let choice=unsafe{ribbon::popup(h,&entries)};
    match choice {
        1=>{
            flip_marker(&paused());
            if paused().is_file()==disabled {warn(h,"The external drive preference could not be saved.");return;}
            if let Some(hwnd)=window {volumes(hwnd,if disabled{1}else{2});}
            else if disabled{start(h,&exe);}
        }
        2 if !disabled=>if let Some(hwnd)=window {volumes(hwnd,if listening{2}else{1});}else{start(h,&exe);},
        3=>if let Some(roam)=env::var_os("APPDATA"){
            let folder=PathBuf::from(roam).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
            if folder.is_dir(){tab_insert(h,ST.with_borrow(|s|s.active+1),folder,true);}
            else{warn(h,"No local Startup folder was found.");}
        },
        _=>{}
    }
}
