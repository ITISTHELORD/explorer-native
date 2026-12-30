//! Large date-grouped icon folders keep the virtual list. Each date range
//! can be isolated without creating thousands of Windows group items.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::cell::Cell;
use ui::{sc,pal,fill,text,mix};
use windows_sys::Win32::Graphics::Gdi::{HDC,DT_CENTER,SelectObject,DeleteObject};
thread_local!{
    static IN_DOWNLOADS: Cell<bool> = const { Cell::new(false) };
    static DOWNLOADS_FAST: Cell<bool> = const { Cell::new(true) };
    static FAST: Cell<bool> = const {Cell::new(true)};
    static COUNTS: Cell<[usize;8]> = const {Cell::new([0;8])};
    static ACTIVE: Cell<usize> = const {Cell::new(0)};
    static DOWN: Cell<usize> = const {Cell::new(0)};
    static HOT: Cell<usize> = const {Cell::new(0)};
}
fn marker()->PathBuf {mixed_marker().with_file_name("optional-date-bar")}
fn inline_marker()->PathBuf {mixed_marker().with_file_name("downloads-inline-date-headings")}
pub fn init(){
    FAST.set(marker().exists());
    DOWNLOADS_FAST.set(!inline_marker().exists());
}
pub fn enter(downloads:bool){IN_DOWNLOADS.set(downloads)}
pub fn fast()->bool{if IN_DOWNLOADS.get(){DOWNLOADS_FAST.get()}else{FAST.get()}}
pub fn toggle(){
    let path=if IN_DOWNLOADS.get(){inline_marker()}else{marker()};
    flip_marker(&path);
    init();
    clear();
}
#[test]
fn downloads_switch_is_independent(){
    FAST.set(false);
    enter(true);
    assert!(fast());
    enter(false);
    assert!(!fast());
    FAST.set(true);
    DOWNLOADS_FAST.set(false);
    enter(true);
    assert!(!fast());
    enter(false);
    assert!(fast());
    DOWNLOADS_FAST.set(true);
}
pub fn clear(){COUNTS.set([0;8]);ACTIVE.set(0);DOWN.set(0);HOT.set(0);}
pub fn visible()->bool{COUNTS.get().iter().any(|&v|v>0)}
pub fn height()->i32{if visible(){29}else{0}}
pub fn filtering()->bool{ACTIVE.get()!=0}
// Restore only on entry or when the date strip becomes visible again.
// An ordinary refresh must keep a temporary All view (e.g. a file reveal).
fn chosen(counts:&[usize;8],same:bool,read:impl FnOnce()->usize)->usize {
    let n=if same && visible() {ACTIVE.get()}
        else if IN_DOWNLOADS.get(){read()}else{0};
    if (1..=8).contains(&n) && counts[n-1]!=0 {n}else{0}
}
pub fn prepare(rows:&mut Vec<Row>,hidden:&mut [Vec<Row>;8],eligible:bool,same:bool,dir:&Path)->bool{
    if !eligible || !fast() || rows.len()<256 {clear();return false}
    let mut counts=[0usize;8];
    for r in &*rows {counts[r.grp.clamp(0,7) as usize]+=1;}
    ACTIVE.set(chosen(&counts,same,||views::saved_date(dir)));
    COUNTS.set(counts);
    if filtering(){
        let mut show=Vec::with_capacity(counts[ACTIVE.get()-1]);
        for r in rows.drain(..){
            let i=r.grp.clamp(0,7) as usize;
            if i+1==ACTIVE.get() {show.push(r)} else {hidden[i].push(r)}
        }
        *rows=show;
    }
    true
}
pub fn pick(h:HWND,n:usize){
    if !visible() || n>8 || (n>0 && COUNTS.get()[n-1]==0) || ui::searching(){return}
    let next=if ACTIVE.get()==n {0}else{n};
    if IN_DOWNLOADS.get() {views::save_date(&cur_dir(),next);}
    if next!=ACTIVE.get(){apply(h,next);}
}

// Explicit file requests (including newly created items) take priority
// over a filter. A one-off reveal must not change the stored preference.
pub fn show_target(name:&str) {
    if !filtering(){return}
    let list=ST.with_borrow(|st| {
        let matches=|r:&Row|!r.hdr && r.name.eq_ignore_ascii_case(name);
        (!st.rows.iter().any(matches) && st.hidden.iter().flatten().any(matches)).then_some(st.list)
    });
    if let Some(list)=list {apply(unsafe{GetParent(list)},0);}
}
fn apply(h:HWND,next:usize){
    ACTIVE.set(next);
    let (dir,rows)=ST.with_borrow_mut(|s|{
        let mut all=std::mem::take(&mut s.rows);
        for bucket in &mut s.hidden {all.append(bucket);}
        all.sort_by_key(|r|r.grp);
        for r in &mut all {r.thumb = -2; r.icon = -1;}
        (s.dir.clone(),all)
    });
    listing::load_rows(h,dir,SEEN_CHANGE.get(),rows);
    let list=ST.with_borrow(|st|st.list);
    if put(list,LVM_GETITEMCOUNT,0,0)>0 {put(list,LVM_ENSUREVISIBLE,0,0);}
    unsafe{SetFocus(list);}
}
fn boxes(width:i32,mut cb:impl FnMut(usize,usize,RECT)){
    let counts=COUNTS.get();
    let n=counts.iter().filter(|&&v|v>0).count() as i32+1;
    let top=sc(69+ribbon::height());
    let mut x=sc(8);
    let dx=((width-sc(16))/n).min(sc(155));
    for (i,num) in std::iter::once(counts.iter().sum::<usize>()).chain(counts).enumerate(){
        if num==0{continue}
        cb(i,num,RECT{left:x,top:top+sc(1),right:x+dx-sc(4),bottom:top+sc(25)});
        x+=dx;
    }
}
pub unsafe fn draw(dc:HDC,width:i32){
    if !visible(){return}
    let p=pal();
    let font=ui::font(12,500,ui::ui_face()) as *mut _;
    let old=SelectObject(dc,font);
    boxes(width,|i,num,r|{
        let active=i==ACTIVE.get();
        let name=["All","Today","Yesterday","This week","Last week","This month","Last month","This year","Older"][i];
        let label=if r.right-r.left>=sc(109){format!("{name}  {num}")}else{name.to_string()};
        fill(dc,r,if active{mix(p.bg,p.accent,0.22)}else if HOT.get()==i+1{p.hover}else{mix(p.bg,p.text,0.055)},sc(5));
        text(dc,&label,r,if active{p.accent}else{p.text},DT_CENTER);
    });
    SelectObject(dc,old);
    DeleteObject(font);
}
pub unsafe fn input(h:HWND,msg:u32,x:i32,y:i32)->bool{
    if !visible() || !matches!(msg,WM_MOUSEMOVE|WM_LBUTTONUP|WM_LBUTTONDOWN|WM_LBUTTONDBLCLK|WM_CAPTURECHANGED|0x2a3){return false}
    if msg==WM_CAPTURECHANGED{DOWN.set(0);return false}
    let mut id=0;
    let mut cr=RECT::default();GetClientRect(h,&mut cr);
    if msg!=0x2a3 {boxes(cr.right,|i,_,r|if x>=r.left && x<r.right && y>=r.top && y<r.bottom{id=i+1});}
    if HOT.replace(id)!=id {InvalidateRect(h,ptr::null(),0);}
    if matches!(msg,WM_LBUTTONDOWN|WM_LBUTTONDBLCLK) && id>0 {DOWN.set(id);SetCapture(h);return true;}
    if msg==WM_LBUTTONUP {
        let d=DOWN.replace(0);
        if d!=0 {
            if GetCapture()==h{ReleaseCapture();}
            if id==d{PostMessageW(GetParent(h),ui::WM_UI,901,(id-1) as isize);}
            return true
        }
    }
    false
}
#[test]
fn restores_by_bucket_even_if_buttons_change_position(){
    clear();
    enter(true);
    let mut counts=[0;8];counts[5]=20;
    assert_eq!(chosen(&counts,false,||6),6);
    counts[0]=1;
    assert_eq!(chosen(&counts,true,||6),6);
    assert_eq!(chosen(&counts,false,||4),0);
    assert_eq!(chosen(&counts,false,||usize::MAX),0);
    enter(false);
    assert_eq!(chosen(&counts,false,||panic!("unrelated folder read")),0);
}
#[test]
fn live_refresh_does_not_read_disk_or_undo_a_reveal(){
    enter(true);
    COUNTS.set([1;8]);ACTIVE.set(5);
    assert_eq!(chosen(&[2;8],true,||panic!("refresh read")),5);
    assert_eq!(chosen(&[0;8],true,||panic!("empty read")),0);
    ACTIVE.set(0);
    assert_eq!(chosen(&[1;8],true,||panic!("reveal read")),0);
    assert_eq!(chosen(&[1;8],false,||5),5);
    clear();enter(false);
}
#[test]
fn filters_keep_all_rows_and_reset_between_folders(){
    let mut rows:Vec<_>=(0..400).map(|i|{let mut r=row(i.to_string(),None);r.grp=(i%4) as i8;r}).collect();
    let mut hidden=std::array::from_fn(|_|Vec::new());
    let dir=Path::new("examples");
    enter(false);
    COUNTS.set([100;8]);
    ACTIVE.set(2);
    assert!(prepare(&mut rows,&mut hidden,true,true,dir));
    assert_eq!(rows.len(),100);
    assert!(rows.iter().all(|r|r.grp==1));
    for b in &mut hidden{rows.append(b);}
    assert_eq!(rows.len(),400);
    assert!(prepare(&mut rows,&mut hidden,true,false,dir));
    assert!(!filtering());
    assert_eq!(rows.len(),400);
    assert!(!prepare(&mut rows,&mut hidden,false,true,dir));
    assert!(!visible());
}
