//! This process only handles one shortcut. The fallback runs on the message
//! pump and only posts a constant command. No text conversion, logging or IPC
//! of keyboard input. Other shortcuts, including modified Win+E, pass through.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const KEY_ID:i32=0x451;
pub const OPEN:u32=WM_APP+46;
thread_local!{
    static WINDOW:Cell<HWND>=const{Cell::new(null_mut())};
    static HELD:Cell<bool>=const{Cell::new(false)};
}
fn matches_key(win:bool,control:bool,shift:bool,alt:bool)->bool{
    win && !(control||shift||alt)
}
fn down(v:u16)->bool{unsafe{GetAsyncKeyState(v as i32)<0}}
unsafe extern "system" fn shortcut(code:i32,wp:WPARAM,lp:LPARAM)->LRESULT{
    unsafe {
        if code==0 && lp!=0 {
            let key=&*(lp as *const KBDLLHOOKSTRUCT);
            if key.vkCode==u32::from(VK_E) && key.flags&LLKHF_INJECTED==0 {
                match wp as u32{
                    WM_KEYUP|WM_SYSKEYUP=>if HELD.replace(false){return 1},
                    WM_KEYDOWN|WM_SYSKEYDOWN=>{
                        if HELD.get(){return 1;}
                        if matches_key(down(VK_LWIN)||down(VK_RWIN),down(VK_CONTROL),down(VK_SHIFT),down(VK_MENU))
                            && !WINDOW.get().is_null() && PostMessageW(WINDOW.get(),OPEN,0,0)!=0 {
                            HELD.set(true);
                            return 1;
                        }
                    }
                    _=>{}
                }
            }
        }
        CallNextHookEx(null_mut(),code,wp,lp)
    }
}
pub enum Mode{Registered(HWND),Filter(HHOOK),Off}
impl Mode{
    pub fn start(win:HWND)->Self{
        unsafe{
            if RegisterHotKey(win,KEY_ID,MOD_WIN|MOD_NOREPEAT,VK_E.into())!=0{return Self::Registered(win);}
            WINDOW.set(win);
            let hook=SetWindowsHookExW(WH_KEYBOARD_LL,Some(shortcut),GetModuleHandleW(null()),0);
            if hook.is_null(){WINDOW.set(null_mut());Self::Off}else{Self::Filter(hook)}
        }
    }
    pub fn status(&self)->isize{
        match self {Self::Registered(_)=>1,Self::Filter(_)=>2,Self::Off=>0}
    }
}
impl Drop for Mode{
    fn drop(&mut self){
        unsafe{
            match self{
                Self::Registered(win)=>{UnregisterHotKey(*win,KEY_ID);}
                Self::Filter(hook)=>{UnhookWindowsHookEx(*hook);WINDOW.set(null_mut());HELD.set(false);}
                Self::Off=>{}
            }
        }
    }
}
#[cfg(test)]
mod tests{
    #[test]fn only_unmodified_win_e(){
        for n in 0..16{
            assert_eq!(super::matches_key(n&1!=0,n&2!=0,n&4!=0,n&8!=0),n==1);
        }
    }
}
