//! Explicit, one-shot path reveal. No clipboard subscription and no shell execution.
use super::*;

fn copied_path()->Option<String>{
    use windows::Win32::{Foundation::HGLOBAL,System::{DataExchange::*,Memory::*,Ole::CF_UNICODETEXT}};
    struct Close;
    impl Drop for Close { fn drop(&mut self){unsafe {let _=CloseClipboard();}}}
    unsafe {
        OpenClipboard(None).ok()?;
        let _close=Close;
        let mem=HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
        let count=(GlobalSize(mem)/2).min(32769);
        if count==0{return None}
        let ptr=GlobalLock(mem) as *const u16;
        if ptr.is_null(){return None}
        let chars=std::slice::from_raw_parts(ptr,count);
        let result=chars.iter().position(|&c|c==0).and_then(|n|String::from_utf16(&chars[..n]).ok());
        let _=GlobalUnlock(mem);
        result
    }
}
fn local(raw:&str)->Option<PathBuf>{
    let s=raw.trim();
    let s=s.strip_prefix('"').and_then(|v|v.strip_suffix('"')).unwrap_or(s);
    let s=s.replace('/',"\\");
    let b=s.as_bytes();
    if b.len()<3 || !b[0].is_ascii_alphabetic() || &b[1..3]!=b":\\" ||
        s[3..].contains([':', '"','*','?','<','>','|']) || s.chars().any(char::is_control) ||
        s[3..].split('\\').any(|seg| matches!(seg,"."|"..")) {return None}
    Some(PathBuf::from(s))
}
fn destination(p:PathBuf)->Option<(PathBuf,Option<String>)>{
    let metadata=fs::symlink_metadata(&p).ok()?;
    if metadata.is_dir() && !metadata.is_symlink() {return Some((p,None))}
    Some((p.parent()?.into(),Some(p.file_name()?.to_str()?.into())))
}
pub fn run(h:HWND){
    let Some(path)=copied_path().and_then(|s|local(&s)) else{
        warn(h,"Copy one full local Windows path, then choose Reveal copied path. No file was opened.");return
    };
    let root:PathBuf=path.components().take(2).collect();
    let kind=unsafe {windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(w(&root.to_string_lossy()).as_ptr())};
    if !matches!(kind,2|3|5|6) {warn(h,"Use a local drive for Reveal copied path.");return}
    let Some((dir,name))=destination(path) else {warn(h,"The copied path is unavailable. Check that the item is still on this PC.");return};
    // Do not feed clipboard text to the address-bar command parser, ShellExecute or a file association.
    load(h,dir.clone());
    if !cur_dir().as_os_str().eq_ignore_ascii_case(dir.as_os_str()){warn(h,"The containing folder could not be opened.");return}
    if let Some(name)=name {
        select_row(&name);
        if ST.with_borrow(|st|!st.rows.iter().any(|r|!r.hdr && r.name.eq_ignore_ascii_case(&name))){
            warn(h,"The folder opened but the file is hidden or filtered. Check View → Hidden.");return
        }
    }
    unsafe { SetFocus(ST.with_borrow(|st|st.list)); }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn only_plain_local_paths(){
        for raw in [r"\\example\etc",r"\\?\D:\file",r"cmd /c echo", "https://example.org", "D:\\a\nD:\\b",r"C:\a:stream",r"C:\..\temp",r"C:relative"]{
            assert!(local(raw).is_none());
        }
        assert_eq!(local(r#""D:\Folder one\sample & text.exe""#),Some(PathBuf::from(r"D:\Folder one\sample & text.exe")));
        assert_eq!(local("D:/a/b.txt"),Some(PathBuf::from(r"D:\a\b.txt")));
    }
    #[test] fn file_is_selected_not_launched(){
        let exe=env::current_exe().unwrap();
        let dir=exe.parent().unwrap().to_path_buf();
        assert_eq!(destination(exe.clone()),Some((dir.clone(),Some(exe.file_name().unwrap().to_str().unwrap().into()))));
        assert_eq!(destination(dir.clone()),Some((dir,None)));
    }
}
