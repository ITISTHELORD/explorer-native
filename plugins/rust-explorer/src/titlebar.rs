//! Use the free space on the tab strip as the window caption. The real caption
//! text still identifies each folder in Alt+Tab, accessibility and shell APIs.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use ui::{sc,pal,fill,text,font};
use windows_sys::Win32::Graphics::Gdi::{HDC,SelectObject,DeleteObject,DT_CENTER};
use std::cell::Cell;
const BUTTON:i32=42;
pub const RESERVE:i32=3*BUTTON+22;
thread_local!{
    static HOT:Cell<i32>=const{Cell::new(-1)};
    static DOWN:Cell<i32>=const{Cell::new(-1)};
}
pub unsafe fn framed(h:HWND)->bool{GetWindowLongW(h,GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION}
pub unsafe fn client(h:HWND,wp:usize,lp:isize)->isize{
    if lp==0 {return DefWindowProcW(h,WM_NCCALCSIZE,wp,lp)}
    // Both forms of WM_NCCALCSIZE begin with the proposed outer RECT.
    let r=lp as *mut RECT;
    let before=*r;
    DefWindowProcW(h,WM_NCCALCSIZE,wp,lp);
    let border=((*r).left-before.left).max(0);
    (*r).top=before.top+if IsZoomed(h)!=0 {border} else {1};
    0
}
fn which(width:i32,x:i32,y:i32)->i32{
    let start=width-3*sc(BUTTON);
    if x<start || x>=width || y<0 || y>=sc(31) {-1} else {(x-start)/sc(BUTTON)}
}
unsafe fn point(h:HWND,lp:isize)->(i32,i32,i32){
    let mut r=RECT::default();GetClientRect(h,&mut r);
    let mut p=POINT{x:lp as i16 as i32,y:(lp>>16) as i16 as i32};
    ScreenToClient(h,&mut p);
    (r.right,p.x,p.y)
}
pub unsafe fn hit(h:HWND,wp:usize,lp:isize)->isize{
    let (width,x,y)=point(h,lp);
    if x<0 || x>=width || y<0 || y>=sc(32) {return DefWindowProcW(h,WM_NCHITTEST,wp,lp)}
    if y<sc(4) && IsZoomed(h)==0 {
        return (if x<sc(9) {HTTOPLEFT} else if x>=width-sc(9){HTTOPRIGHT}else{HTTOP}) as isize
    }
    if which(width,x,y)==1 {return HTMAXBUTTON as isize}
    if which(width,x,y)<0 && !ui::over_tab(width,x,y) {return HTCAPTION as isize}
    HTCLIENT as isize
}
pub unsafe fn input(h:HWND,m:u32,lp:isize,x:i32,y:i32)->Option<isize>{
    if !matches!(m,WM_NCHITTEST|WM_MOUSEMOVE|WM_LBUTTONDOWN|WM_LBUTTONUP|WM_CAPTURECHANGED|0x2a3){return None}
    let parent=GetParent(h);
    if !framed(parent){return None}
    if m==WM_NCHITTEST {
        let (width,x,y)=point(h,lp);
        if y>=0 && y<sc(32) && ((y<sc(4) && IsZoomed(parent)==0) || which(width,x,y)==1 ||
            (which(width,x,y)<0 && !ui::over_tab(width,x,y))){
            return Some(-1) // HTTRANSPARENT routes drag, snap and resize to the parent
        }
        return None
    }
    if m==WM_CAPTURECHANGED {DOWN.set(-1);return None}
    let mut r=RECT::default();GetClientRect(h,&mut r);
    let b=if m==0x2a3 {-1} else {which(r.right,x,y)};
    if m==WM_MOUSEMOVE || m==0x2a3 {
        if HOT.replace(b)!=b {InvalidateRect(h,ptr::null(),0);}
    } else if m==WM_LBUTTONDOWN && b>=0 {
        DOWN.set(b);SetCapture(h);return Some(0)
    } else if m==WM_LBUTTONUP {
        let old=DOWN.replace(-1);
        if old>=0 {
            if GetCapture()==h {ReleaseCapture();}
            if b==old {
                let cmd=match b {0=>SC_MINIMIZE,1 if IsZoomed(parent)!=0=>SC_RESTORE,1=>SC_MAXIMIZE,_=>SC_CLOSE};
                PostMessageW(parent,WM_SYSCOMMAND,cmd as usize,0);
            }
            return Some(0)
        }
    }
    None
}
pub unsafe fn draw(dc:HDC,h:HWND,width:i32){
    let parent=GetParent(h);
    if !framed(parent){return}
    let face=font(11,400,winrust_common::style::icon_face()) as *mut _;
    let old=SelectObject(dc,face);
    let maximize=if IsZoomed(parent)!=0 {"\u{E923}"} else {"\u{E922}"};
    for (i,s) in ["\u{E921}",maximize,"\u{E8BB}"].iter().enumerate(){
        let left=width-(3-i as i32)*sc(BUTTON);
        let r=RECT{left,top:0,right:left+sc(BUTTON),bottom:sc(31)};
        let hot=HOT.get()==i as i32;
        if hot {fill(dc,r,if i==2{0x2311cf}else{pal().hover},0);}
        text(dc,s,r,if hot&&i==2{0xffffff}else{pal().text},DT_CENTER);
    }
    SelectObject(dc,old);DeleteObject(face);
}
#[cfg(test)] #[test]
fn buttons_are_separate_from_tab_area(){
    ui::set_dpi(96);
    assert_eq!(which(950,800,15),-1);
    assert_eq!(which(950,844,15),0);
    assert_eq!(which(950,883,15),1);
    assert_eq!(which(950,941,15),2);
    assert_eq!(which(950,941,40),-1);
}
