//! Window chrome and card painting.
//!
//! Single Responsibility: applying the OS window frame (dark title bar,
//! rounded corners, control themes) and painting card backgrounds. Palette
//! and font decisions live in sibling modules.

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, RECT},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute},
            Gdi::*,
        },
        UI::{Controls::SetWindowTheme, WindowsAndMessaging::GetDlgItem},
    },
    core::{PCWSTR, w},
};

use super::{
    brushes::clear_brush_cache,
    detection::{refresh_theme, theme_is_dark},
};
use crate::ui::layout::{Kind, SPECS, sc};

/// Logical (96-DPI) rect to device pixels.
pub(crate) fn scaled_rect((x, y, w, h): (i32, i32, i32, i32)) -> RECT {
    RECT {
        left: sc(x),
        top: sc(y),
        right: sc(x + w),
        bottom: sc(y + h),
    }
}

pub(crate) unsafe fn draw_rounded_card(
    hdc: HDC,
    rect: &RECT,
    bg: COLORREF,
    border: COLORREF,
    radius: i32,
) {
    unsafe {
        let brush = CreateSolidBrush(bg);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, pen.into());

        let _ = RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );

        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush.into());
        let _ = DeleteObject(pen.into());
    }
}

/// Apply the Windows 11 dark title bar and rounded corners to a new window.
pub(crate) unsafe fn apply_window_chrome(hwnd: HWND) {
    unsafe {
        // The theme may have changed: drop cached brushes with it.
        clear_brush_cache();
        refresh_theme();
        let is_dark = theme_is_dark();
        let dark_attr: i32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_attr as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        // Windows 11 Rounded Window Corners: DWMWA_WINDOW_CORNER_PREFERENCE (33) = ROUND (2)
        let corner: i32 = 2;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33),
            &corner as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Re-skin native child controls for the current theme. Owner-drawn and
/// static controls follow `ThemeColors` on their own; edits and combos need
/// the system dark-mode class to darken their frames and drop-downs.
pub(crate) unsafe fn apply_control_themes(hwnd: HWND) {
    unsafe {
        let dark = theme_is_dark();
        for spec in SPECS {
            if !matches!(spec.kind, Kind::Edit | Kind::NumberEdit | Kind::Combo) {
                continue;
            }
            if let Ok(h) = GetDlgItem(Some(hwnd), spec.id) {
                let _ = if dark {
                    SetWindowTheme(h, w!("DarkMode_CFD"), PCWSTR::null())
                } else {
                    SetWindowTheme(h, PCWSTR::null(), PCWSTR::null())
                };
            }
        }
    }
}
