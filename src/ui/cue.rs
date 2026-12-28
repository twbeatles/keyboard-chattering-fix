//! Placeholder text of the edit boxes in the dark theme.
//!
//! The dark edit theme draws `EM_SETCUEBANNER` text at about 1.7:1 contrast,
//! which nobody can read. The cue stays set on the control; in the dark
//! theme it is drawn again here in the app's own secondary text color.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::*,
        UI::{
            Controls::{EM_GETCUEBANNER, EM_GETRECT, EM_SETCUEBANNER},
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::*,
        },
    },
    core::PCWSTR,
};

use super::{
    layout::{Kind, SPECS},
    paint::{ThemeColors, cached_brush, theme_is_dark},
    text::to_wide,
};

const SUBCLASS_ID: usize = 0x4B43_4355; // "KCCU"

pub(crate) unsafe fn install(parent: HWND) {
    unsafe {
        for spec in SPECS.iter().filter(|s| s.kind == Kind::Edit) {
            if let Ok(edit) = GetDlgItem(Some(parent), spec.id) {
                let _ = SetWindowSubclass(edit, Some(cue_proc), SUBCLASS_ID, 0);
            }
        }
    }
}

/// Set the placeholder; it stays visible while the empty box has focus, so
/// an example can be read while typing starts.
pub(crate) unsafe fn set(parent: HWND, id: i32, cue: &str) {
    unsafe {
        if let Ok(h) = GetDlgItem(Some(parent), id) {
            let v = to_wide(cue);
            SendMessageW(
                h,
                EM_SETCUEBANNER,
                Some(WPARAM(1)),
                Some(LPARAM(v.as_ptr() as isize)),
            );
        }
    }
}

unsafe extern "system" fn cue_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        let result = DefSubclassProc(hwnd, msg, wparam, lparam);
        if !theme_is_dark() {
            return result;
        }
        match msg {
            WM_PAINT => draw(hwnd),
            // Messages after which the edit may have drawn its own cue
            // without a WM_PAINT.
            WM_SETFOCUS | WM_KILLFOCUS | WM_SETTEXT | WM_CHAR | WM_KEYDOWN | WM_CUT | WM_CLEAR
            | WM_UNDO
                if GetWindowTextLengthW(hwnd) == 0 =>
            {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            _ => {}
        }
        result
    }
}

unsafe fn draw(hwnd: HWND) {
    unsafe {
        if GetWindowTextLengthW(hwnd) != 0 {
            return;
        }
        let mut cue = [0u16; 128];
        SendMessageW(
            hwnd,
            EM_GETCUEBANNER,
            Some(WPARAM(cue.as_mut_ptr() as usize)),
            Some(LPARAM(cue.len() as isize)),
        );
        let len = PCWSTR(cue.as_ptr()).len().min(cue.len());
        if len == 0 {
            return;
        }
        let mut rc = RECT::default();
        SendMessageW(
            hwnd,
            EM_GETRECT,
            None,
            Some(LPARAM(&mut rc as *mut _ as isize)),
        );
        let c = ThemeColors::new(true);
        let _ = HideCaret(Some(hwnd));
        let hdc = GetDC(Some(hwnd));
        let font = SendMessageW(hwnd, WM_GETFONT, None, None);
        let old_font = SelectObject(hdc, HFONT(font.0 as *mut _).into());
        let _ = FillRect(hdc, &rc, cached_brush(c.edit_bg));
        let _ = SetTextColor(hdc, c.text_secondary);
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = DrawTextW(
            hdc,
            &mut cue[..len],
            &mut rc,
            DT_LEFT | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(hdc, old_font);
        ReleaseDC(Some(hwnd), hdc);
        let _ = ShowCaret(Some(hwnd));
    }
}
