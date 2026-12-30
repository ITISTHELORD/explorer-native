//! Selection-only handoff. Run as a short-lived, non-UI child. This process
//! cannot close a window. The listener owns the creation and interaction checks.
//! Only the specified HWND is asked about its selection, never an old folder.
use super::*;
use std::time::{Duration,Instant};
use windows::{core::Interface,Win32::{
    System::{Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_LOCAL_SERVER,COINIT_APARTMENTTHREADED},Variant::VARIANT},
    UI::Shell::{Folder2,IWebBrowser2,IShellFolderViewDual,IShellWindows,ShellWindows}
}};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo,LASTINPUTINFO};

pub const CONFIRM:usize=0x4558_5238;
pub const CONFIRMED:i32=38;

// A reply of 1 means the actual view already highlights this exact item.
// A successful spawn, queued WM_TAB or matching title is never sufficient.
pub fn confirmed(h:HWND,packet:&str)->bool{
    let Some((folder,leaf))=packet.strip_suffix('\0').and_then(|s|s.split_once('\0')) else{return false;};
    if leaf.is_empty() || leaf.contains(['\0','\\','/']) || unsafe{IsWindowVisible(h)}==0
        || unsafe{IsIconic(h)}!=0 || !cur_dir().as_os_str().eq_ignore_ascii_case(Path::new(folder).as_os_str()){return false;}
    let list=ST.with_borrow(|st|st.list);
    if list.is_null() || unsafe{IsWindowVisible(list)}==0{return false;}
    unsafe{
        if SendMessageW(list,LVM_GETSELECTEDCOUNT,0,0)!=1{return false;}
        let idx=SendMessageW(list,LVM_GETNEXTITEM,usize::MAX,LVNI_SELECTED as isize);
        ST.with_borrow(|st|st.rows.get(idx as usize).is_some_and(|row|row.name==leaf))
    }
}
fn check(dir:&Path,name:&str)->bool{
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    let Ok(exe)=env::current_exe() else{return false;};
    let class=w("ExplorerNative");
    let payload=w(&format!("{}\0{}",dir.display(),name));
    let msg=COPYDATASTRUCT{dwData:CONFIRM,cbData:(payload.len()*2) as u32,lpData:payload.as_ptr() as *mut _};
    unsafe{
        let mut h=ptr::null_mut();
        loop{
            h=FindWindowExW(ptr::null_mut(),h,class.as_ptr(),ptr::null());
            if h.is_null(){return false;}
            if !drive_options::belongs_to(h,&exe){continue;}
            let mut answer=0;
            if SendMessageTimeoutW(h,WM_COPYDATA,0,&msg as *const _ as isize,SMTO_ABORTIFHUNG|SMTO_BLOCK,125,&mut answer)!=0 && answer==1{return true;}
        }
    }
}
pub fn local_target(dir:&Path,path:&Path)->bool{
    let Some(base)=dir.to_str() else{return false;};
    let raw=base.as_bytes();
    if raw.len()<3 || !raw[0].is_ascii_alphabetic() || raw[1..3]!=*b":\\" || !path.is_absolute(){return false;}
    let Some(leaf)=path.file_name().and_then(|s|s.to_str()) else{return false;};
    path.parent().is_some_and(|p|p.as_os_str().eq_ignore_ascii_case(dir.as_os_str())) &&
        !leaf.is_empty() && !leaf.contains([':', '"', '\\', '/', '*','?', '<','>','|']) &&
        !leaf.chars().any(char::is_control) && !base[2..].contains([':', '"', '*', '?', '<', '>', '|']) &&
        !base.chars().any(char::is_control) && !base[2..].split('\\').any(|p|matches!(p,"."|".."))
}
fn selected(shell:&IShellWindows,h:HWND)->Option<PathBuf>{
    unsafe{
        let count=shell.Count().ok()?;
        if !(1..=192).contains(&count){return None;}
        let mut target=None;
        for i in (0..count).rev(){
            let Ok(item)=shell.Item(&VARIANT::from(i)) else{continue};
            let Ok(browser)=item.cast::<IWebBrowser2>() else{continue};
            if browser.HWND().ok().is_none_or(|x|x.0!=h as isize){continue;}
            if target.is_some(){return None;} // multiple registered views
            target=Some(browser);
        }
        let view=target?.Document().ok()?.cast::<IShellFolderViewDual>().ok()?;
        let items=view.SelectedItems().ok()?;
        if items.Count().ok()?!=1{return None;}
        let folder=view.Folder().ok()?.cast::<Folder2>().ok()?.Self_().ok()?;
        if !folder.IsFileSystem().ok()?.as_bool(){return None;}
        let dir=PathBuf::from(folder.Path().ok()?.to_string());
        let item=items.Item(&VARIANT::from(0)).ok()?;
        if !item.IsFileSystem().ok()?.as_bool(){return None;}
        let path=PathBuf::from(item.Path().ok()?.to_string());
        if !local_target(&dir,&path) || !path.is_file(){return None;}
        Some(path)
    }
}
fn quiet(stamp:u32)->bool{
    let mut last=LASTINPUTINFO{cbSize:size_of::<LASTINPUTINFO>() as u32,dwTime:0};
    unsafe{GetLastInputInfo(&mut last)!=0 && last.dwTime==stamp}
}
fn route(h:HWND,stamp:u32,qa:bool)->Option<()>{
    let exe=env::current_exe().ok()?;
    let since=Instant::now();
    let shell:IShellWindows=unsafe{CoCreateInstance(&ShellWindows,None,CLSCTX_LOCAL_SERVER)}.ok()?;
    let path=loop{
        if since.elapsed()>Duration::from_millis(1750) || !quiet(stamp) || unsafe{IsWindow(h)}==0{return None;}
        if let Some(path)=selected(&shell,h){break path;}
        std::thread::sleep(Duration::from_millis(85));
    };
    if qa && !path.starts_with(exe.parent()?.join("location-test")){return None;}
    std::thread::sleep(Duration::from_millis(90));
    if !quiet(stamp) || selected(&shell,h)?!=path || !quiet(stamp){return None;}
    let (parent,leaf)=(path.parent()?,path.file_name()?.to_str()?);
    if !check(parent,leaf){
        if !quiet(stamp){return None;}
        std::process::Command::new(&exe).args(["--from-jd","--select"]).arg(&path).current_dir(exe.parent()?).spawn().ok()?;
        loop{
            if since.elapsed()>Duration::from_millis(3300) || !quiet(stamp){return None;}
            std::thread::sleep(Duration::from_millis(65));
            if check(parent,leaf){break;}
        }
    }
    (quiet(stamp) && selected(&shell,h)?==path && quiet(stamp) && check(parent,leaf)).then_some(())
}
pub fn request()->i32{
    let mut args=env::args().skip(2);
    let Some(raw)=args.next().and_then(|v|v.parse::<usize>().ok()) else{return 1;};
    let Some(stamp)=args.next().and_then(|v|v.parse::<u32>().ok()) else{return 1;};
    let qa=args.next().as_deref()==Some("generated-only");
    let h=raw as HWND;
    if h.is_null() || !quiet(stamp){return 1;}
    // Slow or unavailable Explorer COM servers cannot stall the listener.
    let _=std::thread::Builder::new().stack_size(96*1024).spawn(||{
        std::thread::sleep(Duration::from_secs(6));std::process::exit(1);
    });
    if unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)}.is_err(){return 1;}
    let completed=route(h,stamp,qa).is_some();
    unsafe{CoUninitialize();}
    if completed{CONFIRMED}else{1}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn only_exact_local_filesystem_children(){
        let dir=Path::new(r"D:\Test");
        assert!(local_target(dir,Path::new(r"d:\Test\clip [2] &.exe")));
        for bad in [r"D:\Test",r"D:\Other\doc",r"D:\Test\sub\clip",r"D:\Test\a:ads",r"\\server\share\a","shell:AppsFolder"]{
            assert!(!local_target(dir,Path::new(bad)));
        }
        for dir in [r"\\?\D:\Test",r"\\server\share",r"C:\a\..\Data"]{
            assert!(!local_target(Path::new(dir),&Path::new(dir).join("photo.jpg")));
        }
    }
}
