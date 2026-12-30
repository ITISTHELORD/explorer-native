//! One atomic snapshot per live browser window. An exclusive file handle distinguishes
//! live windows from abandoned snapshots, including after process death or a reboot.
use super::*;
use std::io::{self,Write};
use std::os::windows::fs::OpenOptionsExt;
use std::time::{SystemTime,UNIX_EPOCH};

pub fn storage() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()).map(|p| PathBuf::from(p).join("ExplorerNative"))
}
fn root() -> Option<PathBuf> { storage().map(|p|p.join("Recovery")) }
fn lease(path:&Path) -> io::Result<fs::File> {
    fs::OpenOptions::new().create(true).read(true).write(true).truncate(false)
        .share_mode(0).custom_flags(0x04000000).open(path) // FILE_FLAG_DELETE_ON_CLOSE
}
pub fn atomic(file:&Path, content:&[u8]) -> io::Result<()> {
    let dir=file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let tmp=file.with_extension(format!("write-{}",std::process::id()));
    let mut out=fs::OpenOptions::new().create(true).write(true).truncate(true).open(&tmp)?;
    out.write_all(content)?;
    out.sync_data()?;
    drop(out);
    fs::rename(&tmp,file)
}
#[derive(Clone,Debug,PartialEq)]
struct Saved {
    paths: Vec<PathBuf>, active:usize, placement:String,
}
fn safe_path(p:&Path) -> bool {
    let Some(s)=p.to_str() else {return false};
    (this_pc(p) || p.is_absolute()) && !s.contains(['\0','\r','\n']) && !s.starts_with(r"\\.\")
}
fn encode(v:&Saved)->Option<String> {
    if v.active>=v.paths.len() || v.paths.len()>8192 {return None}
    let mut msg=format!("EN2 {} {}\n{}\n",v.paths.len(),v.active,v.placement);
    for p in &v.paths {
        if !safe_path(p) {return None}
        msg.push_str(p.to_str()?);
        msg.push('\n');
    }
    msg.push_str("END\n");
    (msg.len()<=16*1024*1024).then_some(msg)
}
fn parse(s:&str)->Option<Saved> {
    let mut it=s.lines();
    let mut bits=it.next()?.strip_prefix("EN2 ")?.split_whitespace();
    let n:usize=bits.next()?.parse().ok()?;
    let active=bits.next()?.parse().ok()?;
    if n==0 || n>8192 || active>=n || bits.next().is_some() {return None}
    let placement=it.next()?.to_owned();
    let paths: Vec<_>=it.by_ref().take(n).map(PathBuf::from).collect();
    if paths.len()!=n || !paths.iter().all(|p|safe_path(p)) || it.next()!=Some("END") || it.next().is_some(){return None}
    Some(Saved {paths,active,placement})
}
fn read(p:&Path)->Option<Saved> {
    if fs::metadata(p).ok()?.len()>16*1024*1024 {return None}
    parse(&fs::read_to_string(p).ok()?)
}
struct Window {
    _lease:fs::File, file:PathBuf, previous:Option<Saved>, placement:String,
    retry:PathBuf, signature:Option<u64>, ready:bool, discard:bool,
}
thread_local! { static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) }; }
pub fn enabled()->bool { !mixed_marker().with_file_name("no-recovery").exists() }
fn id()->String {
    format!("{}-{}",SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos(),std::process::id())
}
fn valid_id(id:&str)->bool { !id.is_empty() && id.len()<54 && id.bytes().all(|v|v.is_ascii_digit()||v==b'-') }
fn claim(folder:&Path, key:&str)->Option<Window> {
    if !valid_id(key) {return None}
    let lock=lease(&folder.join(format!("{key}.lock"))).ok()?;
    let file=folder.join(format!("{key}.live"));
    let retry=file.with_extension("loading");
    let previous=read(&file);
    let placement=previous.as_ref().map(|p|p.placement.clone()).unwrap_or_default();
    Some(Window{_lease:lock,file,previous,placement,retry,signature:None,ready:false,discard:false})
}
fn pending(folder:&Path)->impl Iterator<Item=String> {
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| {
        let p=e.path();
        if p.extension()?.to_str()? != "live" {return None}
        let k=p.file_stem()?.to_str()?.to_string();
        valid_id(&k).then_some(k)
    })
}
/// A plain launch resumes the last clean exit and unowned crash files. Explicit paths
/// have their normal meaning. Only numeric snapshot IDs travel on a child command line.
pub fn start()->bool {
    let args:Vec<_>=env::args_os().skip(1).collect();
    let child=args.first().is_some_and(|s|s=="--resume-native");
    if !enabled() {return !child}
    let Some(folder)=root() else {return !child};
    if fs::create_dir_all(&folder).is_err(){return !child}
    let mut guard=None;
    for _ in 0..80 {
        if let Ok(g)=lease(&folder.join("launch.lock")) {guard=Some(g);break}
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if guard.is_none() {return !child}
    let mut saved=None;
    let mut more=Vec::new();
    if child {
        saved=args.get(1).and_then(|a|a.to_str()).and_then(|k|claim(&folder,k));
        if saved.as_ref().is_none_or(|f| f.previous.is_none()){return false}
    } else if args.is_empty() || intake::targets().is_some() {
        let mut active=false;
        for key in pending(&folder) {
            match claim(&folder,&key) {
                Some(w) if w.previous.is_some() => more.push(key),
                None => active=true,
                _=>{}
            }
        }
        let last=folder.join("last.session");
        if !active && read(&last).is_some() {
            if let Some(mut w)=claim(&folder,&id()) {
                if fs::rename(&last,&w.file).is_ok() {
                    w.previous=read(&w.file);
                    w.placement=w.previous.as_ref().map(|p|p.placement.clone()).unwrap_or_default();
                    saved=Some(w);
                }
            }
        }
        if saved.is_none() && let Some(key)=more.pop(){saved=claim(&folder,&key)}
    }
    if saved.is_none() { saved=claim(&folder,&id()); }
    WINDOW.set(saved);
    drop(guard);
    if let Ok(exe)=env::current_exe() {
        for key in more.into_iter().take(31) {
            let _=std::process::Command::new(&exe).args(["--resume-native",&key]).spawn();
        }
    }
    true
}
pub fn placement()->Option<(bool,RECT)> {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect,MONITOR_DEFAULTTONULL};
    let text=WINDOW.with_borrow(|w|w.as_ref().map(|w|w.placement.clone()))?;
    let (max,r)=places::parse_place(&text)?;
    unsafe{(!MonitorFromRect(&r,MONITOR_DEFAULTTONULL).is_null()).then_some((max,r))}
}
pub fn initial()->(PathBuf,Option<String>) {
    let pending=WINDOW.with_borrow_mut(|w|{
        let entry=w.as_mut()?;
        let mut prev=entry.previous.take()?;
        // A crash during restoration must not force a loop opening the same bad folder.
        if entry.retry.exists() || prev.paths[prev.active].to_string_lossy().starts_with(r"\\") {
            prev.paths.insert(0,THIS_PC.into()); prev.active=0;
        }
        let _=fs::write(&entry.retry,b"restoring");
        Some(prev)
    });
    if let Some(incoming)=intake::targets() {
        let mut paths=pending.map(|v|v.paths).unwrap_or_default();
        let active=intake::merge(&mut paths,incoming);
        let dir=paths[active].clone();
        ST.with_borrow_mut(|s|{s.tabs=paths.into_iter().map(Tab::new).collect();s.active=active;});
        return (dir,incoming[0].1.clone());
    }
    let Some(v)=pending else{return window_target()};
    let dir=v.paths[v.active].clone();
    ST.with_borrow_mut(|s|{s.tabs=v.paths.into_iter().map(Tab::new).collect();s.active=v.active;});
    (dir,None)
}
pub fn fallback(h:HWND) {
    if cur_dir().as_os_str().is_empty() {
        ST.with_borrow_mut(|s| {
            if s.tabs.iter().all(|t|!t.dir.as_os_str().is_empty()) {s.tabs.insert(0,Tab::new(THIS_PC.into()));}
            s.active=0;
        });
        load(h,THIS_PC.into());
    }
}
pub fn ready(h:HWND) {
    WINDOW.with_borrow_mut(|w|if let Some(w)=w {w.ready=true;});
    save(h);
    WINDOW.with_borrow(|w|if let Some(w)=w {let _=fs::remove_file(&w.retry);});
}
pub fn discard_on_close() {WINDOW.with_borrow_mut(|w|if let Some(w)=w {w.discard=true;});}
pub fn save(h:HWND) {
    if h.is_null() || !WINDOW.with_borrow(|w|w.as_ref().is_some_and(|w|w.ready && !w.discard)){return}
    let mut wp=WINDOWPLACEMENT{length:size_of::<WINDOWPLACEMENT>() as u32,..Default::default()};
    let placed=unsafe{GetWindowPlacement(h,&mut wp)}!=0;
    WINDOW.with_borrow_mut(|w|{
        let Some(w)=w else{return};
        if placed {
            let r=wp.rcNormalPosition;
            if r.right-r.left>=200 && r.bottom-r.top>=150 && wp.showCmd!=SW_SHOWMINIMIZED as u32 {
                w.placement=format!("{} {} {} {} {}",if wp.showCmd==SW_SHOWMAXIMIZED as u32{"max"}else{"normal"},r.left,r.top,r.right,r.bottom);
            }
        }
        let Some(v)=ST.with(|cell|cell.try_borrow().ok().map(|s|Saved{
            paths:s.tabs.iter().map(|t|t.dir.clone()).collect(),active:s.active,placement:w.placement.clone()
        })) else{return};
        let Some(text)=encode(&v) else{return};
        use std::hash::{Hash,Hasher};
        let mut key=std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut key);
        let sig=key.finish();
        if w.signature!=Some(sig) && atomic(&w.file,text.as_bytes()).is_ok(){w.signature=Some(sig);}
    })
}
pub fn finish(h:HWND) {
    save(h);
    if let Some(w)=WINDOW.take() {
        // A quick look at This PC mustn't replace the last ordinary session.
        // Leave the live journal enabled so an actual crash is still recoverable.
        let empty_shortcut=keyboard_window() && ST.with_borrow(|s|
            s.tabs.len()==1 && this_pc(&s.tabs[0].dir));
        if w.discard || empty_shortcut {let _=fs::remove_file(&w.file);}
        else if w.ready {let _=fs::rename(&w.file,w.file.with_file_name("last.session"));}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn preserves_order_duplicates_and_unicode() {
        let v=Saved{active:2,paths:vec![r"C:\a".into(),r"D:\台本".into(),r"C:\a".into()],placement:"max 5 5 1200 800".into()};
        let s=encode(&v).unwrap();
        assert_eq!(parse(&s),Some(v));
        assert!(parse(s.trim_end_matches("END\n")).is_none());
    }
    #[test] fn rejects_bad_indices_and_commands() {
        for bad in ["EN2 1 4\n\nC:\\\nEND\n","EN2 1 0\n\ncalc.exe\nEND\n","EN2 1 0\n\n..\\foo\nEND\n"] {assert!(parse(bad).is_none())}
        assert!(!valid_id("../launch"));assert!(valid_id("1172-12"));
    }
    #[test] fn only_one_live_owner() {
        let root=env::temp_dir().join(id());
        fs::create_dir_all(&root).unwrap();
        let a=claim(&root,"10").unwrap();assert!(claim(&root,"10").is_none());
        drop(a);assert!(claim(&root,"10").is_some());let _=fs::remove_dir(&root);
    }
}
