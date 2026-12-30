//! Read-only blocker reporting through Windows Restart Manager. Never ends another process.
use super::*;
use windows_sys::Win32::System::RestartManager::*;
struct Handle(u32);
impl Drop for Handle {fn drop(&mut self){unsafe{RmEndSession(self.0);}}}
fn query(paths:&[PathBuf])->Result<Vec<(u32,String)>,u32>{
    if paths.is_empty() || paths.len()>256 {return Err(ERROR_INVALID_PARAMETER)}
    let files:Vec<Vec<u16>>=paths.iter().map(|p|w(&p.to_string_lossy())).collect();
    let pointers:Vec<_>=files.iter().map(|s|s.as_ptr()).collect();
    unsafe{
        let mut key=[0u16;33];
        let mut handle=0;
        let result=RmStartSession(&mut handle,0,key.as_mut_ptr());
        if result!=0{return Err(result)}
        let _owned=Handle(handle);
        let rc=RmRegisterResources(handle,pointers.len() as u32,pointers.as_ptr(),0,ptr::null(),0,ptr::null());
        if rc!=0{return Err(rc)}
        let mut list=vec![RM_PROCESS_INFO::default();8];
        for _ in 0..4 {
            let (mut need,mut count,mut why)=(0,list.len() as u32,0);
            let rc=RmGetList(handle,&mut need,&mut count,list.as_mut_ptr(),&mut why);
            if rc==ERROR_MORE_DATA && need<=4096 {list.resize(need as usize,RM_PROCESS_INFO::default());continue}
            if rc!=0{return Err(rc)}
            return Ok(list.into_iter().take(count as usize).map(|p|{
                let len=p.strAppName.iter().position(|v|*v==0).unwrap_or(p.strAppName.len());
                (p.Process.dwProcessId,String::from_utf16_lossy(&p.strAppName[..len]))
            }).collect())
        }
    }
    Err(ERROR_MORE_DATA)
}
pub fn show(h:HWND,paths:&[PathBuf]){
    if paths.len()>256 || paths.iter().any(|p|!p.is_file()) {warn(h,"Select up to 256 individual files. For a busy folder choose the files inside it.");return}
    let paths=paths.to_vec();let hwnd=h as usize;
    std::thread::spawn(move||{
        let msg=match query(&paths) {
            Ok(apps) if apps.is_empty()=>"Windows reported no applications using these files.".to_string(),
            Ok(apps)=>format!("Windows reported these applications\n\n{}\n\nSave your work before closing an application.",apps.iter().map(|(id,name)|format!("{name}  (PID {id})")).collect::<Vec<_>>().join("\n")),
            Err(code)=>format!("Windows could not check the files ({code})."),
        };
        unsafe{
            let mut pid=0;
            GetWindowThreadProcessId(hwnd as HWND,&mut pid);
            if pid==std::process::id(){MessageBoxW(hwnd as HWND,w(&msg).as_ptr(),w("In use by").as_ptr(),MB_OK|MB_ICONINFORMATION);}
        }
    });
}
#[cfg(test)] mod tests{
    #[test] fn no_resource(){assert!(super::query(&[]).is_err());}
    #[test] #[ignore="uses Windows Restart Manager with the test executable"]
    fn running_image(){let apps=super::query(&[std::env::current_exe().unwrap()]).unwrap();assert!(apps.iter().any(|(pid,_)|*pid==std::process::id()));}
}
