//! Classic command groups, drawn with the same DPI and palette as WinRust.
#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::cell::Cell;
use ui::{sc,pal,fill,text,mix,font};
use windows_sys::Win32::Graphics::Gdi::{HDC,SelectObject,DeleteObject,DT_CENTER};
thread_local! {
    static PAGE:Cell<usize>=const{Cell::new(0)};
    static OPEN:Cell<bool>=const{Cell::new(true)};
    static HOT:Cell<usize>=const{Cell::new(0)};
    static DOWN:Cell<usize>=const{Cell::new(0)};
}
fn marker()->PathBuf {mixed_marker().with_file_name("fold-ribbon")}
pub fn init(){hover::init();datebar::init();OPEN.set(!marker().exists());}
pub fn expanded()->bool {OPEN.get()}
#[cfg(test)] pub fn open_for_test(value:bool){OPEN.set(value);}
pub fn height()->i32 {if OPEN.get(){88}else{25}}
#[derive(Clone,Copy)]
struct Cmd(usize,&'static str,&'static str,&'static str);
const HOME:&[Cmd]=&[
    Cmd(61,"\u{E718}","Pin / unpin","Access"),
    Cmd(11,"\u{E8C8}","Copy","Clipboard"),Cmd(12,"\u{E77F}","Paste","Clipboard"),
    Cmd(10,"\u{E8C6}","Cut","Clipboard"),Cmd(62,"\u{E71B}","Copy path","Clipboard"),
    Cmd(14,"\u{E74D}","Delete","Organise"),Cmd(13,"\u{E8AC}","Rename","Organise"),
    Cmd(63,"\u{E8F4}","New folder","New"),Cmd(24,"\u{E710}","New item","New"),
    Cmd(64,"\u{E946}","Properties","Open"),Cmd(65,"\u{E8E5}","Open","Open"),Cmd(84,"\u{E756}","Terminal","Open"),
    Cmd(66,"\u{E8B3}","Select all","Select"),Cmd(67,"\u{E739}","None","Select"),Cmd(68,"\u{E8AB}","Invert","Select")
];
const SHARE:&[Cmd]=&[
    Cmd(69,"\u{E72D}","Share","Send"),Cmd(62,"\u{E71B}","Copy path","Send"),
    Cmd(70,"\u{F012}","Create ZIP","Archive"),Cmd(71,"\u{E8B7}","Extract here","Archive"),
    Cmd(64,"\u{E946}","Properties","File"),Cmd(72,"\u{E785}","In use by","File")
];
const VIEW:&[Cmd]=&[
    Cmd(73,"\u{EA37}","Details","Layout"),Cmd(74,"\u{E8FD}","Small","Layout"),Cmd(75,"\u{E8A9}","Medium","Layout"),
    Cmd(76,"\u{E91B}","Large","Layout"),Cmd(77,"\u{E80A}","Extra large","Layout"),
    Cmd(78,"\u{E8CB}","Sort by","Arrange"),Cmd(79,"\u{E823}","Date groups","Arrange"),
    Cmd(80,"\u{E7B3}","Hidden","Show"),Cmd(26,"\u{E946}","Info pane","Show"),
    Cmd(81,"\u{E9D9}","Sizes","Show"),Cmd(82,"\u{E777}","Reset folder","Settings"),Cmd(97,"\u{E8EF}","Fast groups","Settings"),Cmd(98,"\u{E946}","Hover info","Settings")
];
const COMPUTER:&[Cmd]=&[
    Cmd(110,"\u{E8E5}","Open","Drive"),Cmd(111,"\u{E8A7}","New tab","Drive"),
    Cmd(112,"\u{E946}","Properties","Drive"),Cmd(113,"\u{E756}","Terminal","Drive"),
    Cmd(114,"\u{E72C}","Refresh","Computer"),Cmd(115,"\u{E8A9}","Tiles","Layout"),
    Cmd(116,"\u{EA37}","Details","Layout"),Cmd(117,"\u{E7F1}","Map drive","Network"),
    Cmd(118,"\u{E88E}","USB drives","Settings"),Cmd(23,"\u{E712}","Options","Settings")
];
const PC_VIEW:&[Cmd]=&[
    Cmd(115,"\u{E8A9}","Tiles","Layout"),Cmd(116,"\u{EA37}","Details","Layout"),
    Cmd(26,"\u{E946}","Info pane","Show"),Cmd(89,"\u{E8D7}","Compact","Navigation"),
    Cmd(94,"\u{E8A1}","Pane items","Navigation"),Cmd(114,"\u{E72C}","Refresh","Computer")
];
const TOOLS:&[Cmd]=&[
    Cmd(9,"\u{E721}","Search","Find"),Cmd(83,"\u{E773}","Everything","Find"),
    Cmd(119,"\u{E8AB}","Transfers","Files"),Cmd(120,"\u{E8C8}","Copy to","Files"),Cmd(121,"\u{E8DE}","Move to","Files"),
    Cmd(72,"\u{E785}","In use by","Files"),
    Cmd(85,"\u{E8B7}","Explorer","Windows"),Cmd(86,"\u{E74D}","Recycle Bin","Windows"),
    Cmd(87,"\u{E80F}","Home","Go to"),Cmd(88,"\u{E8A5}","New window","Go to"),
    Cmd(95,"\u{E753}","OneDrive","Navigation"),Cmd(89,"\u{E8D7}","Compact","Navigation"),Cmd(94,"\u{E8A1}","Pane items","Navigation"),Cmd(90,"\u{E81C}","Import pins","Navigation"),
    Cmd(118,"\u{E88E}","USB drives","Devices"),Cmd(23,"\u{E712}","Options","Folder")
];
fn computer()->bool{!ui::searching() && ST.with(|v|v.try_borrow().is_ok_and(|s|this_pc(&s.dir)))}
fn commands()->&'static [Cmd] {
    if computer() {[COMPUTER,SHARE,PC_VIEW,TOOLS][PAGE.get()]}else{[HOME,SHARE,VIEW,TOOLS][PAGE.get()]}
}
fn rect(l:i32,t:i32,r:i32,b:i32)->RECT{RECT{left:l,top:sc(t),right:r,bottom:sc(b)}}
fn boxes(width:i32,mut f:impl FnMut(Cmd,RECT)){
    for (i,s) in [if computer(){"Computer"}else{"Home"},"Share","View","Tools"].iter().enumerate(){
        let x=sc(67+i as i32*70);
        f(Cmd(501+i,"",s,""),rect(x,32,x+sc(70),57));
    }
    f(Cmd(500,"","File",""),rect(sc(7),32,sc(67),57));
    if width>=sc(560) {f(Cmd(96,"","Reveal copied path",""),rect(width-sc(186),33,width-sc(47),56));}
    f(Cmd(505,"","",""),rect(width-sc(38),32,width-sc(4),57));
    if !OPEN.get(){return}
    let items=commands();
    let w=((width-sc(16))/items.len() as i32).clamp(sc(64),sc(101));
    for (i,&cmd) in items.iter().enumerate() {
        let x=sc(8)+w*i as i32;
        if x+w>width-sc(5) || (i+1<items.len() && x+w*2>width-sc(5)) {
            f(Cmd(506,"\u{E712}","More",""),rect(x,58,width-sc(5),105));break
        }
        f(cmd,rect(x,58,x+w,105));
    }
}
fn hit(h:HWND,x:i32,y:i32)->usize{
    if y<sc(32) || y>=sc(32+height()){return 0}
    let mut r=RECT::default(); unsafe{GetClientRect(h,&mut r);}
    let mut id=0;
    boxes(r.right,|c,b|if x>=b.left && y>=b.top && x<b.right && y<b.bottom {id=c.0});
    id
}
pub unsafe fn draw(dc:HDC,width:i32) {
    let p=pal();let surface=mix(p.bg,p.text,0.055);
    let face=font(12,400,ui::ui_face()) as *mut _;
    let small=font(11,400,ui::ui_face()) as *mut _;
    let icons=font(21,400,winrust_common::style::icon_face()) as *mut _;
    let orig=SelectObject(dc,face);
    if OPEN.get() {fill(dc,rect(0,57,width,120),surface,0);}
    let mut group="";let mut left=0;let mut right=0;
    let caption=|s:&str,l,r|{SelectObject(dc,small);text(dc,s,rect(l,104,r,119),p.dim,DT_CENTER);};
    boxes(width,|Cmd(id,glyph,name,section),r| {
        let hot=id==HOT.get();
        let selected=id==501+PAGE.get() && OPEN.get();
        if id==500 {fill(dc,r,mix(p.bg,p.accent,0.32),sc(3));}
        else if id==96 {fill(dc,r,mix(p.bg,p.accent,if hot{0.29}else{0.14}),sc(5));}
        else if selected || hot {fill(dc,r,if hot {p.hover}else{surface},sc(3));}
        if id==505 {
            SelectObject(dc,icons);text(dc,if OPEN.get(){"\u{E70E}"}else{"\u{E70D}"},r,p.text,DT_CENTER);
        } else if glyph.is_empty(){
            SelectObject(dc,face);text(dc,name,r,if selected || id==500 || id==96 {p.accent}else{p.text},DT_CENTER);
        } else {
            if group!=section {
                if !group.is_empty() {caption(group,left,right);fill(dc,rect(r.left,62,r.left+1,115),p.line,0);}
                group=section;left=r.left;
            }
            right=r.right;
            let active=match id {
                115=>ui::drive_tiles::enabled(),116=>!ui::drive_tiles::enabled(),
                73=>!THUMBS.load(Relaxed),
                74..=77=>THUMBS.load(Relaxed) && [16,48,96,256][id-74]==saved_thumb_size(),
                79=>views::current().is_some_and(|v|v.group),80=>SHOW_HIDDEN.load(Relaxed),
                98=>hover::enabled(),97=>datebar::fast(),95=>!ui::onedrive_hidden(),26=>details::enabled(),89=>ui::compact_nav(),83=>indexed::using_index(),
                _=>false,
            };
            let tone=if id==14 {mix(p.text,0x5353fa,0.8)}else if active || hot{p.accent}else{mix(p.text,p.accent,0.35)};
            SelectObject(dc,icons);text(dc,glyph,rect(r.left,59,r.right,85),tone,DT_CENTER);
            SelectObject(dc,face);text(dc,name,rect(r.left,84,r.right,102),if active{p.accent}else{p.text},DT_CENTER);
            if active{fill(dc,rect(r.left+sc(15),102,r.right-sc(15),104),p.accent,0);}
        }
    });
    if !group.is_empty(){caption(group,left,right);}
    SelectObject(dc,orig);
    for o in [face,small,icons]{DeleteObject(o);}
}
pub unsafe fn input(h:HWND,msg:u32,x:i32,y:i32)->bool{
    if !matches!(msg,WM_MOUSEMOVE|WM_LBUTTONUP|WM_LBUTTONDOWN|WM_LBUTTONDBLCLK|WM_CAPTURECHANGED|0x2a3){return false}
    if msg==WM_CAPTURECHANGED {DOWN.set(0);return false}
    let id=if msg==0x2a3 {0}else{hit(h,x,y)};
    if HOT.replace(id)!=id {InvalidateRect(h,ptr::null(),0);}
    if (msg==WM_LBUTTONDOWN||msg==WM_LBUTTONDBLCLK) && id>0 {DOWN.set(id);SetCapture(h);return true;}
    if msg==WM_LBUTTONUP {
        let d=DOWN.replace(0);
        if d!=0 {
            if GetCapture()==h {ReleaseCapture();}
            if d==id {PostMessageW(GetParent(h),ui::WM_UI,900,id as isize);}
            return true
        }
    }
    false
}
pub unsafe fn toggle(h:HWND,open:bool){
    if open!=OPEN.replace(open) {
        if marker().exists()==open {flip_marker(&marker());}
        let mut r=RECT::default();GetClientRect(h,&mut r);ui::layout_children(r.right,r.bottom);
    }
    InvalidateRect(ST.with_borrow(|s|s.tab),ptr::null(),0);
}
pub(super) unsafe fn popup(h:HWND,items:&[(usize,&str)])->usize {
    let m=CreatePopupMenu();
    for &(k,name) in items {AppendMenuW(m,MF_STRING,k,w(name).as_ptr());}
    let mut pt=POINT::default(); GetCursorPos(&mut pt);
    let id=TrackPopupMenu(m,TPM_RETURNCMD|TPM_RIGHTBUTTON,pt.x,pt.y,0,h,ptr::null());
    DestroyMenu(m);id as usize
}
unsafe fn selection(list:HWND,mode:usize) {
    let n=put(list,LVM_GETITEMCOUNT,0,0).max(0) as usize;
    let mut it=LVITEMW::default();it.stateMask=LVIS_SELECTED;
    if mode==68 {
        put(list,WM_SETREDRAW,0,0);
        for i in 0..n {
            if ST.with_borrow(|s|s.rows.get(i).is_some_and(|r|r.hdr)){continue}
            it.state=if put(list,LVM_GETITEMSTATE,i,LVIS_SELECTED as isize)!=0{0}else{LVIS_SELECTED};
            put(list,LVM_SETITEMSTATE,i,&it as *const _ as isize);
        }
        put(list,WM_SETREDRAW,1,0);InvalidateRect(list,ptr::null(),0);
    } else {
        it.state=if mode==66 {LVIS_SELECTED}else{0};
        put(list,LVM_SETITEMSTATE,usize::MAX,&it as *const _ as isize);
    }
}
pub unsafe fn run(h:HWND,mut id:usize){
    match id {
        96=>{reveal::run(h);return}
        95=>{ui::toggle_pane_item(h,32);return}
        94=>{
            if !ui::compact_nav(){warn(h,"Turn on Compact to choose the rows in the compact navigation pane.");return}
            let rows=[(1,"Home"),(2,"Recycle Bin"),(4,"This PC heading"),(8,"Map network drive"),(16,"Pin symbols"),(32,"OneDrive if available"),(64,"Linux distributions"),(128,"Portable devices")];
            let names=rows.iter().map(|&(bit,label)|{
                let hidden=if bit==32{ui::onedrive_hidden()}else{ui::pane_hidden(bit)};
                format!("{}  {}",if hidden{"   "}else{"✓"},label)
            }).collect::<Vec<_>>();
            let pick=popup(h,&rows.iter().zip(&names).map(|(&(bit,_),s)|(bit as usize,s.as_str())).collect::<Vec<_>>());
            if pick!=0 {ui::toggle_pane_item(h,pick as u8);}
            return
        }
        93=>{
            let labels=ST.with_borrow(|s|s.tabs.iter().enumerate().map(|(i,t)|
                format!("{}{}   {}",if i==s.active{"✓ "}else{""},i+1,t.dir.to_string_lossy().replace('&',"&&"))).collect::<Vec<_>>());
            let pick=popup(h,&labels.iter().enumerate().map(|(i,t)|(i+1,t.as_str())).collect::<Vec<_>>());
            if pick>0 && pick<=labels.len(){tab_select(h,pick-1);}
            return
        }
        500=>id=popup(h,&[(88,"New window"),(91,"New tab"),(99,"Reopen closed tab"),(100,"Duplicate tab"),(122,"Undo"),(123,"Redo"),(96,"Reveal copied path"),(101,"Clear Downloads cache"),(85,"Open in Windows Explorer"),(84,"Open terminal here"),(92,"Close window")]),
        501..=504=>{let same=PAGE.replace(id-501)==id-501;toggle(h,!same || !OPEN.get());return}
        505=>{toggle(h,!OPEN.get());return}
        506=>id=popup(h,&commands().iter().map(|c|(c.0,c.2)).collect::<Vec<_>>()),
        _=>{}
    }
    if id==118 {drive_options::menu(h);return}
    if id==119 {transfer::menu(h);return}
    if id==122 {undo_last(h);return}
    if id==123 {redo_last(h);return}
    if (110..=117).contains(&id) && showing_drives() {
        match id {
            114=>{ui::nav_refresh();reload(h);}
            115|116=>ui::drive_tiles::select(h,id==115),
            117=>{
                let owner=h as usize;
                std::thread::spawn(move||{
                    map_drive_dialog(owner as HWND);
                    unsafe {PostMessageW(owner as HWND,ui::WM_UI,7,0);}
                });
            }
            _=>{
                let list=ST.with_borrow(|s|s.list);
                let Some(path)=drive_at(put(list,LVM_GETNEXTITEM,usize::MAX,LVNI_SELECTED as isize)) else {warn(h,"Select a drive first.");return};
                match id {
                    110=>open_path(h,path),
                    111=>tab_insert(h,ST.with_borrow(|s|s.active+1),path,true),
                    112=>properties(&path),
                    113 if console_dir(&path)=>open_term(h,&path),
                    _=>warn(h,"This drive is not ready for Terminal.")
                }
            }
        }
        return
    }
    if id==101 {downloads::clear();return}
    if id==99 {navigate::reopen(h);return}
    if id==100 {let n=ST.with_borrow(|s|s.active+1);tab_insert(h,n,cur_dir(),true);return}
    if id==97 {datebar::toggle();reload(h);return}
    if id==98 {hover::toggle();InvalidateRect(ST.with_borrow(|st|st.tab),ptr::null(),0);return}
    if id==96 {reveal::run(h);return}
    if id==0{return}
    let (list,dir,paths)=selected();
    if (matches!(id,10|11|13|14|62|65|69..=72|120|121)) && paths.is_empty() {warn(h,"Select a file or folder first.");return}
    if matches!(id,12|13|14|63|70|71|120|121) && (this_pc(&dir) || in_zip() || sh::is_portable(&dir)) {warn(h,"Choose a regular file system folder for this operation.");return}
    match id {
        120|121=>transfer::send(h,paths,&dir,id==121),
        9..=14|23|24|26=>{PostMessageW(h,ui::WM_UI,id,0);}
        61=>{
            let p=match paths.as_slice(){[p] if p.is_dir()=>p, _=>&dir};
            if let Some(action)=ui::pin_action(p){edit_pin(h,p,action)}else{warn(h,"Choose a folder to change Quick access.")}
        }
        62=>{let _=sh::clip_text(h,&path_text(&paths));}
        63=>create_entry(h,&dir,true),
        64=>if paths.is_empty(){properties(&dir)}else{properties_many(h,&paths)},
        65=>if let Some(p)=paths.first(){activate(h,p.clone(),false)},
        66..=68=>selection(list,id),
        69=>{
            let entries=share::build_entries(&paths);
            let code=popup(h,&entries.iter().map(|e|(e.id as usize,e.label.as_str())).collect::<Vec<_>>());
            if code!=0 {share::execute(h,code as u32,&entries,&paths);}
        }
        70=>{
            let label=if paths.len()==1 {paths[0].file_stem()}else{dir.file_name()}.and_then(|s|s.to_str()).unwrap_or("Archive");
            let dest=jobs::free_name(&dir,&format!("{label}.zip"),false);jobs::zip(h as isize,paths,dest);
        }
        71=>if paths.iter().all(|p|jobs::is_archive(p)){let _=jobs::extract(h as isize,paths,dir);}else{warn(h,"Select a supported archive.")}
        72=>locks::show(h,&paths),
        73=>set_thumbs(h,false),
        74..=77=>if !showing_drives(){set_thumb_size(h,[viewmode::SMALL,48,96,256][id-74]);},
        78=>{
            let choice=popup(h,&[(1,"Name"),(2,"Date modified"),(3,"Type"),(4,"Size"),(5,"Ascending"),(6,"Descending"),(7,"Toggle folders first")]);
            match choice {
                1..=4=>SORT_COL.store(choice-1,Relaxed),
                5|6=>SORT_ASC.store(choice==5,Relaxed),
                7=>views::toggle_order(),
                _=>return
            }
            views::set_sort();reload(h);
        }
        79=>{set_group(&dir,!group_on(&dir));reload(h);}
        80=>{SHOW_HIDDEN.fetch_xor(true,Relaxed);reload(h);}
        81=>calc_dir_folder_sizes(h,false,None),
        82=>views::reset(h),
        83=>{indexed::toggle();reload(h);}
        84=>if console_dir(&dir) {open_term(h,&dir)} else {warn(h,"Open a file system folder to use Terminal.")},
        85=>indexed::windows_folder(h,&dir),
        86=>activate(h,BIN.into(),false),
        87=>if let Some(p)=env::var_os("USERPROFILE"){load(h,p.into())},
        88=>if let Err(e)=navigate::new_window(&dir){warn(h,&e.to_string());},
        89=>ui::toggle_compact(h),
        90=>{if let Err(e)=pins::merge_explorer(){warn(h,&e.to_string());}ui::nav_refresh_pins();}
        91=>{tab_new();reload(h);}
        92=>{PostMessageW(h,WM_CLOSE,0,0);}
        _=>{}
    }
}
