//! Read-only Everything IPC. Fetch metadata off the UI thread, retain only the current navigation.
use super::*;
use std::{collections::HashMap, sync::{Mutex, atomic::AtomicU32}, time::{Duration, Instant}};
pub const READY: u32 = WM_APP + 58;
pub fn marker() -> PathBuf { mixed_marker().with_file_name("no-index") }
thread_local! {static USING:std::cell::Cell<Option<bool>>=const{std::cell::Cell::new(None)};}
pub fn using_index()->bool { USING.get().unwrap_or(true) }
pub fn enabled() -> bool { let on=!marker().exists();USING.set(Some(on));on }
pub fn toggle(){flip_marker(&marker());enabled();}
pub fn available() -> bool { enabled() && everything::find("").is_some() }
pub fn windows_folder(h: HWND, dir: &Path) {
    let Some(win) = std::env::var_os("SystemRoot") else { return };
    let mut launch = std::process::Command::new(PathBuf::from(win).join("explorer.exe"));
    if this_pc(dir) { launch.arg("shell:MyComputerFolder"); }
    else if dir.is_absolute() && dir.is_dir() { launch.arg(dir); }
    else { warn(h, "Choose a file system folder to open it in Windows Explorer."); return; }
    if launch.spawn().is_err() { warn(h, "Could not open Windows Explorer."); }
}
fn fetch(q: &str, max: u32, current: impl Fn()->bool) -> Option<(Vec<everything::Hit>,bool)> {
    let (h,_) = everything::find("")?;
    if !everything::loaded(h) { return None; }
    let ipc = everything::Client::new().ok()?;
    let t = Instant::now();
    let mut hits = Vec::new();
    loop {
        if !current() { return None; }
        let off = hits.len() as u32;
        let batch = ipc.search(h,q,off,256.min(max-off),1,true).ok()?;
        let n = batch.rows.len();
        hits.extend(batch.rows);
        if hits.len() >= batch.total as usize { return Some((hits,false)); }
        if n == 0 || hits.len() >= max as usize || t.elapsed() > Duration::from_secs(3) { return Some((hits,true)); }
    }
}
fn on_drive(path:&str, d:char) -> bool {
    path.as_bytes().get(1..3)==Some(b":\\") && (path.as_bytes()[0] as char).eq_ignore_ascii_case(&d)
}
pub fn search(q:&str, drive: Option<char>, current: impl Fn()->bool) -> Option<(Vec<everything::Hit>,bool)> {
    let query = drive.map_or_else(|| q.to_string(), |d| format!("{d}:\\ {q}"));
    let (mut hits,cut) = fetch(&query,2000,current)?;
    hits.retain(|v| Path::new(&v.path).is_absolute() && drive.is_none_or(|d| on_drive(&v.path,d)));
    Some((hits,cut))
}
pub fn within(dir:&Path,q:&str,current:impl Fn()->bool)->Option<(Vec<everything::Hit>,bool)>{
    let base=dir.to_str()?.trim_end_matches('\\');
    let query=format!("\"{base}\\\" {q}");
    let (mut hits,cut)=fetch(&query,2000,current)?;
    let prefix=format!("{}\\",base.to_lowercase());
    hits.retain(|r| r.path.to_lowercase().starts_with(&prefix));
    if hits.is_empty() {None} else {Some((hits,cut))}
}
fn sizes(dir:&Path, current:impl Fn()->bool) -> Option<HashMap<String,u64>> {
    let q = format!("folder: parent:\"{}\"",dir.to_str()?);
    let (hits,_) = fetch(&q,4096,current)?;
    let mut out = HashMap::new();
    for hit in hits {
        let p = Path::new(&hit.path);
        if hit.folder && hit.size >= 0 && p.parent().is_some_and(|x| x.as_os_str().eq_ignore_ascii_case(dir.as_os_str()))
            && let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            out.insert(name.to_owned(),hit.size as u64);
        }
    }
    Some(out)
}
static TICKET: AtomicU32 = AtomicU32::new(0);
struct Batch { era:u32, dir:PathBuf, values:HashMap<String,u64> }
static LAST: Mutex<Option<Batch>> = Mutex::new(None);
pub fn start_sizes(h:HWND, dir:&Path) -> bool {
    if !available() { return false; }
    let era = dir_size_era();
    let ticket = TICKET.fetch_add(1,Relaxed).wrapping_add(1);
    let hw = h as usize;
    let dir = dir.to_path_buf();
    std::thread::spawn(move || {
        let current = || TICKET.load(Relaxed)==ticket && dir_size_era()==era;
        if !current() { return; }
        let values = sizes(&dir, current).unwrap_or_default();
        let mut last = LAST.lock().unwrap();
        if current() {
            *last = Some(Batch{era,dir,values});
            unsafe { PostMessageW(hw as HWND,READY,ticket as usize,0); }
        }
    });
    true
}
pub unsafe fn apply(h:HWND, wp:usize) {
    if TICKET.load(Relaxed) as usize != wp { return; }
    let Some(batch) = LAST.lock().unwrap().take() else { return };
    if batch.era!=dir_size_era() || ui::searching() || batch.dir!=cur_dir() || !enabled() { return; }
    let (list,main,max,missing) = ST.with_borrow_mut(|s| {
        let mut max:Option<u64> = None;
        let mut missing = false;
        for r in s.rows.iter_mut().chain(s.hidden.iter_mut().flatten()).filter(|r| r.dir && !r.hdr) {
            if let Some(&size) = batch.values.get(&r.name) {
                r.size = size;
                max = Some(size.max(max.unwrap_or(0)));
            } else if r.size == SIZE_UNKNOWN { missing=true; }
        }
        (s.list,s.main_list,max,missing)
    });
    revisit::sizes(&batch.dir,&batch.values);
    if let Some(size) = max { unsafe {
        ui::status_dirty(h);
        ui::folder_size_fits(main,size);
        if SORT_COL.load(Relaxed)==3 { SetTimer(h,12,120,None); }
        InvalidateRect(list,ptr::null(),0);
        details::refresh(); }
    }
    if missing && auto_sizes_marker().exists() && !is_drive_root(&batch.dir) { calc_dir_folder_sizes(h,true,Some(AUTO_SIZE_MAX_DIRS)); }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn drive_filter() {
        assert!(on_drive(r"c:\Folder\file.txt",'C'));
        assert!(!on_drive(r"D:\Folder\file.txt",'C'));
        assert!(!on_drive("",'C'));
    }
    #[test] #[ignore="requires local generated benchmark and running Everything Native"]
    fn live() {
        let dir = PathBuf::from(std::env::var_os("XNE_TEST").unwrap());
        assert!(dir.ends_with("XNative-bench-A9C4"));
        for d in [None, Some('C')] {
            let t=Instant::now();
            let (items,cut) = search("ExplorerNative-A9C4-Needle.txt",d,||true).expect("IPC unavailable");
            println!("search {d:?} count {} in {:?}",items.len(),t.elapsed());
            assert!(!cut && items.iter().any(|r| Path::new(&r.path)==dir.join("Folder-01/ExplorerNative-A9C4-Needle.txt") && r.size==128));
        }
        let t=Instant::now();
        let (scoped,cut)=within(&dir,"ExplorerNative-A9C4-Needle.txt",||true).expect("folder search");
        assert!(!cut && scoped.len()==1);
        let (direct,cut)=within(&dir.join("Folder-01"),"ExplorerNative-A9C4-Needle.txt",||true).expect("direct child");
        assert!(!cut && direct.len()==1);
        assert!(within(&dir.join("Folder-02"),"ExplorerNative-A9C4-Needle.txt",||true).is_none());
        let values = sizes(&dir,||true).unwrap();
        println!("folder count {} sample {:?} in {:?}",values.len(),values.get("Folder-01"),t.elapsed());
        for i in 1..=50 { assert_eq!(values.get(&format!("Folder-{i:02}")),Some(&12800)); }
    }
}
