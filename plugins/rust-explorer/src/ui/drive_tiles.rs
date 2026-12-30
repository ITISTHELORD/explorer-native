//! This PC uses a real grouped list for keyboard navigation, hit testing,
//! accessibility, shell commands and selection. Only its paint is custom.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;

thread_local! {
    static TILES:Cell<bool>=const { Cell::new(true) };
    static SIZED:Cell<(isize,i32,i32)>=const {Cell::new((0,0,0))};
    static CHANGING:Cell<bool>=const {Cell::new(false)};
    static ICONS:RefCell<HashMap<i32,Icon>>=RefCell::new(HashMap::new());
}

struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {unsafe {DestroyIcon(self.0);}}
}

pub(crate) fn init(){ TILES.set(!marker().exists()); }
fn marker()->PathBuf {mixed_marker().with_file_name("this-pc-details")}
pub(crate) fn enabled()->bool {TILES.get()}
pub(super) fn active(h:HWND)->bool {SIZED.get().0==h as isize && !h.is_null()}

pub(super) unsafe fn view_buttons(dc:HDC,strip:RECT){
    let icon=font(14,400,winrust_common::style::icon_face()) as HFONT;
    let previous=SelectObject(dc,icon);
    for (index,glyph) in ["\u{EA37}","\u{E8A9}"].iter().enumerate() {
        let right=strip.right-sc(2+index as i32*30);
        let bounds=rc(right-sc(30),strip.top+1,right,strip.bottom);
        let active=enabled()==(index==1);
        if active {fill(dc,bounds,mix(pal().bg,pal().accent,0.22),0);}
        text(dc,glyph,bounds,if active {pal().text}else{pal().dim},DT_CENTER);
    }
    SelectObject(dc,previous);DeleteObject(icon);
}

pub(crate) unsafe fn button_press(h:HWND,position:LPARAM)->bool {
    if !showing_drives(){return false;}
    let mut r=RECT::default();
    GetClientRect(h,&mut r);
    let x=position as i16 as i32;
    let y=(position>>16) as i16 as i32;
    let dx=r.right-sc(2)-x;
    if y>=r.bottom-sc(STATUS_H) && y<r.bottom && dx>0 && dx<=sc(60) {
        let tiles=dx<=sc(30);
        if tiles!=enabled(){select(h,tiles);}
        return true
    }
    false
}
pub(crate) fn select(h:HWND, tiles:bool) {
    if tiles==enabled() || !showing_drives(){return;}
    let path=marker();
    if path.exists()==tiles {flip_marker(&path);}
    if path.exists()==tiles {warn(h,"The This PC view could not be saved for next time.");}
    let list=ST.with_borrow(|s|s.list);
    let selected=drive_at(put(list,LVM_GETNEXTITEM,usize::MAX,LVNI_SELECTED as isize));
    TILES.set(tiles);
    reload(h);
    if let Some(drive)=selected {select_row(&drive.to_string_lossy());}
    unsafe {InvalidateRect(ST.with_borrow(|s|s.tab),ptr::null(),0);}
}

pub(crate) fn heading(bucket:usize)->String {
    let n=ST.with_borrow(|s|s.rows.iter().filter(|r|!r.hdr && r.grp==bucket as i8).count());
    let field=if bucket==1 {t!("Сетевые расположения","Network locations")} else {t!("Устройства и диски","Devices and drives")};
    format!("{field} ({n})")
}

// Keep each tile readable on narrow windows, distributing spare width evenly.
// Leave a gutter at both sides for the native group's insets.
fn width_for(client:i32,edge:i32,min:i32,max:i32)->i32 {
    let space=(client-2*edge).max(1);
    let columns=(space/min.max(1)).max(1);
    (space/columns).min(max).max(1)
}

pub(super) unsafe fn resized(list:HWND){
    if CHANGING.get() || SIZED.get().0!=list as isize || list.is_null(){return;}
    let mut r=RECT::default();
    if GetClientRect(list,&mut r)==0 || r.right<=0{return;}
    let width=width_for(r.right,sc(13),sc(245),sc(304));
    let height=sc(80);
    if SIZED.replace((list as isize,width,height))==(list as isize,width,height){return;}
    let mut view=LVTILEVIEWINFO{
        cbSize:size_of::<LVTILEVIEWINFO>() as u32,
        dwMask:LVTVIM_TILESIZE | LVTVIM_COLUMNS,
        dwFlags:LVTVIF_FIXEDSIZE,
        sizeTile:SIZE{cx:width,cy:height},
        cLines:2,..Default::default()
    };
    CHANGING.set(true);
    SendMessageW(list,LVM_SETTILEVIEWINFO,0,&mut view as *mut _ as isize);
    CHANGING.set(false);
    InvalidateRect(list,ptr::null(),0);
}

pub(crate) unsafe fn prepare(list:HWND){
    // Detach the folder thumbnail list. Its variable size must not set the
    // height of the tiles. The browser still owns it, and reinstalls it on exit.
    put(list,LVM_SETIMAGELIST,LVSIL_NORMAL as usize,0);
    if put(list,LVM_GETVIEW,0,0)!=LV_VIEW_TILE as isize {put(list,LVM_SETVIEW,LV_VIEW_TILE as usize,0);}
    let ids=ST.with_borrow(|s|s.rows.iter().map(|r|r.icon).filter(|i|*i>=0).collect::<Vec<_>>());
    let mut icons=HashMap::new();
    for index in ids {
        if icons.contains_key(&index){continue;}
        let icon=desk_icons::shil_icon(SHIL_EXTRALARGE as i32,index);
        if !icon.is_null(){icons.insert(index,Icon(icon));}
    }
    ICONS.set(icons);
    SIZED.set((list as isize,0,0));
    resized(list);
}

pub(crate) fn leave(){
    let (list,_,_)=SIZED.replace((0,0,0));
    if list==0{return;}
    let (group,images)=ST.with_borrow(|s|(s.glist,s.ghiml));
    if group as isize==list {put(group,LVM_SETIMAGELIST,LVSIL_NORMAL as usize,images);}
    ICONS.with_borrow_mut(|m|m.clear());
    ROWHOT.set(-1);
}

fn capacity_label(bytes:u64)->String{
    let gb=1u64<<30;
    if bytes<gb {return size_text(bytes);}
    let (factor,unit)=if bytes>=gb*1024 {(gb*1024,"TB")} else {(gb,"GB")};
    let value=bytes as f64 / factor as f64;
    if value>=100.0{format!("{value:.0} {unit}")}else if value>=10.0{format!("{value:.1} {unit}")}else{format!("{value:.2} {unit}")}
}

pub(super) fn free_text(free:u64,total:u64)->String {
    tf!("{} свободно из {}","{} free of {}",capacity_label(free),capacity_label(total))
}
fn meter(free:u64,total:u64,width:i32)->(i32,bool) {
    if total==0 || width<=0 {return (0,false);}
    let used=total.saturating_sub(free);
    let fill=((used as u128 * width as u128 + total as u128/2) / total as u128) as i32;
    (fill,free as u128*10 < total as u128)
}

unsafe fn draw_tile(list:HWND,dc:HDC,slot:usize) {
    let mut r=RECT{left:LVIR_BOUNDS as i32,..Default::default()};
    if SendMessageW(list,LVM_GETITEMRECT,slot,&mut r as *mut _ as isize)==0 || r.bottom<=r.top || RectVisible(dc,&r)==0{return;}
    let Some((root,image))=ST.with_borrow(|s|s.rows.get(slot).map(|r|(r.name.clone(),r.icon))) else{return;};
    let Some((label,kind,space))=drive_info(&root) else{return;};
    let state=SendMessageW(list,LVM_GETITEMSTATE,slot,(LVIS_SELECTED|LVIS_FOCUSED) as isize) as u32;
    let selected=state&LVIS_SELECTED!=0;
    let hot=ROWHOT.get()==slot as isize;
    let p=pal();
    let bg=listbg();
    let card=rc(r.left+sc(2),r.top+sc(3),r.right-sc(2),r.bottom-sc(3));
    let shade=if selected {mix(bg,p.accent,if hot {0.35} else {0.26})} else if hot {mix(bg,p.text,0.10)} else {bg};
    fill(dc,r,bg,0);
    if selected || hot {fill(dc,card,shade,sc(2));}
    if state&LVIS_FOCUSED!=0 && GetFocus()==list {
        let brush=CreateSolidBrush(mix(p.accent,p.text,0.25));
        FrameRect(dc,&card,brush);
        DeleteObject(brush);
    }
    let middle=(r.bottom+r.top)/2;
    let px=sc(48).min(card.bottom-card.top-sc(4)).max(1);
    let left=card.left+sc(6);
    let icon=ICONS.with_borrow(|m|m.get(&image).map(|i|i.0));
    if let Some(hi)=icon {
        DrawIconEx(dc,left,middle-px/2,hi,px,px,0,ptr::null_mut(),DI_NORMAL);
    } else if image>=0 {
        ImageList_Draw(small_icons() as _,image,dc,left+sc(16),middle-sc(8),ILD_TRANSPARENT);
    }
    let x=left+px+sc(7);
    let end=card.right-sc(10);
    if end<=x {return;}
    let prev=SelectObject(dc,list_fonts().0 as HFONT);
    SetBkMode(dc,TRANSPARENT as i32);
    let top=if space.is_some(){middle-sc(21)}else{middle-sc(10)};
    text(dc,&label,rc(x,top-sc(11),end,top+sc(11)),p.text,DT_LEFT);
    let secondary=mix(p.text,shade,0.21);
    if let Some((free,total))=space {
        let line=rc(x,middle-sc(6),end,middle+sc(6));
        fill(dc,line,mix(p.text,shade,0.64),0);
        let (amount,low)=meter(free,total,end-x);
        if amount>0 {
            let colour=if low {0x3031de} else if winrust_common::style::style().light(){0xd77800}else{0xf7a537};
            fill(dc,rc(x,line.top,x+amount,line.bottom),colour,0);
        }
        let status=free_text(free,total);
        text(dc,&status,rc(x,middle+sc(9),end,middle+sc(30)),secondary,DT_LEFT);
    }else{
        text(dc,kind,rc(x,middle,end,middle+sc(22)),secondary,DT_LEFT);
    }
    SelectObject(dc,prev);
}

pub(super) unsafe fn draw(lp:LPARAM)->LRESULT{
    let cd=&*(lp as *const NMLVCUSTOMDRAW);
    let list=cd.nmcd.hdr.hwndFrom;
    let dc=cd.nmcd.hdc;
    match cd.nmcd.dwDrawStage {
        CDDS_PREPAINT=>(CDRF_NOTIFYITEMDRAW|CDRF_NOTIFYPOSTPAINT) as isize,
        CDDS_ITEMPREPAINT if cd.dwItemType==LVCDI_ITEM=>{
            draw_tile(list,dc,cd.nmcd.dwItemSpec);
            CDRF_SKIPDEFAULT as isize
        }
        CDDS_POSTPAINT=>{
            let hot=HDRHOT.get();
            for (bucket,area,folded) in icon_heading_bands(list) {
                let p=pal();
                fill(dc,area,if hot==bucket as isize {mix(listbg(),p.text,0.06)}else{listbg()},0);
                let face=font(14,400,ui_face()) as HFONT;
                let arrow=font(11,400,winrust_common::style::icon_face()) as HFONT;
                let previous=SelectObject(dc,arrow);
                SetBkMode(dc,TRANSPARENT as i32);
                text(dc,if folded {"\u{E76C}"}else{"\u{E70D}"},rc(sc(8),area.top,sc(26),area.bottom),p.dim,DT_CENTER);
                SelectObject(dc,face);
                let title=heading(bucket);
                let mut size=SIZE::default();
                let units=w(&title);
                GetTextExtentPoint32W(dc,units.as_ptr(),units.len() as i32-1,&mut size);
                text(dc,&title,rc(sc(31),area.top,area.right-sc(8),area.bottom),mix(p.accent,p.text,0.25),DT_LEFT);
                let middle=(area.top+area.bottom)/2;
                if sc(53)+size.cx<area.right {fill(dc,rc(sc(42)+size.cx,middle,area.right-sc(11),middle+1),p.line,0);}
                SelectObject(dc,previous);DeleteObject(face);DeleteObject(arrow);
            }
            0
        }
        _=>0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn capacity_levels_handle_the_edges(){
        assert_eq!(meter(0,0,250),(0,false));
        assert_eq!(meter(0,1,250),(250,true));
        assert_eq!(meter(1,10,100),(90,false));
        assert_eq!(meter(9,100,100),(91,true));
        assert_eq!(meter(400,100,250),(0,false));
        assert_eq!(meter(u64::MAX/2,u64::MAX,260),(130,false));
    }
    #[test] fn common_widths_and_high_dpi(){
        assert_eq!(width_for(900,13,245,304),291);
        assert_eq!(width_for(1800,26,490,608),582);
        assert_eq!(width_for(222,13,245,304),196);
        assert_eq!(width_for(768,13,245,304),247);
    }
    #[test] fn concise_binary_sizes() {
        assert_eq!(capacity_label(1<<40),"1.00 TB");
        assert_eq!(capacity_label(21<<30),"21.0 GB");
        assert_eq!(capacity_label(500<<30),"500 GB");
        assert_eq!(capacity_label(0),"0 B");
    }
}
