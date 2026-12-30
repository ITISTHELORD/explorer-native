//! Event-driven arrival state. Never enumerate a drive's files to decide
//! whether to open it. No timer or drive access is needed between events.
pub const ALL: u32 = (1 << 26) - 1;
const ATTEMPTS: u8 = 11;

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
pub enum Probe {
    External,
    Ignore,
    #[default]
    Later,
}

pub struct State {
    // Mounted at startup, already delivered, or classified as ineligible.
    settled: u32,
    pending: u32,
    removed: u32,
    deferred: u32,
    tries: [u8; 26],
    settle: u8,
}

impl State {
    pub fn baseline(initial: u32) -> Self {
        Self { settled: initial & ALL, pending: 0, removed: 0, deferred: 0, tries: [0; 26], settle: 0 }
    }

    pub fn change(&mut self, arrived: u32, gone: u32) {
        // A device-tree notification can precede a usable drive letter. Allow
        // two short follow-up checks even if the first scan finds nothing.
        self.settle = 3;
        self.removed |= gone & ALL;
        self.deferred &= !(arrived|gone);
        self.settled &= !gone;
        self.pending &= !gone;
        self.removed &= !arrived;
        self.pending |= arrived & ALL & !self.settled;
        for (i, tries) in self.tries.iter_mut().enumerate() {
            if gone & (1 << i) != 0 { *tries = 0; }
        }
    }

    pub fn check(&mut self, present: u32, mut probe: impl FnMut(u8) -> Probe) -> u32 {
        self.settle = self.settle.saturating_sub(1);
        // GetLogicalDrives returns zero on error. Never turn a failed
        // snapshot into a fresh arrival for every mounted volume.
        if present != 0 {
            self.settled &= present;
            self.removed &= present;
            self.deferred &= present;
            self.pending |= present & ALL & !self.settled & !self.removed & !self.deferred;
        }
        let mut ready = 0;
        for i in 0..26 {
            let bit = 1 << i;
            if self.pending & bit == 0 { continue; }
            let status = if present & bit != 0 { probe(i as u8) } else { Probe::Later };
            self.tries[i] += 1;
            if status == Probe::Later && self.tries[i] < ATTEMPTS { continue; }
            self.pending &= !bit;
            self.tries[i] = 0;
            if status != Probe::Later { self.settled |= bit; } else { self.deferred |= bit; }
            if status == Probe::External { ready |= bit; }
        }
        ready
    }

    pub fn delay_ms(&self) -> Option<u64> {
        if self.settle != 0 { return Some(430); }
        if self.pending == 0 { return None; }
        let tries = self.tries.iter().copied().max().unwrap_or(0);
        Some(if tries < 5 { 750 } else { 1_800 })
    }
}

pub fn root(index: u8) -> String {
    debug_assert!(index < 26);
    format!("{}:\\", (b'A' + index) as char)
}

#[cfg(test)]
mod tests {
    use super::*;
    const C: u32 = 4;
    const USB: u32 = 1 << 5;
    const SSD: u32 = 1 << 25;

    #[test]
    fn sign_in_and_resume_never_open_existing_letters() {
        for baseline in [C, C | USB | SSD, ALL] {
            let mut s = State::baseline(baseline);
            assert_eq!(s.delay_ms(), None);
            s.change(baseline, 0);
            for _ in 0..5 {assert_eq!(s.check(baseline, |_| panic!("old disk")),0);}
            assert_eq!(s.delay_ms(), None);
        }
    }

    #[test]
    fn coalesced_and_duplicate_notices_open_each_once() {
        let mut s = State::baseline(C);
        s.change(USB | SSD,0);
        assert_eq!(s.check(C | USB | SSD, |_| Probe::External), USB|SSD);
        for _ in 0..20 {
            s.change(USB,0);
            assert_eq!(s.check(C | USB | SSD, |_| panic!("duplicate")),0);
        }
        assert_eq!((root(0),root(25)),("A:\\".into(),"Z:\\".into()));
    }

    #[test]
    fn removal_cancels_retry_and_reuse_of_the_same_slot_works() {
        let mut s = State::baseline(C);
        s.change(USB,0);
        assert_eq!(s.check(C | USB, |_| Probe::Later),0);
        s.change(0,USB);
        assert_eq!(s.check(C | USB, |_| panic!("removal still settling")),0);
        assert_eq!(s.check(C, |_| panic!()),0);
        s.change(USB,0);
        assert_eq!(s.check(C | USB, |_| Probe::External),USB);
        s.change(0,USB);
        s.change(USB,0);
        assert_eq!(s.check(C | USB, |_| Probe::External),USB);
    }

    #[test]
    fn delayed_mount_and_tree_only_notices() {
        let mut s = State::baseline(C);
        s.change(0,0);
        assert_eq!(s.check(C, |_| panic!()),0);
        assert!(s.delay_ms().is_some());
        assert_eq!(s.check(C | SSD, |_| Probe::Later),0);
        assert_eq!(s.check(C | SSD, |_| Probe::External),SSD);
        assert_eq!(s.delay_ms(),None);
    }

    #[test]
    fn unreadable_drives_back_off_and_stop() {
        let mut s = State::baseline(C | USB);
        s.change(SSD,0);
        assert_eq!(s.check(0, |_| panic!()),0);
        for _ in 0..ATTEMPTS { assert_eq!(s.check(C | USB | SSD, |i| {assert_eq!(i,25); Probe::Later}),0); }
        assert_eq!(s.delay_ms(),None);
        s.change(0,0);
        for _ in 0..4 {assert_eq!(s.check(C | USB | SSD, |_| panic!("expired")),0);}
        s.change(SSD,0);
        assert_eq!(s.check(C | USB | SSD, |_| Probe::External),SSD);
    }

    #[test]
    fn filters_ineligible_and_out_of_range_letters(){
        let mut s=State::baseline(C);
        s.change(USB|SSD|1<<30,0);
        assert_eq!(s.check(C|USB|SSD,|i| if i==5 {Probe::Ignore}else{Probe::External}),SSD);
        assert_eq!(s.check(C|USB|SSD,|_|panic!()),0);
    }
}
