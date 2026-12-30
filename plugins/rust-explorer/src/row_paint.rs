//! Details pointer updates. Use the same row renderer as the system list,
//! with one reusable scanline-sized strip and no timer between hit and paint.
//! Complex damage, edits, selection gestures and changes in geometry always
//! fall back to the control's ordinary double-buffered paint.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

struct Strip {
    dc: HDC,
    image: HBITMAP,
    original: HGDIOBJ,
    width: i32,
    height: i32,
}
impl Drop for Strip {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc,self.original);
            DeleteObject(self.image);
            DeleteDC(self.dc);
        }
    }
}
impl Strip {
    unsafe fn new(h: HWND, width: i32, height: i32) -> Option<Self> {
        if !(1..=8192).contains(&width) || !(1..=96).contains(&height) { return None }
        let base=GetDC(h);
        if base.is_null(){return None}
        let dc=CreateCompatibleDC(base);
        let image=CreateCompatibleBitmap(base,width,height);
        ReleaseDC(h,base);
        if dc.is_null() || image.is_null() {
            if !dc.is_null(){DeleteDC(dc);}
            if !image.is_null(){DeleteObject(image);}
            return None
        }
        let original=SelectObject(dc,image);
        if original.is_null() || original as isize == -1 {
            DeleteObject(image);
            DeleteDC(dc);
            return None
        }
        Some(Self { dc,image,original,width,height })
    }
}
thread_local! {
    static STRIP: Cell<Option<Strip>> = const { Cell::new(None) };
    static DAMAGE: Cell<Option<(usize,isize,isize)>> = const { Cell::new(None) };
    #[cfg(test)] static UPDATES: Cell<usize> = const { Cell::new(0) };
}
pub(super) fn clear(h:HWND) {
    if DAMAGE.get().is_some_and(|(owner,_,_)|owner==h as usize){DAMAGE.set(None);}
}
pub(super) fn reset(h:HWND){
    clear(h);
    STRIP.set(None);
}
pub(super) unsafe fn follow(h:HWND,next:isize) {
    let old=ROWHOT.replace(next);
    if old==next{return}
    // Update the actual hit immediately. Windows naturally combines pending
    // invalidations. Only the matching pair of rows may use the short path.
    DAMAGE.set(Some((h as usize,old,next)));
    redraw_row(h,old);
    redraw_row(h,next);
}
fn spans_match(update: RECT, a: RECT, b: RECT)->bool{
    a.top.min(b.top)==update.top && a.bottom.max(b.bottom)==update.bottom
        && a.top.max(b.top)<=a.bottom.min(b.bottom)
}
unsafe fn bounds(h:HWND,index:isize)->Option<RECT>{
    let mut r=RECT::default();
    (index>=0 && SendMessageW(h,LVM_GETITEMRECT,index as usize,&mut r as *mut _ as isize)!=0).then_some(r)
}

pub(super) unsafe fn paint(h:HWND)->bool {
    let Some((owner,old,next))=DAMAGE.get() else{return false};
    if owner!=h as usize {return false}
    DAMAGE.set(None);
    if EDIT_ROW.get()>=0 || !GetCapture().is_null() || marquee_active(h) || !custom_rows(h) {return false}
    let mut update=RECT::default();
    let mut cr=RECT::default();
    if GetUpdateRect(h,&mut update,0)==0 || GetClientRect(h,&mut cr)==0 ||
        update.left!=0 || update.right!=cr.right {return false}
    let entries=[(old,bounds(h,old)),(next,bounds(h,next))];
    let Some(first)=entries[0].1.or(entries[1].1) else{return false};
    let second=entries[1].1.unwrap_or(first);
    let height=first.bottom-first.top;
    if height<=0 || second.bottom-second.top!=height || !spans_match(update,first,second){return false}
    let header=SendMessageW(h,LVM_GETHEADER,0,0) as HWND;
    let mut hr=RECT::default();
    if header.is_null() || GetClientRect(header,&mut hr)==0 || update.top<hr.bottom {return false}
    let Some(drives)=ST.with(|c| {
        let st=c.try_borrow().ok()?;
        if st.list!=h || entries.iter().any(|(i,r)|r.is_some() && *i as usize>=st.rows.len()) {return None}
        Some(this_pc(&st.dir) && !searching())
    }) else{return false};
    let Some(strip)=STRIP.take().filter(|s|s.width==cr.right && s.height==height)
        .or_else(|| Strip::new(h,cr.right,height)) else{return false};
    let mut ps=PAINTSTRUCT::default();
    let dc=BeginPaint(h,&mut ps);
    if dc.is_null(){return false}
    let mut ok=true;
    let cw=column_pixels(h);
    for (i,area) in entries {
        let Some(r)=area else{continue};
        let slot=rc(r.left,0,r.right,height);
        if draw_detail_row(h,strip.dc,cr,i as usize,drives,slot,cw)!=CDRF_SKIPDEFAULT as isize {
            ok=false;
            break
        }
        let mut x=0;
        for w in cw {
            x+=w;
            if x>1 && x<=cr.right {fill(strip.dc,rc(x-1,0,x,height),pal().line,0);}
        }
        if BitBlt(dc,0,r.top,cr.right,height,strip.dc,0,0,SRCCOPY)==0 {ok=false;break}
    }
    EndPaint(h,&ps);
    STRIP.set(Some(strip));
    if !ok {InvalidateRect(h,&update,0);}
    #[cfg(test)] if ok {UPDATES.set(UPDATES.get()+1);}
    true
}

#[cfg(test)]
pub(super) fn paints()->usize{UPDATES.get()}

#[test]
fn narrow_damage_does_not_swallow_unrelated_repaints(){
    let a=rc(0,20,400,42);
    let b=rc(0,42,400,64);
    assert!(spans_match(a,a,a));
    assert!(spans_match(rc(0,20,400,64),a,b));
    assert!(spans_match(rc(0,20,400,64),b,a));
    assert!(!spans_match(rc(0,18,400,64),a,b));
    assert!(!spans_match(rc(0,20,400,86),a,rc(0,64,400,86)));
}

#[cfg(test)]
pub(super) unsafe fn sample()->u32{
    let strip=STRIP.take().expect("expected an initialized Details strip");
    let c=GetPixel(strip.dc,100,strip.height/2);
    STRIP.set(Some(strip));
    c
}
