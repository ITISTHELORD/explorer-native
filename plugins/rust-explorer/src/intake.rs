//! New device and download requests add a tab to the current session. In
//! particular, a drive connected while the UI is closed must not erase the
//! user's last window when the newly opened window closes.
use super::*;
use std::sync::OnceLock;
type Target = (PathBuf,Option<String>);
static REQUEST: OnceLock<Vec<Target>> = OnceLock::new();
pub const REUSE:usize = 0x4558_5237;

fn drive_root(s:&str)->Option<PathBuf> {
    let bytes=s.as_bytes();
    if bytes.len()!=3 || !bytes[0].is_ascii_alphabetic() || bytes[1]!=b':' || !matches!(bytes[2],b'/'|b'\\') {return None;}
    Some(format!("{}:\\",(bytes[0] as char).to_ascii_uppercase()).into())
}
/// The associated verb uses "%1\." so a quoted drive root never ends
/// in a backslash escaping its closing quote. Accept local or UNC folders,
/// never switch arguments, device paths, streams, or shell namespace URIs.
fn folder_argument(raw:&str)->Option<PathBuf>{
    let s=raw.strip_suffix(r"\.").unwrap_or(raw);
    let s=if s.len()==2 && s.as_bytes()[1]==b':' {format!("{s}\\")}else{s.to_owned()};
    let s=s.replace('/',r"\");
    let tail=if let Some(net)=s.strip_prefix(r"\\"){
        let mut parts=net.split('\\');
        let host=parts.next()?;
        if host.is_empty() || host=="?" || host=="." || parts.next()?.is_empty(){return None;}
        net
    }else{
        drive_root(s.get(..3)?)?;
        &s[3..]
    };
    if tail.contains([':', '"', '*', '?', '<', '>', '|']) || tail.chars().any(char::is_control)
        || tail.split('\\').any(|v|matches!(v,"."|"..")) {return None;}
    Some(PathBuf::from(s))
}

fn paths(args:&[String])->Option<Vec<Target>>{
    match args.first()?.as_str() {
        "--from-shell" if args.len()==2=>Some(vec![(folder_argument(&args[1])?,None)]),
        "--drive-arrived" if (2..=27).contains(&args.len())=>{
            let mut results=Vec::new();
            for s in args.iter().skip(1){
                let drive=drive_root(s)?;
                if !results.iter().any(|(p,_)|p==&drive){results.push((drive,None));}
            }
            Some(results)
        }
        "--from-jd" if args.len()==2 || (args.len()==3 && args[1]=="--select")=>{
            let value=args.last()?;
            drive_root(value.get(..3)?)?;
            if value[3..].contains([':', '"', '*', '?', '<', '>', '|']) || value.chars().any(char::is_control)
                || value[3..].split(['\\','/']).any(|v|v=="." || v=="..") {return None;}
            let path=PathBuf::from(value);
            if args.len()==3 {Some(vec![(path.parent()?.to_owned(),Some(path.file_name()?.to_str()?.into()))])}
            else {Some(vec![(path,None)])}
        }
        _=>None,
    }
}

pub fn targets()->Option<&'static [Target]>{REQUEST.get().map(Vec::as_slice)}

/// True if the normal startup should continue. An invalid integration
/// command must never turn into a shell namespace operation.
pub fn begin()->bool{
    if !matches!(env::args_os().nth(1).as_deref().and_then(|a|a.to_str()),Some("--drive-arrived"|"--from-jd"|"--from-shell")){return true;}
    let Some(args)=env::args_os().skip(1).map(|a|a.into_string().ok()).collect::<Option<Vec<_>>>() else{return false;};
    let Some(targets)=paths(&args) else{return false;};
    let mut remain=Vec::new();
    for (path,name) in targets {
        if !startup::give(&path,name.as_deref(),REUSE) {remain.push((path,name));}
    }
    if remain.is_empty(){return false;}
    REQUEST.set(remain).is_ok()
}

fn existing<'a>(dirs:impl Iterator<Item=&'a Path>, wanted:&Path)->Option<usize>{
    let key=wanted.as_os_str();
    dirs.enumerate().find_map(|(i,p)| (p==wanted || p.as_os_str().eq_ignore_ascii_case(key)).then_some(i))
}

pub fn merge(dirs:&mut Vec<PathBuf>, arrivals:&[Target])->usize{
    let mut first=None;
    for (dir,_) in arrivals {
        let pos=existing(dirs.iter().map(PathBuf::as_path),dir).unwrap_or_else(||{
            dirs.push(dir.clone());
            dirs.len()-1
        });
        first.get_or_insert(pos);
    }
    first.unwrap_or(0)
}

pub fn reuse(h:HWND,dir:PathBuf,name:Option<String>){
    let found=ST.with_borrow(|st|existing(st.tabs.iter().map(|t|t.dir.as_path()),&dir));
    if let Some(slot)=found{
        if ST.with_borrow(|s|s.active)==slot {load(h,dir.clone());}
        else{tab_select(h,slot);}
    }else{
        let before=ST.with_borrow(|s|s.active);
        tab_new();
        load(h,dir.clone());
        if !cur_dir().as_os_str().eq_ignore_ascii_case(dir.as_os_str()) {
            // The device could have been unplugged before the UI caught up.
            ST.with_borrow_mut(|s|{s.tabs.pop();s.active=before;});
            let tab=ST.with_borrow(|s|s.tab);
            tab_text(tab,before,"",false);
            return;
        }
    }
    if let Some(n)=name {
        if cur_dir().as_os_str().eq_ignore_ascii_case(dir.as_os_str()){select_row(&n);}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(a:&[&str])->Option<Vec<Target>>{paths(&a.iter().map(|v|v.to_string()).collect::<Vec<_>>())}
    #[test]fn ordinary_verb_handles_drive_roots_spaces_and_network_folders(){
        for (src,want) in [(r"D:\\.",r"D:\"),(r"D:\Games, demos\.",r"D:\Games, demos"),
            (r"\\example\shared\.",r"\\example\shared"),(r"C:\a & b\é日\.",r"C:\a & b\é日")]{
            assert_eq!(parse(&["--from-shell",src]).unwrap()[0],(PathBuf::from(want),None));
        }
        for bad in ["shell:AppsFolder",r"\\?\D:\",r"\\.\pipe\something","--desktop",r"C:\a\..\b",r"C:\a:file",r"\\server",r#"D:\foo" --desktop"#]{
            assert!(parse(&["--from-shell",bad]).is_none());
        }
        assert!(parse(&["--from-shell",r"C:\","--select"]).is_none());
    }
    #[test]fn only_drive_roots_can_arrive(){
        let a=parse(&["--drive-arrived","e:\\","G:/","E:/"]).unwrap();
        assert_eq!(a,[(r"E:\".into(),None),(r"G:\".into(),None)]);
        for invalid in ["",r"E:","\u{c0}:/",r"E:\x",r"E:\autorun.exe","shell:ThisPC","--desktop",r"\\host\a"]{
            assert!(parse(&["--drive-arrived",invalid]).is_none());
        }
    }
    #[test]fn download_reveals_are_just_local_paths(){
        let a=parse(&["--from-jd","--select",r"D:\Game captures\Clip, 2.exe"]).unwrap();
        assert_eq!(a,[(r"D:\Game captures".into(),Some("Clip, 2.exe".into()))]);
        assert!(parse(&["--from-jd","D:/one/../escaped"]).is_none());
        assert!(parse(&["--from-jd","--select",r"\\file\folder\game"]).is_none());
        assert!(parse(&["--from-jd","--select",r"C:\a:file"]).is_none());
    }
    #[test]fn cold_request_preserves_tabs_and_reuses_the_existing_destination(){
        let mut tabs=vec![PathBuf::from("C:\\Users"), PathBuf::from("d:\\")];
        let a=parse(&["--drive-arrived","D:\\","Z:\\"]).unwrap();
        assert_eq!(merge(&mut tabs,&a),1);
        assert_eq!(tabs.len(),3);
        assert_eq!(tabs[2],Path::new("Z:\\"));
        assert_eq!(merge(&mut tabs,&a),1);
        assert_eq!(tabs.len(),3);
    }
}
