//! Bounded, per-window cache for larger local folders. Metadata only, never thumbnails.
use super::*;
use std::time::{Duration,Instant};
use std::collections::{VecDeque,HashMap};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::WaitForSingleObject;
const MAX_BYTES:usize=1536*1024;
const MAX_FOLDERS:usize=3;
pub struct Watch(HANDLE);
impl Watch {
    pub fn start(dir:&Path)->Option<Self>{
        if !dir.is_absolute() || dir.to_string_lossy().starts_with(r"\\") { return None }
        let root:PathBuf=dir.components().take(2).collect();
        unsafe {
            if GetDriveTypeW(w(&root.to_string_lossy()).as_ptr())!=3 {return None}
            let flags=FILE_NOTIFY_CHANGE_FILE_NAME|FILE_NOTIFY_CHANGE_DIR_NAME|FILE_NOTIFY_CHANGE_LAST_WRITE|
                FILE_NOTIFY_CHANGE_SIZE|FILE_NOTIFY_CHANGE_ATTRIBUTES|FILE_NOTIFY_CHANGE_SECURITY;
            let h=FindFirstChangeNotificationW(w(&dir.to_string_lossy()).as_ptr(),0,flags);
            (h!=INVALID_HANDLE_VALUE && !h.is_null()).then(||Self(h))
        }
    }
    pub(super) fn quiet(&self)->bool {unsafe{WaitForSingleObject(self.0,0)==WAIT_TIMEOUT}}
}
impl Drop for Watch{
    fn drop(&mut self){unsafe{FindCloseChangeNotification(self.0);}}
}
// Wait in the normal window thread. No per-tab worker, and no timer on
// quiet local folders. Cache invalidation owns independent one-shot handles.
thread_local! {
    static CURRENT: RefCell<Option<Watch>> = const { RefCell::new(None) };
    static PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}
pub fn pending() -> bool { PENDING.get() }
pub fn arm(h: HWND, watch: Option<Watch>) {
    PENDING.set(false);
    let fallback = watch.is_none();
    CURRENT.set(watch);
    unsafe {
        KillTimer(h, 11);
        if fallback { SetTimer(h, 11, 1500, None); }
    }
}
pub fn acknowledge(h: HWND) {
    if !PENDING.replace(false) { return; }
    LAST.set(Some(Instant::now()));
    unsafe {
        KillTimer(h, 11);
        if !CURRENT.with_borrow(|slot|slot.as_ref().is_some_and(|v| FindNextChangeNotification(v.0)!=0)) {
            arm(h,None);
        }
    }
}
pub unsafe fn next(h: HWND, msg: &mut MSG) -> bool { unsafe {
    loop {
        if h.is_null() || pending() || CURRENT.with_borrow(Option::is_none) {
            return GetMessageW(msg, ptr::null_mut(), 0, 0) > 0;
        }
        // Peek may dispatch a sent message which navigates the window. Only
        // take a copy of the active handle after all such dispatches.
        if PeekMessageW(msg, ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            return msg.message != WM_QUIT;
        }
        let Some(event) = CURRENT.with_borrow(|s|s.as_ref().map(|v|v.0)) else {continue};
        match MsgWaitForMultipleObjectsEx(1,&event,u32::MAX,QS_ALLINPUT,MWMO_INPUTAVAILABLE) {
            WAIT_OBJECT_0 => {
                // Debounce bursts and cap repeated full scans of changing files.
                let ms = if LAST.get().is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {1500} else {220};
                if SetTimer(h,11,ms,None)==0 {arm(h,None)} else {PENDING.set(true)}
            }
            WAIT_FAILED => arm(h,None),
            _ => {}
        }
    }
}}

#[derive(Clone,Copy,PartialEq)]
struct Options{hidden:bool,group:bool,mix:bool,column:usize,asc:bool}
fn options(group:bool)->Options{
    Options{hidden:SHOW_HIDDEN.load(Relaxed),group,mix:views::mixed(),column:SORT_COL.load(Relaxed),asc:SORT_ASC.load(Relaxed)}
}
struct Page {
    dir:PathBuf, rows:Vec<Row>,watch:Watch,bytes:usize,stamp:Instant, options:Options,
}
impl Page{
    fn usable(&self)->bool{ self.stamp.elapsed()<Duration::from_secs(90) && self.watch.quiet() }
}
thread_local!{static PAGES:RefCell<VecDeque<Page>>=const{RefCell::new(VecDeque::new())};}
pub fn forget(dir:&Path){PAGES.with_borrow_mut(|pages|pages.retain(|p|p.dir!=dir));}
pub fn get(dir:&Path,group:bool)->Option<Vec<Row>>{
    PAGES.with_borrow_mut(|pages|{
        pages.retain(Page::usable);
        let i=pages.iter().position(|p|p.dir==dir && p.options==options(group))?;
        let p=pages.remove(i)?;
        let mut rows=p.rows.clone();
        let valid=p.watch.quiet();
        if !valid{return None}
        pages.push_front(p);
        fill_known_sizes(dir,&mut rows);
        Some(rows)
    })
}
pub fn keep(dir:&Path,group:bool,rows:&[Row],watch:Watch) {
    if rows.len()<384 || !watch.quiet(){return}
    let bytes=rows.iter().map(|r|size_of::<Row>()+r.name.len()+16).sum::<usize>();
    if bytes>MAX_BYTES{return}
    PAGES.with_borrow_mut(|pages|{
        pages.retain(|p|p.dir!=dir && p.usable());
        while pages.len()>=MAX_FOLDERS || pages.iter().map(|p|p.bytes).sum::<usize>()+bytes>MAX_BYTES {
            pages.pop_back();
        }
        pages.push_front(Page{dir:dir.into(),rows:rows.to_vec(),watch,bytes,stamp:Instant::now(),options:options(group)});
    });
}
// Folder sizes come from the index. Show the previous response immediately and refresh in the background.
pub fn sizes(dir:&Path,values:&HashMap<String,u64>){
    PAGES.with_borrow_mut(|pages|{
        if let Some(p)=pages.iter_mut().find(|p|p.dir==dir && p.usable()){
            for r in p.rows.iter_mut().filter(|r|r.dir){
                r.size=values.get(&r.name).copied().unwrap_or(SIZE_UNKNOWN);
            }
            if p.options.column==3 {sort_rows(&mut p.rows,3,p.options.asc,p.options.group);}
        }
    });
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn skips_small_pages_and_invalidates_writes(){
        let folder=env::temp_dir().join(format!("visit-test-{}",std::process::id()));
        fs::create_dir(&folder).unwrap();
        let f=folder.join("doc.txt");
        fs::write(&f,"1").unwrap();
        let watch=Watch::start(&folder).unwrap();
        let rows=vec![row("doc.txt".into(),None);512];
        keep(&folder,false,&rows[..2],watch);
        assert!(get(&folder,false).is_none());
        keep(&folder,false,&rows,Watch::start(&folder).unwrap());
        assert_eq!(get(&folder,false).unwrap().len(),512);
        assert!(get(&folder,true).is_none());
        fs::write(&f,"different size").unwrap();
        for _ in 0..50 {
            if get(&folder,false).is_none(){break}
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(get(&folder,false).is_none());
        fs::remove_file(f).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}
