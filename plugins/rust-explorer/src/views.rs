//! Store only customized folders, in the local profile. No writes in browsed folders.
use super::*;
use std::cell::Cell;
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct View {
    pub pictures:bool, pub size:i32, pub sort:usize, pub ascending:bool,
    pub group:bool, pub mixed:bool, pub mix_size:bool, pub width:[i32;3],
}
thread_local! {
    static CURRENT:Cell<Option<View>>=const{Cell::new(None)};
    static BASE:Cell<Option<View>>=const{Cell::new(None)};
}
pub fn current()->Option<View> {CURRENT.get()}
pub fn mixed_for(col:usize)->bool {
    current().map_or_else(|| mixed_marker().exists(),|v| if col==3 {v.mix_size} else {v.mixed})
}
pub fn mixed()->bool {mixed_for(SORT_COL.load(Relaxed))}
pub fn toggle_order() {
    edit(|v| if SORT_COL.load(Relaxed)==3 {v.mix_size = !v.mix_size} else {v.mixed = !v.mixed});
}
fn path_key(dir:&Path)->Option<String> {
    let path=dir.to_str()?;
    if !dir.is_absolute() || path.contains(['\r','\n','\0']) {return None}
    Some(path.replace('/',"\\").trim_end_matches('\\').to_lowercase())
}
fn file(key:&str)->Option<PathBuf> {
    // Deterministic bucket, with a second full key check before use.
    let hash=key.bytes().fold(0xcbf29ce484222325u64,|h,b|(h^b as u64).wrapping_mul(0x100000001b3));
    Some(session::storage()?.join("Views").join(format!("{hash:016x}.view")))
}
// Separate from the view record so changing columns in an older window
// can't overwrite a newer choice. Reuse the same normalized folder key.
fn date_file(dir:&Path)->Option<(String,PathBuf)> {
    let key=path_key(dir)?;
    let path=file(&key)?.with_extension("date");
    Some((key,path))
}
fn parse_date(key:&str,text:&str)->usize {
    let mut lines=text.lines();
    match (lines.next(),lines.next(),lines.next(),lines.next()) {
        (Some("ENDATE1"),Some(folder),Some(id),None) if folder==key => match id.as_bytes() {
            [digit @ b'1'..=b'8'] => (digit-b'0') as usize,
            _=>0,
        },
        _=>0,
    }
}
pub fn saved_date(dir:&Path)->usize {
    let Some((key,path))=date_file(dir) else{return 0};
    fs::read_to_string(path).map_or(0,|text|parse_date(&key,&text))
}
pub fn save_date(dir:&Path,n:usize) {
    let Some((key,path))=date_file(dir) else{return};
    match n {
        0=>{let _=fs::remove_file(path);}
        1..=8=>{let _=session::atomic(&path,format!("ENDATE1\n{key}\n{n}\n").as_bytes());}
        _=>{}
    }
}
fn record(key:&str,v:View)->String {
    format!("EN2\n{key}\n{} {} {} {} {} {} {} {} {} {}\n",v.pictures as u8,v.size,v.sort,v.ascending as u8,
        v.group as u8,v.mixed as u8,v.width[0],v.width[1],v.width[2],v.mix_size as u8)
}
fn parse(key:&str,text:&str)->Option<View> {
    let mut l=text.lines();
    if l.next()?!="EN2" || l.next()?!=key {return None}
    let vals:Vec<i32>=l.next()?.split_ascii_whitespace().map(str::parse).collect::<Result<_,_>>().ok()?;
    let [p,size,s,a,g,m,x,y,z,mix_size]=vals.try_into().ok()?;
    if !THUMB_SIZES.contains(&size) || !(0..=3).contains(&s) ||
        [p,a,g,m,mix_size].iter().any(|b|!matches!(b,0|1)) || [x,y,z].iter().any(|d|!(0..=16000).contains(d)){return None}
    Some(View{pictures:p==1,size,sort:s as usize,ascending:a==1,group:g==1,mixed:m==1,mix_size:mix_size==1,width:[x,y,z]})
}
fn custom(dir:&Path)->Option<View> {
    let key=path_key(dir)?;
    let f=file(&key)?;
    let text=fs::read_to_string(f).ok()?;
    parse(&key,&text)
}
pub fn initialize() {
    BASE.set(Some(View{pictures:thumbs_marker().exists(),size:saved_thumb_size(),
        sort:SORT_COL.load(Relaxed),ascending:SORT_ASC.load(Relaxed),group:false,mixed:mixed_marker().exists(),mix_size:true,width:[0;3]}));
}
fn install(v:Option<View>) {
    CURRENT.set(v);
    if let Some(v)=v {
        SORT_COL.store(v.sort,Relaxed);
        SORT_ASC.store(v.ascending,Relaxed);
    }
}
pub fn set_sort() { edit(|v| {v.sort=SORT_COL.load(Relaxed);v.ascending=SORT_ASC.load(Relaxed);}); }
pub fn edit(change:impl FnOnce(&mut View)){
    if desk() || ui::searching() {return}
    let Some(mut v)=current() else{return};
    let dir=cur_dir();
    let Some(key)=path_key(&dir) else{return};
    change(&mut v);
    install(Some(v));
    if let Some(file)=file(&key) {let _=session::atomic(&file,record(&key,v).as_bytes());}
}
pub fn reset(h:HWND) {
    if let Some(key)=path_key(&cur_dir()) && let Some(file)=file(&key) {
        let _=fs::remove_file(file);
        if downloads::applies(&cur_dir()) {
            save_date(&cur_dir(),0);
            datebar::clear();
        }
        ui::clear_column_widths();
        reload(h);
    }
}
pub fn enter(dir:&Path)->Option<View> {
    let old=current();
    if desk(){return old}
    if let Some(mut base)=BASE.get() {
        base.group=listing::default_group(dir);
        if this_pc(dir) {base.pictures=false;}
        install(Some(custom(dir).unwrap_or(base)));
    }
    old
}
pub fn revert(old:Option<View>) {install(old);}
pub fn apply() {
    if let Some(v)=current() {
        ST.with_borrow_mut(|s|s.thumbs=v.pictures);
        THUMBS.store(v.pictures,Relaxed);
        resize_pictures(v.size);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn date_preferences_are_checked_and_folder_specific() {
        let d=path_key(Path::new("D:/Downloads/")).unwrap();
        let other=path_key(Path::new(r"E:\Downloads")).unwrap();
        for n in 1..=8 {
            let text=format!("ENDATE1\n{d}\n{n}\n");
            assert_eq!(parse_date(&d,&text),n);
            assert_eq!(parse_date(&other,&text),0);
        }
        for bad in ["","-2","9","05","1\n2","9999999999999999999999999"] {
            assert_eq!(parse_date(&d,&format!("ENDATE1\n{d}\n{bad}\n")),0);
        }
        assert_eq!(parse_date(&d,&format!("EN2\n{d}\n5\n")),0);
    }
    #[test] fn separate_folders() {
        let a=path_key(Path::new(r"C:\games\入")).unwrap();
        let b=path_key(Path::new(r"D:\Games\入")).unwrap();
        assert_ne!(a,b);assert_eq!(a,path_key(Path::new("C:/GAMES/入/")).unwrap());
        let v=View{pictures:true,size:128,sort:2,ascending:false,group:true,mixed:true,mix_size:false,width:[45,63,38]};
        assert_eq!(parse(&a,&record(&a,v)),Some(v));assert!(parse(&b,&record(&a,v)).is_none());
        assert!(parse(&a,&record(&a,v).replace("128","123")).is_none());
    }
}
