//! Hotkey field key capture (Win32 subclassing).
//!
//! Single Responsibility: record a key combination as it is pressed in the
//! two hotkey edit fields. Pure decision logic lives in [`super::parse`].

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Controls::EM_SETSEL,
            Input::KeyboardAndMouse::{
                GetKeyState, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, VK_CONTROL, VK_LWIN,
                VK_MENU, VK_RWIN, VK_SHIFT,
            },
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{
                DLGC_WANTALLKEYS, GetDlgItem, GetWindowTextLengthW, MSG, SendMessageW,
                SetWindowTextW, WM_CHAR, WM_GETDLGCODE, WM_KEYDOWN, WM_KEYUP, WM_SYSCHAR,
                WM_SYSKEYDOWN, WM_SYSKEYUP,
            },
        },
    },
    core::PCWSTR,
};

use super::parse::{Capture, capture};
use crate::ui::ids::{ID_EDIT_HOTKEY_CLEAN, ID_EDIT_HOTKEY_TOGGLE};

/// Modifiers held right now, as `MOD_*` bits.
fn held_modifiers() -> u32 {
    let down = |vk: u16| unsafe { GetKeyState(i32::from(vk)) } < 0;
    let mut mods = 0;
    if down(VK_CONTROL.0) {
        mods |= MOD_CONTROL.0;
    }
    if down(VK_MENU.0) {
        mods |= MOD_ALT.0;
    }
    if down(VK_SHIFT.0) {
        mods |= MOD_SHIFT.0;
    }
    if down(VK_LWIN.0) || down(VK_RWIN.0) {
        mods |= MOD_WIN.0;
    }
    mods
}

const CAPTURE_SUBCLASS_ID: usize = 0x4B43_484B; // "KCHK"

/// Make both hotkey fields record key combinations (window creation).
pub(crate) unsafe fn install_capture(parent: HWND) {
    unsafe {
        for id in [ID_EDIT_HOTKEY_TOGGLE, ID_EDIT_HOTKEY_CLEAN] {
            if let Ok(edit) = GetDlgItem(Some(parent), id) {
                let _ = SetWindowSubclass(edit, Some(capture_proc), CAPTURE_SUBCLASS_ID, 0);
            }
        }
    }
}

unsafe extern "system" fn capture_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        match msg {
            // Ask the dialog loop for every key except the ones that are
            // not ours, so Tab still moves on and Enter still saves.
            WM_GETDLGCODE => {
                let default = DefSubclassProc(hwnd, msg, wparam, lparam);
                let key = (lparam.0 as *const MSG).as_ref().filter(|m| {
                    matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_SYSCHAR)
                });
                match key {
                    Some(m)
                        if matches!(m.message, WM_KEYDOWN | WM_SYSKEYDOWN)
                            && capture(held_modifiers(), m.wParam.0 as u8) == Capture::Pass =>
                    {
                        default
                    }
                    Some(_) => LRESULT(default.0 | DLGC_WANTALLKEYS as isize),
                    None => default,
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => match capture(held_modifiers(), wparam.0 as u8) {
                Capture::Pass => DefSubclassProc(hwnd, msg, wparam, lparam),
                Capture::Clear => {
                    write_field(hwnd, "");
                    LRESULT(0)
                }
                Capture::Set(text) => {
                    write_field(hwnd, &text);
                    LRESULT(0)
                }
                Capture::Ignore => LRESULT(0),
            },
            // No typed characters, beeps, or Alt opening the menu bar.
            WM_CHAR | WM_SYSCHAR | WM_KEYUP | WM_SYSKEYUP => {
                if capture(held_modifiers(), wparam.0 as u8) == Capture::Pass
                    && matches!(msg, WM_KEYUP | WM_SYSKEYUP)
                {
                    DefSubclassProc(hwnd, msg, wparam, lparam)
                } else {
                    LRESULT(0)
                }
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}

/// Replace the field text (its `EN_CHANGE` marks the form unsaved) and put
/// the caret at the end.
unsafe fn write_field(edit: HWND, text: &str) {
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = SetWindowTextW(edit, PCWSTR(wide.as_ptr()));
        let len = GetWindowTextLengthW(edit) as usize;
        SendMessageW(
            edit,
            EM_SETSEL,
            Some(WPARAM(len)),
            Some(LPARAM(len as isize)),
        );
    }
}
