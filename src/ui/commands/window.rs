//! Window visibility commands (show / hide to tray).
//!
//! Single Responsibility: showing the main window and hiding it to the
//! tray. No protection, pause, or settings logic here.

use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        IsIconic, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
    },
};

use crate::ui::tray;

/// Bring the window back from the tray (or from minimized).
pub(crate) unsafe fn show_window(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

pub(crate) unsafe fn hide_to_tray(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        tray::notify_hidden_once(hwnd);
    }
}
