//! Observe only brand-new File Explorer top level windows. No injected code,
//! no existing window enumeration or title collection. A short-lived child
//! checks the shell view and asks Native for an exact file or folder match.
use super::*;
use std::cell::Cell;
use std::path::PathBuf;
use windows_sys::Win32::{
    System::{
        SystemInformation::{GetTickCount, GetWindowsDirectoryW},
        Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
    },
    UI::{
        Accessibility::*,
        Input::KeyboardAndMouse::{GetLastInputInfo, IsWindowEnabled, LASTINPUTINFO},
    },
};
const CONFIRMED: i32 = 38;
pub const STATUS: u32 = WM_APP + 49;
pub const FOLDER_STATUS: u32 = WM_APP + 51;
pub const TEST_STATE: u32 = WM_APP + 50;
use std::sync::atomic::{AtomicIsize, Ordering};
static REPORT: AtomicIsize = AtomicIsize::new(0);
thread_local! {
    static SEND:RefCell<Option<mpsc::SyncSender<Event>>>=const{RefCell::new(None)};
    static ACTIVE:Cell<bool>=const{Cell::new(false)};
    static FOLDERS:Cell<bool>=const{Cell::new(false)};
    static LAB:Cell<bool>=const{Cell::new(false)};
}
pub fn active() -> isize {
    ACTIVE.get() as isize
}
pub fn folders_active() -> isize {
    FOLDERS.get() as isize
}
pub fn report() -> isize {
    if LAB.get() {
        REPORT.load(Ordering::Relaxed)
    } else {
        0
    }
}
fn debug(qa: bool, n: isize) {
    if qa {
        REPORT.store(n, Ordering::Relaxed);
    }
}
#[derive(Clone, Copy)]
struct Event {
    raw: usize,
    pid: u32,
    thread: u32,
    created: u32,
    input: u32,
}
fn last() -> Option<u32> {
    let mut stamp = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    (unsafe { GetLastInputInfo(&mut stamp) } != 0).then_some(stamp.dwTime)
}
fn cabinet(h: HWND) -> bool {
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(h, class.as_mut_ptr(), 32) };
    len == 13
        && class[..13]
            .iter()
            .copied()
            .eq("CabinetWClass".encode_utf16())
}
fn fresh(created: u32, input: u32, now: u32) -> bool {
    now.wrapping_sub(created) <= 4100 && created.wrapping_sub(input) < 0x80000000
}
fn explorer(pid: u32) -> bool {
    unsafe {
        let mut win = [0u16; 1024];
        let n = GetWindowsDirectoryW(win.as_mut_ptr(), win.len() as u32) as usize;
        if n == 0 || n >= win.len() {
            return false;
        }
        let expected = PathBuf::from(String::from_utf16_lossy(&win[..n])).join("explorer.exe");
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return false;
        }
        let mut app = [0u16; 1024];
        let mut size = app.len() as u32;
        let ok = QueryFullProcessImageNameW(p, 0, app.as_mut_ptr(), &mut size) != 0;
        CloseHandle(p);
        ok && size <= 1024
            && expected.as_os_str().eq_ignore_ascii_case(
                Path::new(&String::from_utf16_lossy(&app[..size as usize])).as_os_str(),
            )
    }
}
impl Event {
    fn same(&self) -> bool {
        let h = self.raw as HWND;
        let mut pid = 0;
        unsafe {
            fresh(self.created, self.input, GetTickCount())
                && last() == Some(self.input)
                && cabinet(h)
                && GetWindowThreadProcessId(h, &mut pid) == self.thread
                && pid == self.pid
                && GetAncestor(h, GA_ROOT) == h
                && GetWindow(h, GW_OWNER).is_null()
        }
    }
    fn single_window(&self) -> bool {
        let h = self.raw as HWND;
        unsafe {
            let tab = wide("ShellTabWindowClass");
            let first = FindWindowExW(h, null_mut(), tab.as_ptr(), null());
            IsWindowVisible(h) != 0
                && IsIconic(h) == 0
                && IsWindowEnabled(h) != 0
                && (first.is_null() || FindWindowExW(h, first, tab.as_ptr(), null()).is_null())
                && GetLastActivePopup(h) == h
        }
    }
    fn handle(self, app: &Path, qa: bool, also_folders: bool) {
        debug(qa, 1);
        if !self.same() || !explorer(self.pid) {
            debug(qa, 2);
            return;
        }
        let h = self.raw as HWND;
        let mut cmd = Command::new(app);
        cmd.current_dir(app.parent().unwrap())
            .arg("--inspect-native-location")
            .arg(self.raw.to_string())
            .arg(self.input.to_string());
        if qa {
            cmd.arg("generated-only");
        }
        // Wait for the shell to make its initial selection. Never infer a
        // request from a click in an already-open window.
        for _ in 0..50 {
            if !self.same() {
                debug(qa, 3);
                return;
            }
            if self.single_window() {
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        if !self.single_window() || !self.same() {
            debug(qa, 4);
            return;
        }
        let mut outcome = folders::SINGLE;
        if also_folders {
            let Ok(helper) = std::env::current_exe() else {
                return;
            };
            let mut probe = Command::new(helper);
            probe
                .current_dir(app.parent().unwrap())
                .arg("--inspect-ordinary")
                .arg(self.raw.to_string())
                .arg(self.input.to_string());
            if qa {
                probe.arg("generated-only");
            }
            outcome = probe.status().ok().and_then(|rc| rc.code()).unwrap_or(-1);
        }
        let expected = if outcome == folders::SINGLE {
            if !self.same() || !self.single_window() {
                return;
            }
            let Ok(result) = cmd.status() else {
                debug(qa, 5);
                return;
            };
            outcome = result.code().unwrap_or(-1);
            CONFIRMED
        } else {
            folders::OPENED
        };
        if last() != Some(self.input) {
            debug(qa, 9);
            return;
        }
        if outcome != expected {
            debug(qa, 100 + outcome as isize);
            return;
        }
        if !self.same() || !self.single_window() || !explorer(self.pid) || !self.same() {
            debug(qa, 6);
            return;
        }
        // This is the only close in the handoff. No input, one new HWND, the
        // same Explorer process/thread, and exact file or folder in both views.
        let ok = unsafe { PostMessageW(h, WM_CLOSE, 0, 0) } != 0;
        debug(qa, if ok { 8 } else { 7 });
    }
}
unsafe extern "system" fn created(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    child: i32,
    thread: u32,
    tick: u32,
) {
    if event != EVENT_OBJECT_CREATE
        || object != OBJID_WINDOW
        || child != 0
        || h.is_null()
        || !cabinet(h)
    {
        return;
    }
    let mut pid = 0;
    let tid = unsafe { GetWindowThreadProcessId(h, &mut pid) };
    if pid == 0 || tid == 0 || thread != tid {
        return;
    }
    let Some(input) = last() else { return };
    if !fresh(tick, input, unsafe { GetTickCount() }) {
        return;
    }
    let request = Event {
        raw: h as usize,
        pid,
        thread,
        created: tick,
        input,
    };
    SEND.with_borrow(|slot| {
        if let Some(tx) = slot {
            let _ = tx.try_send(request);
        }
    });
}
pub struct Watch(HWINEVENTHOOK);
impl Watch {
    pub fn start(exe: &Path, qa: bool, also_folders: bool) -> Option<Self> {
        let app = exe.to_owned();
        let (send, take) = mpsc::sync_channel::<Event>(6);
        std::thread::Builder::new()
            .name("File location".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                while let Ok(job) = take.recv() {
                    job.handle(&app, qa, also_folders);
                }
            })
            .ok()?;
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_CREATE,
                null_mut(),
                Some(created),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        };
        if hook.is_null() {
            return None;
        }
        SEND.set(Some(send));
        ACTIVE.set(true);
        FOLDERS.set(also_folders);
        LAB.set(qa);
        Some(Self(hook))
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            UnhookWinEvent(self.0);
        }
        SEND.set(None);
        ACTIVE.set(false);
        FOLDERS.set(false);
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn no_stale_or_interacted_window() {
        assert!(super::fresh(2000, 1990, 3100));
        assert!(super::fresh(2000, 2000, 2000));
        assert!(!super::fresh(2000, 2001, 2100));
        assert!(!super::fresh(2000, 1920, 6600));
        assert!(super::fresh(10, u32::MAX - 100, 215));
        assert!(super::fresh(u32::MAX - 140, u32::MAX - 250, 500));
    }
}
