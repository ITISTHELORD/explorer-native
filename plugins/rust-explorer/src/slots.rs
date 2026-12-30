//! Bounded per-list thumbnail slots. System icon placeholders are separate and never replaced.
use super::*;
use std::collections::VecDeque;
use std::sync::Once;
thread_local! {
    static WINDOW: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    static RECENT: RefCell<[VecDeque<(usize, i32)>;2]> = RefCell::new(Default::default());
}
pub fn set_window(h: HWND) { WINDOW.set(h as isize); }
pub fn ensure_workers() {
    static START: Once = Once::new();
    let hwnd = WINDOW.get();
    if hwnd != 0 { START.call_once(|| sh::start_thumbs(hwnd)); }
}
pub fn clear() { RECENT.with_borrow_mut(|l| for slots in l { slots.clear(); }); }
fn capacity(w: usize, h: usize, visible: usize) -> usize {
    (4*1024*1024/(4*w.max(1)*h.max(1))).clamp(8,512).max(visible.saturating_add(12))
}
fn victim(slots: &VecDeque<(usize,i32)>, first: usize, last: usize) -> Option<usize> {
    slots.iter().position(|&(r,_)| r < first || r > last)
}
pub unsafe fn insert(list: isize, bmp: isize, row: usize, grouped: bool) -> i32 {
    let (a,b) = thumbq::THUMBS.view();
    let w = thumb() as usize;
    let h = w + if grouped { ui::sc(GROUP_HEAD_PAD) as usize } else { 0 };
    let max = capacity(w, h, b.saturating_sub(a)+1);
    RECENT.with_borrow_mut(|cache| {
        let q = &mut cache[grouped as usize];
        if q.len() >= max && let Some(n) = victim(q,a,b) {
            let (old,slot) = q[n];
            if unsafe { ImageList_Replace(list as _,slot,bmp as _,ptr::null_mut()) } == 0 { return -1; }
            ST.with_borrow_mut(|st| {
                if let Some(r) = st.rows.get_mut(old).filter(|r| r.thumb == slot) {
                    r.thumb = -2;
                } else {
                    for r in st.rows.iter_mut().chain(st.hidden.iter_mut().flatten()) {
                        if r.thumb == slot { r.thumb = -2; }
                    }
                }
            });
            q.remove(n);
            q.push_back((row,slot));
            return slot;
        }
        let slot = unsafe { ImageList_Add(list as _,bmp as _,ptr::null_mut()) };
        if slot >= 0 { q.push_back((row,slot)); }
        slot
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn protects_viewport() {
        let rows = VecDeque::from([(4,8),(5,9),(3,10),(9,11)]);
        assert_eq!(victim(&rows,4,8),Some(2));
        assert_eq!(victim(&rows,3,9),None);
    }
    #[test] fn keeps_room_for_visible_and_prefetch() {
        assert_eq!(capacity(128,128,12),64);
        assert!(capacity(256,256,55)>=67);
        assert!(capacity(256,280,2)<capacity(256,256,2));
    }
}
