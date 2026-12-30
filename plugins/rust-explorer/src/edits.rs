//! rust-explorer: the subclassed edit boxes.
//! (split out of main.rs; shares its items through `super::*`).

use super::*;

/// F4 / Ctrl+L / Alt+D: the address box, its text selected.
pub(super) fn address_focus() {
    let edit = ST.with_borrow(|st| st.edit);
    ui::set_asking(false);
    unsafe {
        SetWindowTextW(edit, w(&address_text(&cur_dir())).as_ptr());
        SendMessageW(edit, 0x1501, 0, w("").as_ptr() as isize);
    }
    unsafe {
        ShowWindow(edit, SW_SHOW);
        SetFocus(edit);
    }
    put(edit, EM_SETSEL, 0, -1);
}

/// Updates the address box's search cue text and width for the active search scope.
pub(super) fn update_search_hint() {
    let (edit, tab) = ST.with_borrow(|st| (st.edit, st.tab));
    let hint = w(&search_hint(ui::search_scope(), &cur_dir()));
    unsafe { SendMessageW(edit, 0x1501, 1, hint.as_ptr() as isize) }; // EM_SETCUEBANNER, shown while focused too
    ui::place_edit(tab);
    unsafe { InvalidateRect(tab, ptr::null(), 0) };
}

/// Ctrl+F / F3 / the toolbar focus search and select the prior query for refinement.
pub(super) fn search_focus() {
    let edit = ST.with_borrow(|st| st.edit);
    ui::set_asking(true);
    unsafe {
        ShowWindow(edit, SW_SHOW);
        SetWindowTextW(edit, w(&ui::search_query().unwrap_or_default()).as_ptr());
        SetFocus(edit);
    }
    ui::set_asking(true); // SetFocus ran the focus handlers; the box is still taking a search
    update_search_hint();
    put(edit, EM_SETSEL, 0, -1);
}

/// A filename, even a complete executable name, is a search. Only an explicit
/// location is navigation. No file-system calls, ShellExecute or network probes
/// are needed to distinguish a typed name from a path.
#[derive(Debug, PartialEq, Eq)]
enum Intent<'a> {
    Empty, Query(&'a str), ThisPc, Location(&'a str), Command(&'a str),
}
fn intent(raw:&str, asking:bool, run:bool) -> Intent<'_> {
    let text=raw.trim().trim_matches('"').trim();
    if text.is_empty(){return Intent::Empty;}
    if let Some(q)=text.strip_prefix('?') {
        return if q.trim().is_empty(){Intent::Empty}else{Intent::Query(q.trim())};
    }
    if asking {return Intent::Query(text);}
    if is_this_pc_address(text) || text.eq_ignore_ascii_case(pc_label()) || text.eq_ignore_ascii_case("This PC") {return Intent::ThisPc;}
    let drive=text.as_bytes().get(1)==Some(&b':') && text.as_bytes()[0].is_ascii_alphabetic();
    if drive || text.starts_with(r"\\") || matches!(text,"."|"..") ||
        (text.contains(['\\','/']) && !text.contains(['*','?']) && !text.contains("://")) ||
        text.get(..6).is_some_and(|s|s.eq_ignore_ascii_case("shell:")) || text.starts_with("::{") {
        return Intent::Location(text);
    }
    if run {Intent::Command(text)} else {Intent::Query(text)}
}

pub(super) fn exit_results(h:HWND) {
    if ui::searching() {
        ui::set_asking(false);
        reload(h);
        unsafe {SetFocus(ST.with_borrow(|st|st.list));}
    }
}

/// SAFETY: called by the owning window procedure. Both HWNDs come from the
/// current UI thread and the UTF-16 buffers live through each synchronous call.
pub(super) fn submit(h:HWND, key:usize, run:bool) { unsafe {
    let edit=ST.with_borrow(|st| st.edit);
    if key==13 {
        let mut buf=vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
        let n=GetWindowTextW(edit,buf.as_mut_ptr(),buf.len() as i32) as usize;
        let typed=String::from_utf16_lossy(&buf[..n]);
        match intent(&typed,ui::asking(),run) {
            Intent::Query(q) => {
                SetWindowTextW(edit,w(q).as_ptr());
                search(h,q);
                // Entering results from grouped tiles may have swapped controls.
                SetFocus(ST.with_borrow(|st|st.list));
                return;
            }
            Intent::ThisPc=>load(h,THIS_PC.into()),
            Intent::Location(raw)=>{
                let dir=cur_dir();
                let path=PathBuf::from(raw);
                let mut it=raw.chars();
                let p=if raw=="." {dir}
                    else if raw==".." {up_target(&dir).unwrap_or(dir)}
                    else if raw.len()==2 && it.next().is_some_and(|c|c.is_ascii_alphabetic()) && it.next()==Some(':') { PathBuf::from(format!("{raw}\\")) }
                    else if path.is_relative() && !raw.contains(':') && !this_pc(&dir) {dir.join(&path)}
                    else {path};
                open_path(h,p);
            }
            Intent::Command(raw)=>{navigate::run_address_cmd(h,raw,&cur_dir());}
            Intent::Empty=>exit_results(h),
        }
    } else if ui::searching() {
        exit_results(h);
    }
    let text=ui::search_query().unwrap_or_else(||address_text(&cur_dir()));
    SetWindowTextW(edit,w(&text).as_ptr());
    SetFocus(ST.with_borrow(|st|st.list));
}}

/// Trace of the icon drags (%TEMP%\rx-drag.log), to find out where one stops working. Cheap: a few lines per drag.
pub(super) fn drag_log(s: &str) {
    use std::io::Write;
    let p = std::env::temp_dir().join("rx-drag.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) { let _ = writeln!(f, "{s}"); }
}

/// Ctrl+Backspace in an edit box (it arrives as WM_CHAR 0x7F): deletes back to the start of the previous word.
pub(super) unsafe fn delete_word(h: HWND) {
    unsafe {
        let (mut a, mut b) = (0u32, 0u32);
        SendMessageW(h, EM_GETSEL, &mut a as *mut u32 as usize, &mut b as *mut u32 as isize);
        if a == b {
            let n = GetWindowTextLengthW(h) as usize;
            let mut buf = vec![0u16; n + 1];
            GetWindowTextW(h, buf.as_mut_ptr(), n as i32 + 1);
            let mut i = a as usize;
            while i > 0 && buf[i - 1] == b' ' as u16 { i -= 1; }
            while i > 0 && buf[i - 1] != b' ' as u16 { i -= 1; }
            SendMessageW(h, EM_SETSEL, i, a as isize);
        }
        SendMessageW(h, EM_REPLACESEL, 1, w("").as_ptr() as isize);
    }
}

/// Rename box subclass: Ctrl+Backspace plus layered-desktop refresh while typing.
pub(super) unsafe extern "system" fn label_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_WINDOWPOSCHANGING && !desk() {
            ui::clamp_rename_pos(lp);
        }
        if m == WM_CHAR && wp == 0x7F {
            delete_word(h);
            if desk() { desk_alpha::request_render(ST.with_borrow(|st| st.list)); }
            return 0;
        }
        if m == WM_LABEL_FULL {
            // the thumbnail view shows a shortened label: replace what the list put in the box with the whole name
            let (name, sel) = *Box::from_raw(lp as *mut (Vec<u16>, usize));
            SetWindowTextW(h, name.as_ptr());
            SendMessageW(h, EM_SETSEL, 0, sel as isize);
            return 1;
        }
        let r = CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(LABEL_OLD.load(std::sync::atomic::Ordering::Relaxed)), h, m, wp, lp);
        if desk() && matches!(m, WM_CHAR | WM_KEYDOWN | WM_KEYUP | WM_PASTE | WM_CUT) { desk_alpha::request_render(ST.with_borrow(|st| st.list)); }
        r
    }
}

/// Address bar subclass: Enter / Esc go to the main window, everything else is the normal edit control.
pub(super) unsafe extern "system" fn edit_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if matches!(wp, 13 | 27) && matches!(m, WM_KEYDOWN | WM_CHAR) {
            if m == WM_KEYDOWN && lp & (1<<30)==0 {
                let run = wp==13 && GetKeyState(17)<0 && GetKeyState(16)>=0 && GetKeyState(18)>=0 && !ui::asking();
                PostMessageW(GetAncestor(h, GA_ROOT), WM_GO, wp, run as isize);
            }
            return 0; // WM_CHAR swallowed so there is no beep
        }
        if m == WM_CHAR && wp == 0x7F { delete_word(h); return 0; }
        CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(EDIT_OLD.load(std::sync::atomic::Ordering::Relaxed)), h, m, wp, lp)
    }
}

#[cfg(test)]
mod address_tests {
    use super::*;
    #[test] fn plain_enter_never_launches_the_search_term() {
        for s in ["Report 2026","report.pdf","*.zip","Games","cmd","notepad.exe","task with spaces","Dune.7z","école","2026.12", "ext:rs","report-??.csv"] {
            assert_eq!(intent(s,false,false),Intent::Query(s));
        }
        assert_eq!(intent("  \"My file\" ",false,false),Intent::Query("My file"));
        assert_eq!(intent("  ?  notes ",false,false),Intent::Query("notes"));
        assert_eq!(intent("?",false,false),Intent::Empty);
        assert_eq!(intent("",false,false),Intent::Empty);
        assert_eq!(intent("cmd",false,true),Intent::Command("cmd"));
        assert_eq!(intent("cmd",true,true),Intent::Query("cmd"));
    }
    #[test] fn path_and_search_stay_distinct() {
        for s in [r"D:",r"C:\",r"D:\Two Words\Games",r"\\example\public",r"\\?\D:\path",r"..\saves",r".\photos",r"one\two","D:/example",".",".."] {
            assert_eq!(intent(s,false,false),Intent::Location(s));
            assert_eq!(intent(s,true,false),Intent::Query(s));
        }
        assert_eq!(intent("shell:MyComputerFolder",false,false),Intent::ThisPc);
        assert_eq!(intent("This PC",false,false),Intent::ThisPc);
        assert_eq!(intent("This PC",true,false),Intent::Query("This PC"));
    }
}
