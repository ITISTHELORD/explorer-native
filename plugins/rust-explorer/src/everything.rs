// IPC v2 client adapted from Everything Native 0.5.1. Use only on a worker.
use std::{
    cell::RefCell,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{
        DataExchange::COPYDATASTRUCT,
        LibraryLoader::GetModuleHandleW,
    },
    UI::WindowsAndMessaging::*,
};
pub type Res<T> = Result<T, String>;
pub fn utf(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn find(name: &str) -> Option<(HWND, u32)> {
    unsafe {
        let mut class = "EVERYTHING_TASKBAR_NOTIFICATION".to_owned();
        if !name.is_empty() {
            class.push_str(&format!("_({name})"))
        }
        let h = FindWindowW(utf(&class).as_ptr(), std::ptr::null());
        if h.is_null() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        Some((h, pid))
    }
}
pub fn loaded(hwnd: HWND) -> bool {
    unsafe {
        let mut status = 0;
        SendMessageTimeoutW(hwnd, WM_USER, 401, 0, SMTO_ABORTIFHUNG, 350, &mut status) != 0
            && status == 1
    }
}
thread_local! {static REPLY:RefCell<(usize,Option<Vec<u8>>)>=const{RefCell::new((100,None))};}
thread_local! { static EXPECTED:std::cell::Cell<usize>=const{std::cell::Cell::new(0)}; }
unsafe extern "system" fn receive(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
    if msg == WM_COPYDATA && l != 0 && EXPECTED.with(|v| v.get() == w) {
        let data = &*(l as *const COPYDATASTRUCT);
        if (20..=10_000_000).contains(&data.cbData) && !data.lpData.is_null() {
            return REPLY.with(|r| {
                let mut r = r.borrow_mut();
                if data.dwData == r.0 {
                    r.1 = Some(
                        std::slice::from_raw_parts(data.lpData.cast(), data.cbData as usize)
                            .to_vec(),
                    );
                    1
                } else {
                    0
                }
            });
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, w, l)
    }
}
pub struct Client(HWND);
impl Drop for Client {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
#[derive(Clone, Debug)]
pub struct Hit {
    pub path: String,
    pub folder: bool,
    pub size: i64,
    pub modified: u64,
}
#[derive(Debug)]
pub struct Results {
    pub total: u32,
    pub rows: Vec<Hit>,
    pub ms: f64,
}
fn number(b: &[u8], o: usize) -> Res<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or("Truncated reply")?
            .try_into()
            .unwrap(),
    ))
}
fn wide_number(b: &[u8], o: usize) -> Res<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or("Missing metadata")?
            .try_into()
            .unwrap(),
    ))
}
fn decode(b: &[u8], offset: u32, cap: u32) -> Res<Results> {
    if b.len() < 20 {
        return Err("Truncated reply".into());
    }
    let total = number(b, 0)?;
    let count = number(b, 4)?;
    let fields = number(b, 12)?;
    if count > cap
        || total < count
        || count > 128
        || (count > 0 && (number(b, 8)? != offset || fields & 4 == 0 || fields & !84 != 0))
    {
        return Err("Unexpected Everything result format.".into());
    }
    let mut rows = Vec::new();
    for i in 0..count as usize {
        let folder = number(b, 20 + 8 * i)? & 1 != 0;
        let start = number(b, 24 + 8 * i)? as usize;
        let len = number(b, start)? as usize;
        if len > 32768 {
            return Err("Invalid filename length.".into());
        }
        let end = start + 4 + len * 2;
        let text = b.get(start + 4..end).ok_or("Missing path")?;
        let path = String::from_utf16_lossy(
            &text
                .chunks_exact(2)
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect::<Vec<_>>(),
        );
        let mut pos = end + 2;
        let size = if fields & 16 != 0 {
            pos += 8;
            wide_number(b, pos - 8)? as i64
        } else {
            -1
        };
        let modified = if fields & 64 != 0 {
            wide_number(b, pos)?
        } else {
            0
        };
        rows.push(Hit {
            path,
            folder,
            size,
            modified,
        });
    }
    Ok(Results {
        total,
        rows,
        ms: 0.,
    })
}
impl Client {
    pub fn new() -> Res<Self> {
        unsafe {
            let class = utf("ExplorerNative.Response.01");
            let h = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(receive),
                hInstance: h,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            RegisterClassW(&wc);
            let win = CreateWindowExW(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                h,
                std::ptr::null(),
            );
            if win.is_null() {
                Err("Cannot open the local search connection.".into())
            } else {
                Ok(Self(win))
            }
        }
    }
    pub fn search(
        &self,
        h: HWND,
        query: &str,
        offset: u32,
        cap: u32,
        sort: u32,
        metadata: bool,
    ) -> Res<Results> {
        {
            let t = Instant::now();
            let b = self.request(h, query, offset, cap, sort, if metadata { 84 } else { 4 })?;
            let mut result = decode(&b, offset, cap)?;
            result.ms = t.elapsed().as_secs_f64() * 1000.;
            Ok(result)
        }
    }
    pub fn request(
        &self,
        h: HWND,
        query: &str,
        offset: u32,
        cap: u32,
        sort: u32,
        fields: u32,
    ) -> Res<Vec<u8>> {
        unsafe {
            EXPECTED.with(|v| v.set(h as usize));
            if query.len() > 8192 || cap > 256 {
                return Err("Search is too long.".into());
            }
            let token = REPLY.with(|r| {
                let mut r = r.borrow_mut();
                r.0 += 1;
                r.1 = None;
                r.0
            });
            let mut buf = Vec::new();
            for n in [
                self.0 as usize as u32,
                token as u32,
                0,
                offset,
                cap,
                fields,
                sort,
            ] {
                buf.extend(n.to_le_bytes())
            }
            for c in utf(query) {
                buf.extend(c.to_le_bytes())
            }
            let data = COPYDATASTRUCT {
                dwData: 18,
                cbData: buf.len() as u32,
                lpData: buf.as_mut_ptr().cast(),
            };
            let mut out = 0;
            let t = Instant::now();
            if SendMessageTimeoutW(
                h,
                WM_COPYDATA,
                self.0 as usize,
                &data as *const _ as isize,
                SMTO_ABORTIFHUNG,
                700,
                &mut out,
            ) == 0
            {
                return Err("Everything is busy. Try Refresh once indexing finishes.".into());
            }
            loop {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
                if let Some(b) = REPLY.with(|r| r.borrow_mut().1.take()) {
                    return Ok(b);
                }
                if t.elapsed() > Duration::from_millis(1200) {
                    return Err("No answer from the index. Try a narrower search.".into());
                }
                MsgWaitForMultipleObjectsEx(
                    0,
                    std::ptr::null(),
                    60,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                );
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_truncated_input() {
        for n in 0..20 {
            assert!(decode(&vec![0; n], 0, 50).is_err());
        }
    }
    #[test]
    fn malicious_offsets() {
        let mut b = vec![0; 30];
        b[0] = 1;
        b[4] = 1;
        b[12] = 4;
        b[24] = 250;
        assert!(decode(&b, 0, 50).is_err())
    }
    #[test]
    fn unicode_path() {
        let mut b: Vec<_> = [1u32, 1, 0, 4, 1, 0, 28, 2]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        b.extend(utf("茶é").into_iter().flat_map(u16::to_le_bytes));
        assert_eq!(decode(&b, 0, 10).unwrap().rows[0].path, "茶é")
    }
}
