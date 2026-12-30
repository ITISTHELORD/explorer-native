//! Optional folder handoff. Only a fresh single-view Explorer frame is eligible.
//! No window is closed here. The parent enforces time, identity and input guards.
use super::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::{
    Win32::{
        System::{
            Com::{
                CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            Variant::VARIANT,
        },
        UI::Shell::{Folder2, IShellFolderViewDual, IShellWindows, IWebBrowser2, ShellWindows},
    },
    core::Interface,
};
use windows_sys::Win32::{
    Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_SYSTEM, GetDriveTypeW, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
    },
    System::Threading::{
        OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    },
    UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
};
pub const SINGLE: i32 = 40;
pub const OPENED: i32 = 39;
const REJECT: i32 = 1;
#[derive(Clone, Debug, PartialEq)]
enum Observed {
    Empty(PathBuf),
    Single,
    Reject,
}
fn path_eligible(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() <= 3 || !b[0].is_ascii_alphabetic() || &b[1..3] != b":\\" {
        return false;
    }
    if s[3..].contains([':', '/', '"', '*', '?', '<', '>', '|']) || s.chars().any(char::is_control)
    {
        return false;
    }
    let mut parts = s[3..].split('\\');
    parts.all(|t| {
        !t.is_empty()
            && !t.ends_with(['.', ' '])
            && !t.eq_ignore_ascii_case("$Recycle.Bin")
            && !t.eq_ignore_ascii_case("System Volume Information")
    })
}
fn regular(s: &str) -> bool {
    if !path_eligible(s) {
        return false;
    }
    unsafe {
        let drive = GetDriveTypeW(wide(&s[..3]).as_ptr());
        if !matches!(drive, 2 | 3) {
            return false;
        }
        let attr = GetFileAttributesW(wide(s).as_ptr());
        attr != INVALID_FILE_ATTRIBUTES
            && attr & FILE_ATTRIBUTE_DIRECTORY != 0
            && attr
                & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_SYSTEM)
                == 0
    }
}
fn window(shell: &IShellWindows, h: HWND) -> Option<IWebBrowser2> {
    unsafe {
        let count = shell.Count().ok()?;
        if !(1..=192).contains(&count) {
            return None;
        }
        let mut target = None;
        for i in (0..count).rev() {
            let Ok(item) = shell.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(browser) = item.cast::<IWebBrowser2>() else {
                continue;
            };
            if browser.HWND().ok().is_none_or(|x| x.0 != h as isize) {
                continue;
            }
            if target.is_some() {
                return None;
            }
            target = Some(browser);
        }
        target
    }
}
fn observe(shell: &IShellWindows, h: HWND) -> Option<Observed> {
    unsafe {
        let browser = window(shell, h)?;
        let view = browser
            .Document()
            .ok()?
            .cast::<IShellFolderViewDual>()
            .ok()?;
        let n = view.SelectedItems().ok()?.Count().ok()?;
        if n == 1 {
            return Some(Observed::Single);
        }
        if n != 0 || browser.Busy().ok()?.as_bool() {
            return Some(Observed::Reject);
        }
        let folder = view.Folder().ok()?.cast::<Folder2>().ok()?.Self_().ok()?;
        if !folder.IsFileSystem().ok()?.as_bool()
            || !folder.IsFolder().ok()?.as_bool()
            || !browser
                .LocationURL()
                .ok()?
                .to_string()
                .to_ascii_lowercase()
                .starts_with("file:///")
        {
            return Some(Observed::Reject);
        }
        let dir = folder.Path().ok()?.to_string();
        Some(if regular(&dir) {
            Observed::Empty(dir.into())
        } else {
            Observed::Reject
        })
    }
}
fn quiet(stamp: u32) -> bool {
    let mut stamp_now = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe { GetLastInputInfo(&mut stamp_now) != 0 && stamp_now.dwTime == stamp }
}
fn same_exe(h: HWND, exe: &Path) -> bool {
    unsafe {
        let mut id = 0;
        if GetWindowThreadProcessId(h, &mut id) == 0 {
            return false;
        }
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if p.is_null() {
            return false;
        }
        let mut buf = [0u16; 2048];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, buf.as_mut_ptr(), &mut n) != 0;
        CloseHandle(p);
        ok && n <= buf.len() as u32
            && String::from_utf16(&buf[..n as usize]).is_ok_and(|s| {
                Path::new(&s)
                    .as_os_str()
                    .eq_ignore_ascii_case(exe.as_os_str())
            })
    }
}
// Confirm both the displayed directory and the shell view that Native advertises.
// Multiple registered PIDLs for one Native view are expected and permitted here.
fn displayed(shell: &IShellWindows, exe: &Path, dir: &Path) -> bool {
    let Some(want) = dir.to_str() else {
        return false;
    };
    let native_url = format!("file:///{}", want.replace('\\', "/"));
    unsafe {
        let count = shell.Count().unwrap_or(0);
        if !(1..=192).contains(&count) {
            return false;
        }
        for i in (0..count).rev() {
            let Ok(item) = shell.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(browser) = item.cast::<IWebBrowser2>() else {
                continue;
            };
            let Ok(value) = browser.HWND() else { continue };
            let h = value.0 as HWND;
            if h.is_null() || IsWindowVisible(h) == 0 || IsIconic(h) != 0 {
                continue;
            }
            let mut cls = [0u16; 32];
            let len = GetClassNameW(h, cls.as_mut_ptr(), 32);
            if len != 14
                || !cls[..14]
                    .iter()
                    .copied()
                    .eq("ExplorerNative".encode_utf16())
                || !same_exe(h, exe)
            {
                continue;
            }
            if !browser
                .LocationURL()
                .is_ok_and(|b| b.to_string().eq_ignore_ascii_case(&native_url))
            {
                continue;
            }
            let mut label = vec![0u16; want.encode_utf16().count() + 2];
            let n = GetWindowTextW(h, label.as_mut_ptr(), label.len() as i32);
            if n > 0
                && String::from_utf16(&label[..n as usize])
                    .is_ok_and(|s| s.eq_ignore_ascii_case(want))
            {
                return true;
            }
        }
        false
    }
}
fn route(exe: &Path, h: HWND, stamp: u32, qa: bool) -> Option<i32> {
    let born = Instant::now();
    let stable = || {
        born.elapsed() < Duration::from_millis(3300) && quiet(stamp) && unsafe { IsWindow(h) } != 0
    };
    let shell: IShellWindows =
        unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }.ok()?;
    let mut seen: Option<(PathBuf, Instant)> = None;
    let folder = loop {
        if !stable() || born.elapsed() > Duration::from_millis(1900) {
            return None;
        }
        match observe(&shell, h) {
            Some(Observed::Single) => return Some(SINGLE),
            Some(Observed::Reject) => return None,
            Some(Observed::Empty(dir)) => {
                if qa && !dir.starts_with(exe.parent()?.join("location-test")) {
                    return None;
                }
                if let Some((prior, now)) = seen.as_ref() {
                    if dir != *prior {
                        return None;
                    }
                    if now.elapsed() >= Duration::from_millis(700) {
                        break dir;
                    }
                } else {
                    seen = Some((dir, Instant::now()));
                }
            }
            None if seen.is_some() => return None,
            None => {}
        }
        std::thread::sleep(Duration::from_millis(85));
    };
    let unchanged = || {
        stable() && matches!(observe(&shell,h),Some(Observed::Empty(p)) if p==folder) && stable()
    };
    if !unchanged() {
        return None;
    }
    Command::new(exe)
        .current_dir(exe.parent()?)
        .arg("--from-shell")
        .arg(&folder)
        .spawn()
        .ok()?;
    loop {
        if !unchanged() {
            return None;
        }
        if displayed(&shell, exe, &folder) {
            std::thread::sleep(Duration::from_millis(90));
            return (unchanged() && displayed(&shell, exe, &folder) && stable()).then_some(OPENED);
        }
        std::thread::sleep(Duration::from_millis(70));
    }
}
pub fn inspect() -> i32 {
    let Ok(exe) = std::env::current_exe().map(|p| p.with_file_name("Explorer Native.exe")) else {
        return REJECT;
    };
    let mut args = std::env::args().skip(2);
    let Some(raw) = args.next().and_then(|v| v.parse::<usize>().ok()) else {
        return REJECT;
    };
    let Some(stamp) = args.next().and_then(|v| v.parse::<u32>().ok()) else {
        return REJECT;
    };
    let qa = match args.next().as_deref() {
        None => false,
        Some("generated-only") => true,
        _ => return REJECT,
    };
    if args.next().is_some() {
        return REJECT;
    }
    let h = raw as HWND;
    if h.is_null() || !quiet(stamp) || !exe.is_file() {
        return REJECT;
    }
    if std::thread::Builder::new()
        .stack_size(96 * 1024)
        .spawn(|| {
            std::thread::sleep(Duration::from_secs(5));
            std::process::exit(REJECT);
        })
        .is_err()
    {
        return REJECT;
    }
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        return REJECT;
    }
    let completed = route(&exe, h, stamp, qa);
    unsafe {
        CoUninitialize();
    }
    completed.unwrap_or(REJECT)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_local_only() {
        for d in [r"D:\Downloads", r"C:\Games\Two words, & (new)", r"D:\測試"] {
            assert!(path_eligible(d));
        }
        for d in [
            r"D:\",
            r"\\net\share\dir",
            r"\\?\D:\foo",
            r"C:\.\Downloads",
            r"D:\..\hidden",
            r"D:\folder:ads",
            r"C:\$Recycle.Bin\files",
            r"D:\System Volume Information",
            r"shell:AppsFolder",
            r"A:\trailing.",
            r"Z:\trailing ",
        ] {
            assert!(!path_eligible(d), "{d}");
        }
    }
}
