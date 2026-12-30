//! Inline headings in the virtual icon grid. Only the end of each partial line needs spacers.
//! Files keep the same model/list indices, so drag, shell commands and thumbnails agree.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;

pub const REFLOW:u32=WM_APP+69;
const EMPTY:usize=usize::MAX;
thread_local! {
    static LIST:Cell<usize>=const{Cell::new(0)};
    static WIDTH:Cell<usize>=const{Cell::new(0)};
    static FIRST:Cell<[usize;8]>=const{Cell::new([EMPTY;8])};
    static COUNTS:Cell<[usize;8]>=const{Cell::new([0;8])};
    static POSTED:Cell<bool>=const{Cell::new(false)};
}
pub fn active()->bool{LIST.get()!=0}
pub fn on(list:HWND)->bool{active() && list as usize==LIST.get()}
pub fn set(enable:bool){
    let (main,regular,tall)=ST.with_borrow(|st|(st.main_list,st.himl,st.ghiml));
    if main.is_null(){return}
    LIST.set(if enable{main as usize}else{0});
    WIDTH.set(0);
    FIRST.set([EMPTY;8]);
    COUNTS.set([0;8]);
    let images=if enable{tall}else{regular};
    if put(main,LVM_GETIMAGELIST,LVSIL_NORMAL as usize,0)!=images {
        put(main,LVM_SETIMAGELIST,LVSIL_NORMAL as usize,images);
    }
}
fn spacer(grp:i8)->Row{
    Row{name:"?".into(),grp,hdr:true,dir:false,size:0,time:0,icon:-1,thumb:-1}
}
type Hidden=[Vec<Row>;8];
fn pack(rows:&mut Vec<Row>,hidden:&mut Hidden,cols:usize,fold:u8)->([usize;8],[usize;8]){
    let mut groups:Hidden=std::mem::take(hidden);
    for row in rows.drain(..).filter(|r|!r.hdr){
        groups[row.grp.clamp(0,7) as usize].push(row);
    }
    let mut first=[EMPTY;8];
    let mut counts=[0;8];
    for (b,group) in groups.iter_mut().enumerate(){
        if group.is_empty(){continue}
        let aligned=rows.len().next_multiple_of(cols);
        rows.resize_with(aligned,||spacer(-1));
        first[b]=rows.len();
        counts[b]=group.len();
        if fold&(1<<b)!=0 {
            hidden[b]=std::mem::take(group);
            rows.push(spacer(b as i8));
        }else{
            rows.append(group);
        }
    }
    (first,counts)
}
fn bounds(list:HWND,i:usize)->Option<RECT>{
    let mut r=RECT{left:LVIR_BOUNDS as i32,..Default::default()};
    (put(list,LVM_GETITEMRECT,i,&mut r as *mut _ as isize)!=0).then_some(r)
}
// Query the control so margins, DPI and the actual scrollbar width are accounted for.
fn columns(list:HWND)->usize{
    let n=put(list,LVM_GETITEMCOUNT,0,0).clamp(0,1024) as usize;
    let Some(top)=bounds(list,0).map(|r|r.top) else{return 1};
    let (mut lo,mut hi)=(1,n.max(1));
    while lo<hi {
        let i=(lo+hi)/2;
        if bounds(list,i).is_some_and(|r|r.top==top){lo=i+1}else{hi=i}
    }
    lo
}
pub fn resized(list:HWND){
    if on(list) && !POSTED.replace(true) {
        unsafe{PostMessageW(GetParent(list),REFLOW,0,0);}
    }
}
pub fn reflow(){
    POSTED.set(false);
    if active(){layout(LIST.get() as HWND,None);}
}
pub fn layout(list:HWND,toggle:Option<usize>){
    if !on(list){return}
    let cols=columns(list);
    if WIDTH.get()==cols && toggle.is_none(){return}
    let first=WIDTH.replace(cols)==0;
    let paths=if first{Vec::new()}else{selected().2};
    let mut none=LVITEMW{stateMask:LVIS_SELECTED|LVIS_FOCUSED,..Default::default()};
    put(list,LVM_SETITEMSTATE,usize::MAX,&mut none as *mut _ as isize);
    if !first{reset_thumbs();}
    let n=ST.with_borrow_mut(|s|{
        if let Some(b)=toggle.filter(|&b|b<8){s.collapsed^=1<<b;}
        let (start,counts)=pack(&mut s.rows,&mut s.hidden,cols,s.collapsed);
        FIRST.set(start);COUNTS.set(counts);
        for r in &mut s.rows{if !r.hdr{r.thumb = -2;r.icon = -1;}}
        s.labels.clear();
        s.labels.resize(s.rows.len(),String::new());
        s.rows.len()
    });
    put(list,LVM_SETITEMCOUNT,n,2);
    if !paths.is_empty(){
        let ids=ST.with_borrow(|s|listing::selection_indices(&s.dir,&s.rows,&paths));
        let item=LVITEMW{state:LVIS_SELECTED,stateMask:LVIS_SELECTED,..Default::default()};
        for i in ids{put(list,LVM_SETITEMSTATE,i,&item as *const _ as isize);}
    }
    unsafe{InvalidateRect(list,ptr::null(),0);ui::status_dirty(GetParent(list));}
    if !first{details::refresh();}
}
// The first row of each group is in screen order. A pointer above
// the next heading cannot intersect any of the later groups.
pub fn hit(list:HWND,x:i32,y:i32)->Option<usize>{
    let mut cr=RECT::default();
    unsafe{GetClientRect(list,&mut cr);}
    if x<0 || x>=cr.right || y<0 || y>=cr.bottom{return None}
    let height=ui::sc(GROUP_HEAD_PAD+2);
    for (b,i) in FIRST.get().into_iter().enumerate(){
        if i==EMPTY {continue}
        let Some(area)=bounds(list,i) else {continue};
        if y<area.top {break}
        if y<area.top+height {return Some(b)}
    }
    None
}
pub fn headings(list:HWND)->Vec<(usize,RECT,bool)> {
    let mut cr=RECT::default();
    unsafe{GetClientRect(list,&mut cr);}
    let folded=ST.with(|s|s.try_borrow().map_or(0,|s|s.collapsed));
    FIRST.get().into_iter().enumerate().filter_map(|(b,i)|{
        if i==EMPTY{return None}
        let r=bounds(list,i)?;
        let top=r.top;
        let bottom=top+ui::sc(GROUP_HEAD_PAD+2);
        if bottom<=0 || top>=cr.bottom{return None}
        Some((b,RECT{left:0,top,right:cr.right,bottom},folded&(1<<b)!=0))
    }).collect()
}
pub fn count(bucket:usize)->usize{COUNTS.get()[bucket]}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn fold_resize_and_restore(){
        let mut rows:Vec<_>=(0..3014).map(|i|Row{name:i.to_string(),grp:(i/410) as i8,hdr:false,..spacer(-1)}).collect();
        let mut hidden=Hidden::default();
        for (cols,mask) in [(7,0),(12,5),(5,255),(3,0),(9,2),(14,0)]{
            let (start,counts)=pack(&mut rows,&mut hidden,cols,mask);
            assert!(start.iter().all(|i|i%cols==0));
            assert_eq!(counts.iter().sum::<usize>(),3014);
            for (b,i) in start.iter().enumerate(){assert_eq!(rows[*i].grp,b as i8);}
            assert_eq!(rows.iter().filter(|r|!r.hdr).count()+hidden.iter().map(Vec::len).sum::<usize>(),3014);
        }
        for (i,r) in rows.iter().filter(|r|!r.hdr).enumerate(){assert_eq!(r.name,i.to_string());}
    }
}
