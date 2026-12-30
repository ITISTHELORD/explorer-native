//! Native delayed hover card. No timer while idle and no item IO on the UI thread.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::cell::Cell;
use std::sync::{Mutex,OnceLock,mpsc::{self,SyncSender}};
use windows_sys::Win32::Graphics::Gdi::*;
use ui::{sc,fill,font,text,pal,mix,ui_face};

pub const READY:u32=WM_APP+66;
const RETIRE:usize=0x4654;
const DELAY:u32=600;
type Displayed=(usize,u32,(i32,i32));
type Fields=Vec<(&'static str,String)>;
struct Picture {handle:isize,width:i32,height:i32}
impl Drop for Picture{
    fn drop(&mut self){unsafe{DeleteObject(self.handle as _);}}
}
impl Picture {
    fn request(path:&Path,px:i32)->Option<Self>{
        if !details::is_picture(path) || preview::off_marker().exists() {return None}
        let m=fs::symlink_metadata(path).ok()?;
        if !m.is_file() || m.file_attributes()&(0x400|0x1000|0x40000|0x400000)!=0{return None}
        let handle=sh::hover_image(path,px)?;
        let mut picture=Self{handle,width:0,height:0};
        let mut bm=BITMAP::default();
        if unsafe{GetObjectW(handle as _,size_of::<BITMAP>() as i32,&mut bm as *mut _ as _)}==0 || bm.bmWidth<=0 || bm.bmHeight<=0{return None}
        picture.width=bm.bmWidth;
        picture.height=bm.bmHeight;
        Some(picture)
    }
    fn height_for(&self,available:i32)->i32{
        (self.height as i64*available.max(1) as i64/self.width as i64).min(self.height as i64).min(sc(326) as i64) as i32
    }
}
struct Card { title:String, fields:Fields, pos:POINT, picture:Option<Picture> }
struct Answer{ id:usize,fields:Fields,picture:Option<Picture> }
struct Query { id:usize, host:usize, path:PathBuf, px:i32 }
static JOB:Mutex<Option<Query>>=Mutex::new(None);
static DONE:Mutex<Option<Answer>>=Mutex::new(None);
static REQUEST:AtomicUsize=AtomicUsize::new(0);
thread_local!{
    static ON:Cell<bool>=const{Cell::new(true)};
    static LEAVE:Cell<usize>=const{Cell::new(0)};
    static ARMED:Cell<Option<(usize,u32,std::time::Instant)>>=const{Cell::new(None)};
    static VISIBLE:Cell<Option<Displayed>>=const{Cell::new(None)};
    static WINDOW:Cell<usize>=const{Cell::new(0)};
    static CONTENT:RefCell<Option<Card>>=const{RefCell::new(None)};
}

fn marker()->PathBuf {mixed_marker().with_file_name("no-hover-info")}
pub fn init(){ON.set(!marker().exists())}
pub fn enabled()->bool {ON.get()}
pub fn toggle(){
    cancel();
    flip_marker(&marker());
    init();
    let (main,group)=ST.with_borrow(|st|(st.main_list,st.glist));
    for list in [main,group] { suppress_label(list); }
}
pub fn suppress_label(list:HWND){
    let tip=put(list,LVM_GETTOOLTIPS,0,0) as HWND;
    if !tip.is_null() {put(tip,TTM_ACTIVATE,0,0);}
}
// Windows tracks the dwell rectangle. One registration covers a whole
// pass through the list. Neither the file nor the row is queried here.
fn flags(want_card:bool,leave:bool)->u32 {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE,TME_HOVER};
    (if leave {TME_LEAVE} else {0}) | (if want_card {TME_HOVER} else {0})
}
fn track(list:HWND,flags:u32)->bool{
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TRACKMOUSEEVENT,TrackMouseEvent};
    let mut t=TRACKMOUSEEVENT{cbSize:size_of::<TRACKMOUSEEVENT>() as u32,dwFlags:flags,hwndTrack:list,dwHoverTime:DELAY};
    unsafe{TrackMouseEvent(&mut t)!=0}
}
fn disarm(){
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_CANCEL,TME_HOVER};
    if let Some((list,_,_))=ARMED.take(){
        track(list as HWND,TME_CANCEL|TME_HOVER);
    }
}
fn retire(){
    let win=WINDOW.replace(0) as HWND;
    if !win.is_null(){unsafe {KillTimer(win,RETIRE);DestroyWindow(win);}}
}
fn hide(){
    VISIBLE.set(None);
    REQUEST.fetch_add(1,Relaxed);
    let queued=JOB.lock().unwrap().take();
    let finished=DONE.lock().unwrap().take();
    drop((queued,finished));
    let win=WINDOW.get() as HWND;
    if !win.is_null(){unsafe{ShowWindow(win,SW_HIDE);}}
    CONTENT.with_borrow_mut(|c|*c=None);
}
pub fn cancel(){
    disarm();
    if WINDOW.get()!=0 || VISIBLE.get().is_some(){hide();retire();}
}
fn dismiss(){
    // Keep only an empty window briefly. Drop the decoded image and
    // invalidate any asynchronous reply as soon as the mouse moves away.
    hide();
    let win=WINDOW.get() as HWND;
    if !win.is_null() && unsafe{SetTimer(win,RETIRE,3000,None)}==0 {retire();}
}
fn close_to(a:(i32,i32),b:(i32,i32))->bool{
    a.0.abs_diff(b.0)<=3 && a.1.abs_diff(b.1)<=3
}
pub fn motion(h:HWND,pt:POINT,buttons:usize,needs_leave:bool){
    let id=h as usize;
    let leave=needs_leave && LEAVE.get()!=id;
    let idle=enabled() && !desk() && buttons & 0x73==0;
    if let Some((owner,_,pos))=VISIBLE.get(){
        if idle && owner==id && close_to((pt.x,pt.y),pos){return}
        dismiss();
    }
    if !idle && ARMED.get().is_some(){disarm();}
    let card=idle && ARMED.get().is_none_or(|(owner,_,_)|owner!=id)
        && unsafe{GetCapture().is_null() &&
            windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow()==GetParent(h)};
    if !card && !leave{return}
    if card {disarm();}
    // A card must always get a matching leave, even on an otherwise
    // system-drawn grid with no custom row highlight.
    let watch=flags(card,leave || (card && LEAVE.get()!=id));
    if track(h,watch) {
        LEAVE.set(id);
        if card {ARMED.set(Some((id,GEN.load(Relaxed),std::time::Instant::now())));}
    }
}
fn can_show(era:u32,current:u32,elapsed:std::time::Duration)->bool{
    enabled() && era==current && elapsed.as_millis()>=u128::from(DELAY.saturating_sub(20))
}
pub fn input(h:HWND,m:u32,_wp:usize)->bool{
    const WM_MOUSEHOVER:u32=0x02a1;
    const WM_MOUSELEAVE:u32=0x02a3;
    let id=h as usize;
    if m==WM_MOUSEHOVER {
        // Consume this message even with previews disabled. Passing it to
        // the list control can change the selection without a click.
        if !ST.with(|s|s.try_borrow().is_ok_and(|s|s.main_list==h || s.glist==h)){return false}
        if let Some((owner,era,start))=ARMED.get() && owner==id {
            ARMED.set(None);
            let current=GEN.load(Relaxed);
            if can_show(era,current,start.elapsed()){unsafe{show(h,era);}}
            else if enabled() && era==current && track(h,flags(true,true)){
                // Native list controls can request an earlier system dwell.
                // Keep our original start and wait for a fresh notification.
                ARMED.set(Some((id,era,start)));
            }
        }
        return true
    }
    if matches!(m,WM_MOUSELEAVE|WM_DESTROY) && LEAVE.get()==id {LEAVE.set(0);}
    if matches!(m,WM_MOUSEWHEEL|WM_MOUSEHWHEEL|WM_VSCROLL|WM_HSCROLL|WM_LBUTTONDOWN|WM_RBUTTONDOWN|WM_MBUTTONDOWN|WM_KEYDOWN|WM_KILLFOCUS|WM_CANCELMODE|WM_DESTROY|WM_MOUSELEAVE|LVM_SETITEMCOUNT|LVM_SETVIEW) {
        if ARMED.get().is_some_and(|x|x.0==id){
            if m==WM_MOUSELEAVE {ARMED.set(None);} else {disarm();}
        }
        if VISIBLE.get().is_some_and(|x|x.0==id){dismiss();}
    }
    false
}
unsafe fn show(list:HWND,era:u32){
    let host=GetParent(list);
    if !GetCapture().is_null() || IsWindowVisible(list)==0 || IsIconic(host)!=0 || GetForegroundWindow()!=host {return}
    let mut pos=POINT::default();
    if GetCursorPos(&mut pos)==0{return}
    let mut pt=pos;
    if ScreenToClient(list,&mut pt)==0{return}
    if WindowFromPoint(pos)!=list{return}
    let Some(i)=ui::card_item(list,pt) else{return};
    let Some((card,query))=ST.with(|st|{
        let s=st.try_borrow().ok()?;
        let r=s.rows.get(i)?;
        if s.list!=list || r.hdr {return None}
        let mut fields=Vec::new();
        if this_pc(&s.dir) && !ui::searching(){
            let (title,kind,cap)=ui::drive_info(&r.name)?;
            fields.push(("Type",kind.to_string()));
            if let Some((free,total))=cap {fields.push(("Free space",size_text(free)));fields.push(("Capacity",size_text(total)));}
            return Some((Card{title,fields,pos,picture:None},None))
        }
        let path=s.dir.join(&r.name);
        let title=path.file_name()?.to_string_lossy().to_string();
        fields.push(("Type",type_text(&title,r.dir)));
        if r.size!=SIZE_UNKNOWN {fields.push(("Size",size_text(r.size)));}
        if r.time!=0 {fields.push(("Modified",ui::friendly_date(r.time)));}
        let local=path.is_absolute() && !path.to_string_lossy().starts_with(r"\\") && !sh::is_portable(&path);
        Some((Card{title,fields,pos,picture:None},local.then_some(path)))
    }) else{return};
    VISIBLE.set(Some((list as usize,era,(pt.x,pt.y))));
    present(host,card,query);
}
unsafe fn present(host:HWND,card:Card,query:Option<PathBuf>){
    CONTENT.with_borrow_mut(|c|*c=Some(card));
    let cached=WINDOW.get() as HWND;
    let win=if !cached.is_null() && IsWindow(cached)!=0{
        KillTimer(cached,RETIRE);
        cached
    }else{
    let class=w("ExplorerNativeFileInfo");
    let inst=GetModuleHandleW(ptr::null());
    RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:inst,lpszClassName:class.as_ptr(),style:CS_DROPSHADOW,..Default::default()});
    let win=CreateWindowExW(WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TRANSPARENT|WS_EX_LAYERED,class.as_ptr(),ptr::null(),WS_POPUP,0,0,0,0,host,ptr::null_mut(),inst,ptr::null());
    if win.is_null(){cancel();return}
    WINDOW.set(win as usize);
    win
    };
    place(win);
    InvalidateRect(win,ptr::null(),0);
    if let Some(path)=query {
        let id=REQUEST.fetch_add(1,Relaxed).wrapping_add(1);
        *JOB.lock().unwrap()=Some(Query{id,host:host as usize,path,px:sc(464).clamp(320,800)});
        let _=worker().try_send(());
    }
}

fn worker()->&'static SyncSender<()>{
    static WORKER:OnceLock<SyncSender<()>>=OnceLock::new();
    WORKER.get_or_init(||{
        let (tx,rx)=mpsc::sync_channel(1);
        std::thread::spawn(move||{
            use windows::Win32::System::Com::{CoInitializeEx,COINIT_MULTITHREADED};
            let _=unsafe{CoInitializeEx(None,COINIT_MULTITHREADED)};
            while rx.recv().is_ok(){
                let Some(q)=JOB.lock().unwrap().take() else{continue};
                if REQUEST.load(Relaxed)!=q.id {continue}
                let f=metadata(&q.path,Some(q.id));
                if REQUEST.load(Relaxed)!=q.id || f.is_empty(){continue}
                let picture=Picture::request(&q.path,q.px);
                let mut out=DONE.lock().unwrap();
                if REQUEST.load(Relaxed)!=q.id {continue}
                *out=Some(Answer{id:q.id,fields:f,picture});
                if unsafe{PostMessageW(q.host as HWND,READY,q.id,0)}==0 {out.take();}
            }
        });
        tx
    })
}
pub fn ready(id:usize){
    let win=WINDOW.get() as HWND;
    if win.is_null() || REQUEST.load(Relaxed)!=id {return}
    if let Some((list,era,_))=VISIBLE.get() && (era!=GEN.load(Relaxed) || unsafe{GetForegroundWindow()!=GetParent(list as HWND)}){
        cancel();
        return;
    }
    let Some(Answer{id:ticket,fields,picture})=DONE.lock().unwrap().take() else{return};
    if ticket!=id{return}
    CONTENT.with_borrow_mut(|c|if let Some(c)=c {
        c.picture=picture;
        for (k,v) in fields {
            if let Some(entry)=c.fields.iter_mut().find(|f|f.0==k) {entry.1=v}
            else {c.fields.push((k,v));}
        }
    });
    unsafe{place(win);InvalidateRect(win,ptr::null(),0);}
}

fn format_time(ticks:u64)->String{
    let s=ticks/10_000_000;
    format!("{}:{:02}:{:02}",s/3600,s/60%60,s%60)
}

fn shell_fields(path:&Path,f:&mut Fields){
    use windows::core::{GUID,HSTRING};
    use windows::Win32::{Foundation::PROPERTYKEY,System::Com::CoTaskMemFree,UI::Shell::{IShellItem2,SHCreateItemFromParsingName}};
    // Windows canonical properties. Query local metadata, never resolve or launch a shortcut.
    let key=|id,pid|PROPERTYKEY{fmtid:GUID::from_u128(id),pid};
    unsafe{
        let Ok(item):windows::core::Result<IShellItem2>=SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()),None) else{return};
        let property=|key:PROPERTYKEY|->Option<String>{
            let v=item.GetString(&key).ok()?;
            if v.0.is_null(){return None}
            let s=v.to_string().ok();
            CoTaskMemFree(Some(v.0.cast()));
            s.filter(|t|!t.is_empty())
        };
        let ext=path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        if let Some(t)=property(key(0xb725f130_47ef_101a_a5f1_02608c9eebac,4)){f.push(("Type",t));}
        match ext.as_str(){
            "jpg"|"jpeg"|"jfif"|"png"|"heic"|"avif"|"webp"|"gif"|"ico"|"bmp"|"tif"|"tiff"=>{
                if let Some((w,h))=details::picture_dims(path){f.push(("Dimensions",format!("{w} × {h} px")));}
            }
            "exe"|"dll"|"sys"|"ocx"|"msi"=>{
                if let Some(t)=property(key(0x0cef7d53_fa64_11d1_a203_0000f81fedee,4)){f.push(("Version",t));}
            }
            "lnk"=>{
                if let Some(t)=property(key(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25,2)){f.push(("Target",t));}
            }
            "mp3"|"mp4"|"mpg"|"mpeg"|"wav"|"m4a"|"aac"|"flac"|"mkv"|"avi"|"mov"|"ogg"|"opus"|"wmv"|"webm"|"wma"|"m4v"|"ts"|"m2ts"|"mts"|"3gp"|"flv"|"vob"|"mxf"=>{
                let video=|pid|item.GetUInt32(&key(0x64440491_4c8b_11d1_8b70_080036b11a03,pid)).ok().filter(|v|*v>0);
                if let (Some(w),Some(h))=(video(3),video(4)){
                    f.push(("Resolution",format!("{w} × {h} px")));
                    if let Some(rate)=video(6){f.push(("Frame rate",format!("{:.2} fps",rate as f64/1000.0)));}
                    if let Some(rate)=video(43){f.push(("Bit rate",format!("{:.2} Mbps",rate as f64/1e6)));}
                }
                if let Ok(v)=item.GetUInt64(&key(0x64440490_4c8b_11d1_8b70_080036b11a03,3)) && v>0 {f.push(("Duration",format_time(v)));}
            }
            _=>{}
        }
    }
}
fn metadata(path:&Path,id:Option<usize>)->Fields{
    let mut f=Vec::new();
    let root:PathBuf=path.components().take(2).collect();
    if unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(w(&root.to_string_lossy()).as_ptr())}!=3{return f}
    let Ok(m)=fs::symlink_metadata(path) else{return f};
    let flags=m.file_attributes();
    if m.creation_time()>0{f.push(("Created",ui::friendly_date(m.creation_time())));}
    let labels=[(1,"Read-only"),(2,"Hidden"),(4,"System"),(32,"Archive"),(0x400,"Reparse point"),(0x800,"Compressed"),(0x1000,"Offline"),(0x4000,"Encrypted")];
    let attrs=labels.iter().filter_map(|&(flag,s)|(flags&flag!=0).then_some(s)).collect::<Vec<_>>().join(", ");
    f.push(("Attributes",if attrs.is_empty(){"Normal".into()}else{attrs}));
    if flags&(0x400|0x1000|0x40000|0x400000)!=0{return f}
    if m.is_dir(){
        if let Ok(entries)=fs::read_dir(path) {
            let start=std::time::Instant::now();
            let (mut n,mut partial)=(0usize,false);
            let mut names=Vec::new();
            for entry in entries {
                if id.is_some_and(|ticket|REQUEST.load(Relaxed)!=ticket){return Vec::new()}
                if n>=8192 || start.elapsed().as_millis()>100 {partial=true;break}
                let Ok(entry)=entry else{partial=true;continue};
                if !SHOW_HIDDEN.load(Relaxed) && entry.metadata().is_ok_and(|m|m.file_attributes()&2!=0){continue}
                if names.len()<3 {names.push(entry.file_name().to_string_lossy().to_string());}
                n+=1;
            }
            f.push(("Contents",format!("{n}{} item{}",if partial{"+"}else{""},if n==1&&!partial{""}else{"s"})));
            for (i,name) in names.into_iter().enumerate(){f.push((if i==0{"Preview"}else{""},name));}
        }
    } else {shell_fields(path,&mut f);}
    f
}
unsafe fn place(win:HWND){
    let Some((pt,n,art))=CONTENT.with_borrow(|c|c.as_ref().map(|c|(c.pos,c.fields.len(),c.picture.is_some()))) else{return};
    let mut monitor=MONITORINFO{cbSize:size_of::<MONITORINFO>() as u32,..Default::default()};
    if GetMonitorInfoW(MonitorFromPoint(pt,MONITOR_DEFAULTTONEAREST),&mut monitor)==0{return}
    let a=monitor.rcWork;
    let width=sc(if art{486}else{380}).min(a.right-a.left);
    let extra=CONTENT.with_borrow(|c|c.as_ref().and_then(|c|c.picture.as_ref()).map_or(0,|p|p.height_for(width-sc(26))+sc(15)));
    let height=(sc(59+n as i32*22)+extra).min(a.bottom-a.top);
    SetLayeredWindowAttributes(win,0,if art{255}else{246},LWA_ALPHA);
    let x=(pt.x+sc(16)).clamp(a.left,a.right-width);
    let y=if pt.y+height+sc(26)<a.bottom {pt.y+sc(22)}else{(pt.y-height-sc(12)).max(a.top)};
    SetWindowPos(win,HWND_TOPMOST,x,y,width,height,SWP_NOACTIVATE|SWP_SHOWWINDOW);
}
unsafe extern "system" fn proc(h:HWND,m:u32,wp:usize,lp:isize)->isize{
    match m{
        WM_TIMER if wp==RETIRE=>{
            if VISIBLE.get().is_none() && WINDOW.get()==h as usize {retire();}
            0
        }
        WM_NCHITTEST=>HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE=>MA_NOACTIVATE as isize,
        WM_ERASEBKGND=>1,
        WM_PAINT|WM_PRINTCLIENT=>{
            let mut ps=PAINTSTRUCT::default();
            let dc=if m==WM_PAINT{BeginPaint(h,&mut ps)}else{wp as HDC};
            let mut r=RECT::default();GetClientRect(h,&mut r);
            let p=pal();
            let rect=|x,y,w,b|RECT{left:sc(x),top:sc(y),right:sc(w),bottom:sc(b)};
            fill(dc,r,p.line,0);
            fill(dc,RECT{left:1,top:1,right:r.right-1,bottom:r.bottom-1},mix(p.bg,p.text,0.055),0);
            fill(dc,rect(1,9,4,36),p.accent,sc(2));
            let wide=|mut a:RECT|{a.right=r.right-sc(13);a};
            fill(dc,wide(rect(13,42,367,43)),p.line,0);
            SetBkMode(dc,TRANSPARENT as i32);
            let title=font(14,600,ui_face()) as *mut _;
            let regular=font(13,400,ui_face()) as *mut _;
            let old=SelectObject(dc,title);
            CONTENT.with_borrow(|card|if let Some(c)=card {
                text(dc,&c.title,wide(rect(15,4,365,40)),p.text,DT_LEFT|DT_PATH_ELLIPSIS);
                let offset=(r.bottom-sc(59+c.fields.len() as i32*22)).max(0);
                if let Some(art)=&c.picture{
                    let bh=offset-sc(15);
                    if bh>0{
                        let area=RECT{left:sc(13),right:r.right-sc(13),top:sc(51),bottom:sc(51)+bh};
                        fill(dc,area,mix(p.bg,p.text,0.026),sc(5));
                        details::paint_image(dc,art.handle as _,area.left,area.top,area.right-area.left,bh);
                    }
                }
                let down=|mut a:RECT|{a.top+=offset;a.bottom+=offset;a};
                SelectObject(dc,regular);
                for (i,(key,val)) in c.fields.iter().enumerate(){
                    let top=49+i as i32*22;
                    text(dc,key,down(rect(15,top,111,top+22)),mix(p.dim,p.text,0.25),DT_LEFT);
                    text(dc,val,wide(down(rect(113,top,365,top+22))),p.text,DT_LEFT|DT_PATH_ELLIPSIS);
                }
            });
            SelectObject(dc,old);DeleteObject(title);DeleteObject(regular);
            if m==WM_PAINT{EndPaint(h,&ps);}
            0
        }
        _=>DefWindowProcW(h,m,wp,lp)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn stationary_only_and_off_means_off(){
        use std::time::Duration;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE,TME_HOVER};
        assert_eq!(flags(false,false),0);
        assert_eq!(flags(false,true),TME_LEAVE);
        assert_eq!(flags(true,true),TME_LEAVE|TME_HOVER);
        assert!(close_to((12,14),(15,12)));
        assert!(!close_to((12,14),(16,14)));
        let wait=Duration::from_millis(DELAY.into());
        assert!(!can_show(8,8,Duration::from_millis(100)));
        assert!(!can_show(7,8,wait));
        assert!(can_show(8,8,wait));
        ON.set(false);
        assert!(!can_show(8,8,wait));
        for n in 0..1000 {motion(ptr::null_mut(),POINT{x:n,y:n},0,false);}
        assert!(ARMED.get().is_none());
        assert_eq!(WINDOW.get(),0);
        ON.set(true);
    }
    #[test] fn movement_reuses_one_watch_and_leave_disarms(){
        let fake=123usize as HWND;
        ARMED.set(Some((123,GEN.load(Relaxed),std::time::Instant::now())));
        LEAVE.set(123);
        let start=ARMED.get();
        for n in 0..1000 {motion(fake,POINT{x:n,y:n},0,true);}
        assert_eq!(start,ARMED.get());
        assert_eq!(WINDOW.get(),0);
        input(fake,0x02a3,0);
        assert!(ARMED.get().is_none());
        assert_eq!(LEAVE.get(),0);
    }
    #[test] fn movement_drops_contents_then_reuses_only_an_empty_window(){
        unsafe{
            let make=||Card{picture:None,title:"Generated".into(),pos:POINT{x:20,y:20},fields:vec![]};
            present(ptr::null_mut(),make(),None);
            let win=WINDOW.get() as HWND;
            assert!(!win.is_null());
            dismiss();
            assert!(CONTENT.with_borrow(Option::is_none));
            assert_eq!(IsWindowVisible(win),0);
            present(ptr::null_mut(),make(),None);
            assert_eq!(WINDOW.get(),win as usize);
            assert_ne!(IsWindowVisible(win),0);
            dismiss();
            SendMessageW(win,WM_TIMER,RETIRE,0);
            assert_eq!(IsWindow(win),0);
            assert_eq!(WINDOW.get(),0);
        }
    }
    #[test] fn card_is_non_activating_and_cancels(){
        unsafe {
            let foreground=GetForegroundWindow();
            let card=Card{picture:None,title:"Local sample.txt".to_owned(),pos:POINT{x:210,y:220},
                fields:vec![("Type","Text document".into()),("Size","48 KB".into())]};
            present(ptr::null_mut(),card,None);
            let win=WINDOW.get() as HWND;
            assert!(!win.is_null());
            assert_ne!(GetWindowLongW(win,GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE,0);
            assert_ne!(IsWindowVisible(win),0);
            UpdateWindow(win);
            assert_ne!(GetForegroundWindow(),win);
            if !foreground.is_null(){assert_ne!(foreground,win)}
            cancel();
            assert_eq!(IsWindow(win),0);
            assert_eq!(WINDOW.get(),0);
        }
    }
    #[test]
    fn pictures_only(){
        for n in ["movie.mp4","EXAMPLE.AVI","one.mov","one.MKV","abc.webm","music.mp3","photo.jpg.exe"]{
            assert!(!details::is_picture(Path::new(n)));
        }
        for n in ["photo.JPEG","EXAMPLE.png","cover.ico","art.avif","summer.heic"]{
            assert!(details::is_picture(Path::new(n)));
        }
    }
    #[test]
    #[ignore="requires synthetic sample files and an isolated Windows desktop"]
    fn rendered_samples(){
        let folder=PathBuf::from(env::var_os("EN_CARD_TEST").unwrap());
        assert!(folder.ends_with("CardSamples063"));
        ui::init_scale();
        unsafe{
            for (file,picture) in [("Downloads preview.png",true),("Sample video.mp4",false)]{
                let path=folder.join(file);
                let fields=vec![("Type",type_text(file,false)),
                    ("Size",size_text(fs::metadata(&path).unwrap().len())),
                    ("Modified",ui::friendly_date(fs::metadata(&path).unwrap().last_write_time()))];
                let c=Card{title:file.to_string(),fields,pos:POINT{x:120,y:200},picture:None};
                present(ptr::null_mut(),c,Some(path));
                let id=REQUEST.load(Relaxed);
                let start=std::time::Instant::now();
                while DONE.lock().unwrap().is_none(){
                    assert!(start.elapsed().as_secs()<10);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                ready(id);
                CONTENT.with_borrow(|cell|{
                    let c=cell.as_ref().unwrap();
                    assert_eq!(c.picture.is_some(),picture);
                    let labels=c.fields.iter().map(|(k,_)|*k).collect::<Vec<_>>();
                    println!("{file} fields {labels:?}");
                    assert!(labels.contains(if picture{&"Dimensions"}else{&"Duration"}));
                });
                let popup=WINDOW.get() as HWND;
                UpdateWindow(popup);
                let mut r=RECT::default();
                GetClientRect(popup,&mut r);
                let (w,h)=(r.right,r.bottom);
                let dc=GetDC(popup);let mem=CreateCompatibleDC(dc);
                let mut bi=BITMAPINFO::default();
                bi.bmiHeader=BITMAPINFOHEADER{biSize:size_of::<BITMAPINFOHEADER>() as u32,biWidth:w,biHeight:-h,biPlanes:1,biBitCount:32,..Default::default()};
                let mut p=ptr::null_mut();
                let bmp=CreateDIBSection(dc,&bi,DIB_RGB_COLORS,&mut p,ptr::null_mut(),0);
                assert!(!bmp.is_null() && !p.is_null());
                let old=SelectObject(mem,bmp);
                SendMessageW(popup,WM_PRINTCLIENT,mem as usize,PRF_CLIENT as isize);
                GdiFlush();
                let mut data=[w.to_le_bytes(),h.to_le_bytes()].concat();
                data.extend_from_slice(std::slice::from_raw_parts(p as *const u8,(w*h*4) as usize));
                fs::write(folder.join(if picture{"picture.bgra"}else{"video.bgra"}),data).unwrap();
                SelectObject(mem,old);DeleteObject(bmp);DeleteDC(mem);ReleaseDC(popup,dc);
                cancel();assert_eq!(IsWindow(popup),0);
            }
        }
    }
    #[test] fn long_running_media(){assert_eq!(format_time(3671*10_000_000),"1:01:11");}
    #[test] fn preview_is_local_and_bounded(){
        let dir=env::temp_dir().join(format!("hover-card-{}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        for n in 0..10{fs::write(dir.join(format!("note-{n}.txt")),"example").unwrap();}
        let f=metadata(&dir,None);
        assert!(f.iter().any(|(k,v)| *k=="Contents" && v=="10 items"));
        assert_eq!(f.iter().filter(|(_,s)|s.starts_with("note-")).count(),3);
        fs::remove_dir_all(&dir).unwrap();
    }
}
