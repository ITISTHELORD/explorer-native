//! One bounded, local Downloads snapshot. No thumbnails or file contents.
//! It can seed the first paint. Reconcile from the actual directory immediately afterwards.
use super::*;
use std::{cell::Cell,collections::HashSet,io::Read,hash::{DefaultHasher,Hash,Hasher}};
pub const VERIFY:usize=0x5D71;
const MAX:usize=4*1024*1024;
const MIN_ROWS:usize=256;
const MAX_ROWS:usize=32768;
thread_local!{
    static CHECK:Cell<bool>=const{Cell::new(false)};
    static LAST:Cell<Option<u64>>=const{Cell::new(None)};
}
fn file()->Option<PathBuf>{Some(session::storage()?.join("Downloads-v1.cache"))}
pub(super) fn applies(dir:&Path)->bool{
    dir.file_name().is_some_and(|s|s.eq_ignore_ascii_case("Downloads")) || listing::is_downloads(dir)
}
fn signature(buf:&[u8])->u64{
    let mut hash=DefaultHasher::new();buf.hash(&mut hash);hash.finish()
}
fn header(dir:&Path,group:bool)->Option<String>{
    if !applies(dir) {return None}
    let path=dir.to_str()?;
    if path.contains(['\n','\r','\0']) || path.starts_with(r"\\"){return None}
    let m=fs::symlink_metadata(dir).ok()?;
    if !m.is_dir() || m.file_attributes()&(0x400|0x1000|0x40000|0x400000)!=0{return None}
    listing::bucket_refresh();
    let (day,offset)=listing::BCTX.with(|c|(c.get().today,c.get().off));
    Some(format!("END1\n{path}\n{} {} {day} {offset} {} {} {} {} {group}\n",
        m.creation_time(),m.last_write_time(),SHOW_HIDDEN.load(Relaxed),SORT_COL.load(Relaxed),SORT_ASC.load(Relaxed),views::mixed()))
}
fn valid(name:&str)->bool{
    !name.is_empty() && name.len()<=1024 && !name.ends_with(['.',' ']) &&
        !name.contains(['\\','/',':','?','*','"','<','>','|']) && !name.chars().any(char::is_control)
}
fn encode(prefix:&str,rows:&[Row])->Option<Vec<u8>>{
    use std::fmt::Write;
    if !(MIN_ROWS..=MAX_ROWS).contains(&rows.len()){return None}
    let mut data=String::from(prefix);
    for r in rows{
        if r.hdr || !valid(&r.name){return None}
        writeln!(data,"{}\t{}\t{}\t{}",u8::from(r.dir),r.time,if r.dir{0}else{r.size},r.name).ok()?;
        if data.len()>MAX-8{return None}
    }
    let mut data=data.into_bytes();
    data.extend_from_slice(&signature(&data).to_le_bytes());
    Some(data)
}
fn decode(prefix:&str,data:&[u8],group:bool)->Option<Vec<Row>>{
    if !(8..=MAX).contains(&data.len()){return None}
    let (text,check)=data.split_at(data.len()-8);
    if signature(text).to_le_bytes()!=check{return None}
    let body=std::str::from_utf8(text).ok()?.strip_prefix(prefix)?;
    let mut rows=Vec::new();
    let mut seen=HashSet::new();
    for line in body.lines(){
        let mut cols=line.splitn(4,'\t');
        let dir=match cols.next()?{"0"=>false,"1"=>true,_=>return None};
        let time=cols.next()?.parse().ok()?;
        let size=cols.next()?.parse().ok()?;
        let name=cols.next()?;
        if rows.len()>=MAX_ROWS || !valid(name) || !seen.insert(name){return None}
        rows.push(Row{name:name.into(),dir,time,size:if dir{SIZE_UNKNOWN}else{size},hdr:false,
            icon:-1,thumb:-2,grp:if group{listing::bucket(time) as i8}else{-1}});
    }
    (rows.len()>=MIN_ROWS).then_some(rows)
}
pub fn cached(dir:&Path,group:bool)->Option<Vec<Row>>{
    let prefix=header(dir,group)?;
    let f=fs::File::open(file()?).ok()?;
    let info=f.metadata().ok()?;
    if info.len()>MAX as u64 || info.modified().ok()?.elapsed().ok()?.as_secs()>86400{return None}
    // Check current list permission, including after a change of security descriptor.
    fs::read_dir(dir).ok()?.next()?.ok()?;
    let mut data=Vec::with_capacity(info.len() as usize);
    f.take((MAX+1) as u64).read_to_end(&mut data).ok()?;
    let rows=decode(&prefix,&data,group)?;
    LAST.set(Some(signature(&data)));
    Some(rows)
}
pub fn remember(dir:&Path,group:bool,rows:&[Row],watch:&revisit::Watch){
    if !applies(dir){return}
    let Some(path)=file() else{return};
    let Some(prefix)=header(dir,group) else{return};
    let Some(data)=encode(&prefix,rows) else{
        if watch.quiet(){let _=fs::remove_file(path);LAST.set(None);}
        return
    };
    let sig=signature(&data);
    if !watch.quiet() || LAST.get()==Some(sig){return}
    // Write only after successful enumeration. A partial write can never replace a good cache.
    if session::atomic(&path,&data).is_ok(){LAST.set(Some(sig));}
}
pub fn arm(h:HWND,hit:bool){
    unsafe {KillTimer(h,VERIFY);}
    CHECK.set(hit);
    if hit && unsafe{SetTimer(h,VERIFY,160,None)}==0 {
        unsafe{PostMessageW(h,WM_TIMER,VERIFY,0);}
    }
}
pub fn due()->bool{CHECK.get()}
pub fn finished(h:HWND){if CHECK.replace(false){unsafe{KillTimer(h,VERIFY);}}}
pub fn clear(){
    LAST.set(None);
    if let Some(path)=file(){let _=fs::remove_file(path);}
    revisit::forget(&cur_dir());
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn snapshot_validates_rows_and_never_restores_folder_totals(){
        let mut v:Vec<_>=(0..300).map(|i|Row{name:format!("Sample {i}.jpg"),dir:i==0,size:42,time:81,icon:10,thumb:8,hdr:false,grp:0}).collect();
        let data=encode("example\n",&v).unwrap();
        let saved=decode("example\n",&data,false).unwrap();
        assert_eq!(saved[0].size,SIZE_UNKNOWN);
        assert_eq!((saved[7].size,saved[7].icon,saved[7].thumb),(42,-1,-2));
        assert!(decode("wrong\n",&data,false).is_none());
        assert!(decode("example\n",&data[..data.len()-1],false).is_none());
        let mut bad=data;bad[12]^=1;assert!(decode("example\n",&bad,false).is_none());
        v[3].name=v[1].name.clone();
        assert!(decode("example\n",&encode("example\n",&v).unwrap(),false).is_none());
        for s in ["..",r"folder\one",r"D:thing","x\tq","x\n","?","file.txt:ads"]{v[3].name=s.into();assert!(encode("",&v).is_none());}
    }
}
