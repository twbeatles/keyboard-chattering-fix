//! Button subclassing for hover tracking and custom painting.
//!
//! Single Responsibility: attaching the subclass proc to every button and
//! routing paint-related messages to [`super::draw`]. Toggle state lives
//! in [`super::state`].

use std::sync::atomic::Ordering;

use windows::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    Graphics::Gdi::{BeginPaint, EndPaint, HDC, InvalidateRect, PAINTSTRUCT},
    UI::{
        Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

use super::{draw::draw_checkable, state::HOT};
use crate::ui::layout::{Kind, SPECS, spec};

const BUTTON_SUBCLASS_ID: usize = 0x4B43_4856; // "KCHV"

/// Subclass every button: follow the mouse so it can react before the
/// click, and paint the toggles and tabs.
pub(crate) unsafe fn install_buttons(parent: HWND) {
    unsafe {
        for spec in SPECS.iter().filter(|s| s.kind.is_button()) {
            if let Ok(h) = GetDlgItem(Some(parent), spec.id) {
                let _ = SetWindowSubclass(h, Some(button_proc), BUTTON_SUBCLASS_ID, 0);
            }
        }
    }
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        let me = hwnd.0 as isize;
        match msg {
            WM_MOUSEMOVE if HOT.swap(me, Ordering::Relaxed) != me => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut track);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            // `WM_MOUSELEAVE`, or hidden under the pointer by a page switch.
            0x02A3 | WM_SHOWWINDOW
                if HOT
                    .compare_exchange(me, 0, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok() =>
            {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            _ => {}
        }
        // The stock painting is bypassed, not adjusted: it cross-fades from
        // the previous look, which left two tabs looking selected.
        let ours = spec(GetWindowLongW(hwnd, GWL_ID))
            .filter(|s| s.kind.is_toggle() || s.kind == Kind::Tab);
        if let Some(spec) = ours {
            match msg {
                WM_ERASEBKGND => return LRESULT(1),
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    let hdc = BeginPaint(hwnd, &mut ps);
                    draw_checkable(hwnd, hdc, spec);
                    let _ = EndPaint(hwnd, &ps);
                    return LRESULT(0);
                }
                WM_PRINTCLIENT => {
                    draw_checkable(hwnd, HDC(wparam.0 as *mut _), spec);
                    return LRESULT(0);
                }
                BM_SETSTATE | BM_SETCHECK | WM_ENABLE | WM_SETFOCUS | WM_KILLFOCUS
                | WM_UPDATEUISTATE | WM_SETTEXT => {
                    let result = DefSubclassProc(hwnd, msg, wparam, lparam);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    return result;
                }
                _ => {}
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}
