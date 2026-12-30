#![windows_subsystem = "windows"]
//! Per-user integration with the companion Explorer Native executable.
//! Drive-only mode by default. Win+E, file location and ordinary folders are opt-in.
mod arrivals;
mod folders;
mod locations;
mod shortcut;
mod volume;
use std::{
    cell::RefCell,
    path::Path,
    process::{Command, ExitCode},
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::GetLogicalDrives,
    System::{Diagnostics::Debug::*, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::WindowsAndMessaging::*,
};
const CLASS: &str = "ExplorerNative.VolumeEvents.2";
const VOLUMES: u32 = WM_APP + 47;
const STATUS: u32 = WM_APP + 48;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
static USB: AtomicBool = AtomicBool::new(true);
thread_local! {
    static OPEN:RefCell<Option<mpsc::SyncSender<()>>>=const{RefCell::new(None)};
    static MODE:std::cell::Cell<isize>=const{std::cell::Cell::new(0)};
}
fn open_pc() {
    OPEN.with_borrow(|sender| {
        if let Some(tx) = sender {
            let _ = tx.try_send(());
        }
    });
}
fn launch_pc(app: &Path) -> bool {
    Command::new(app)
        .current_dir(app.parent().unwrap())
        .arg("--win-e")
        .spawn()
        .is_ok()
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Notice {
    Change(u32, u32),
    Reset,
}
thread_local! {static TX:RefCell<Option<Sender<Notice>>>=const{RefCell::new(None)};}
fn submit(n: Notice) {
    TX.with_borrow(|tx| {
        if let Some(tx) = tx {
            let _ = tx.send(n);
        }
    });
}

unsafe fn notice(code: u32, data: LPARAM) -> Option<Notice> {
    if code == DBT_DEVNODES_CHANGED {
        return Some(Notice::Change(0, 0));
    }
    if !matches!(code, DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE) || data == 0 {
        return None;
    }
    // Windows supplies this broadcast buffer only during WM_DEVICECHANGE.
    // Copy just the letter bitset before returning to the message pump.
    let hdr = unsafe { (data as *const DEV_BROADCAST_HDR).read_unaligned() };
    if hdr.dbch_devicetype != DBT_DEVTYP_VOLUME
        || hdr.dbch_size < (std::mem::offset_of!(DEV_BROADCAST_VOLUME, dbcv_flags) + 2) as u32
    {
        return None;
    }
    let p = data as *const DEV_BROADCAST_VOLUME;
    if unsafe { (&raw const (*p).dbcv_flags).read_unaligned() } & DBTF_NET != 0 {
        return None;
    }
    let mask = unsafe { (&raw const (*p).dbcv_unitmask).read_unaligned() } & arrivals::ALL;
    if mask == 0 {
        return None;
    }
    Some(if code == DBT_DEVICEARRIVAL {
        Notice::Change(mask, 0)
    } else {
        Notice::Change(0, mask)
    })
}

unsafe extern "system" fn handle(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            locations::STATUS => locations::active(),
            locations::FOLDER_STATUS => locations::folders_active(),
            locations::TEST_STATE => locations::report(),
            STATUS => MODE.get(),
            WM_HOTKEY if wp == shortcut::KEY_ID as usize => {
                open_pc();
                0
            }
            shortcut::OPEN => {
                open_pc();
                0
            }
            VOLUMES => {
                if matches!(wp, 1 | 2) {
                    USB.store(wp == 1, Relaxed);
                    submit(Notice::Reset);
                }
                USB.load(Relaxed) as isize
            }
            WM_DEVICECHANGE if USB.load(Relaxed) => {
                if let Some(n) = notice(wp as u32, lp) {
                    submit(n);
                }
                1
            }
            WM_POWERBROADCAST => {
                if wp == PBT_APMRESUMEAUTOMATIC as usize {
                    submit(Notice::Reset);
                }
                1
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(w, msg, wp, lp),
        }
    }
}

fn forward(exe: &Path, mask: u32) -> bool {
    let roots: Vec<_> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(arrivals::root)
        .collect();
    !roots.is_empty()
        && Command::new(exe)
            .current_dir(exe.parent().unwrap())
            .arg("--drive-arrived")
            .args(roots)
            .spawn()
            .is_ok()
}

fn worker(rx: Receiver<Notice>, mut state: arrivals::State, app: &Path) {
    let mut delay = None;
    loop {
        // Sleep indefinitely between device notifications. A short bounded
        // settling window covers USB bridges and delayed mount points.
        let n = match delay {
            None => match rx.recv() {
                Ok(n) => n,
                Err(_) => return,
            },
            Some(ms) => match rx.recv_timeout(Duration::from_millis(ms)) {
                Ok(n) => n,
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    let ready = state.check(unsafe { GetLogicalDrives() }, volume::probe);
                    if ready != 0 {
                        let present = unsafe { GetLogicalDrives() };
                        let confirmed = ready & present;
                        if confirmed != 0 && USB.load(Relaxed) {
                            forward(app, confirmed);
                        }
                    }
                    delay = state.delay_ms();
                    continue;
                }
            },
        };
        match n {
            Notice::Reset => {
                let mask = unsafe { GetLogicalDrives() };
                if mask != 0 {
                    state = arrivals::State::baseline(mask);
                }
                delay = None;
            }
            Notice::Change(add, remove) => {
                state.change(add, remove);
                delay = Some(350);
            }
        }
    }
}

fn run(shortcuts: bool, locations: bool, qa: bool, also_folders: bool) -> bool {
    let disabled = std::env::var_os("APPDATA")
        .is_some_and(|p| Path::new(&p).join(r"ExplorerNative\pause-usb").is_file());
    if !shortcuts && !qa && disabled {
        return true;
    }
    USB.store(!disabled && !qa, Relaxed);
    let Some(app) = std::env::current_exe()
        .ok()
        .map(|p| p.with_file_name("Explorer Native.exe"))
    else {
        return false;
    };
    if !app.is_file() {
        return false;
    }
    if qa && !app.with_file_name("location-test").is_dir() {
        return false;
    }
    let id = if qa {
        "ExplorerNative.VolumeEvents.Lab"
    } else {
        CLASS
    };
    let class = wide(id);
    let lock = wide(&format!("Local\\{id}"));
    unsafe {
        let mutex = CreateMutexW(null(), 0, lock.as_ptr());
        if mutex.is_null() {
            return false;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            return true;
        }
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
        let start = GetLogicalDrives();
        if start == 0 {
            return false;
        }
        let h = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(handle),
            hInstance: h,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return false;
        }
        // An invisible top-level window receives volume broadcasts. A
        // message-only window does not. No tray icon or polling service.
        let win = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            h,
            null(),
        );
        if win.is_null() {
            return false;
        }
        let (tx, rx) = mpsc::channel();
        TX.set(Some(tx));
        // Keep shortcut launches independent of slow USB bridges. A drive-only
        // run never installs a shortcut. Windows owns it again when we exit.
        let mut mode = shortcut::Mode::Off;
        if shortcuts {
            let target = app.clone();
            let (send, take) = mpsc::sync_channel::<()>(8);
            if std::thread::Builder::new()
                .name("This PC".into())
                .stack_size(256 * 1024)
                .spawn(move || {
                    while take.recv().is_ok() {
                        launch_pc(&target);
                    }
                })
                .is_ok()
            {
                OPEN.set(Some(send));
                mode = shortcut::Mode::start(win);
            }
        }
        MODE.set(mode.status());
        let _watch = if locations {
            locations::Watch::start(&app, qa, also_folders)
        } else {
            None
        };
        if std::thread::Builder::new()
            .name("Volume arrival".into())
            .stack_size(256 * 1024)
            .spawn(move || worker(rx, arrivals::State::baseline(start), &app))
            .is_err()
        {
            return false;
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        drop(mode);
        OPEN.set(None);
        TX.set(None);
        CloseHandle(mutex);
    }
    true
}
fn main() -> ExitCode {
    let ok = match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|a| a.to_str())
    {
        None => run(false, false, false, false),
        Some("--shortcuts") => run(true, false, false, false),
        Some("--integrate") => run(true, true, false, false),
        Some("--test-locations") => run(false, true, true, false),
        Some("--integrate-folders") => run(true, true, false, true),
        Some("--test-folders") => run(false, true, true, true),
        Some("--inspect-ordinary") => std::process::exit(folders::inspect()),
        Some("--check-folders") => unsafe {
            let w = FindWindowW(wide(CLASS).as_ptr(), null());
            let mut active = 0;
            !w.is_null()
                && SendMessageTimeoutW(
                    w,
                    locations::FOLDER_STATUS,
                    0,
                    0,
                    SMTO_ABORTIFHUNG,
                    500,
                    &mut active,
                ) != 0
                && active == 1
        },
        Some("--check-locations") => unsafe {
            let w = FindWindowW(wide(CLASS).as_ptr(), null());
            let mut active = 0;
            !w.is_null()
                && SendMessageTimeoutW(
                    w,
                    locations::STATUS,
                    0,
                    0,
                    SMTO_ABORTIFHUNG,
                    500,
                    &mut active,
                ) != 0
                && active == 1
        },
        Some("--check-shortcut") => unsafe {
            let w = FindWindowW(wide(CLASS).as_ptr(), null());
            let mut mode = 0;
            !w.is_null()
                && SendMessageTimeoutW(w, STATUS, 0, 0, SMTO_ABORTIFHUNG, 500, &mut mode) != 0
                && matches!(mode, 1 | 2)
        },
        Some("--status") => unsafe { !FindWindowW(wide(CLASS).as_ptr(), null()).is_null() },
        _ => false,
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broadcasts_are_filtered() {
        let mut v = DEV_BROADCAST_VOLUME {
            dbcv_size: std::mem::size_of::<DEV_BROADCAST_VOLUME>() as u32,
            dbcv_devicetype: DBT_DEVTYP_VOLUME,
            dbcv_unitmask: 0xA0,
            ..Default::default()
        };
        let parse =
            |v: &DEV_BROADCAST_VOLUME, code| unsafe { notice(code, (v as *const _) as isize) };
        assert_eq!(parse(&v, DBT_DEVICEARRIVAL), Some(Notice::Change(0xA0, 0)));
        assert_eq!(
            parse(&v, DBT_DEVICEREMOVECOMPLETE),
            Some(Notice::Change(0, 0xA0))
        );
        assert_eq!(parse(&v, DBT_DEVICEQUERYREMOVE), None);
        v.dbcv_flags = DBTF_NET;
        assert_eq!(parse(&v, DBT_DEVICEARRIVAL), None);
        v.dbcv_flags = 0;
        v.dbcv_size = 16;
        assert_eq!(parse(&v, DBT_DEVICEARRIVAL), None);
    }
    #[test]
    fn hidden_window_copies_an_arrival_and_removal_to_the_worker() {
        let class = wide(&format!("NativeQA.{}", std::process::id()));
        unsafe {
            let inst = GetModuleHandleW(null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(handle),
                hInstance: inst,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            assert_ne!(RegisterClassW(&wc), 0);
            let w = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                inst,
                null(),
            );
            assert!(!w.is_null());
            let (tx, rx) = mpsc::channel();
            TX.set(Some(tx));
            let v = DEV_BROADCAST_VOLUME {
                dbcv_size: 20,
                dbcv_devicetype: DBT_DEVTYP_VOLUME,
                dbcv_unitmask: 32,
                ..Default::default()
            };
            for tag in [DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE] {
                SendMessageW(w, WM_DEVICECHANGE, tag as usize, (&v as *const _) as isize);
            }
            assert_eq!(rx.try_recv(), Ok(Notice::Change(32, 0)));
            assert_eq!(rx.try_recv(), Ok(Notice::Change(0, 32)));
            TX.set(None);
            DestroyWindow(w);
            UnregisterClassW(class.as_ptr(), inst);
        }
    }
}
