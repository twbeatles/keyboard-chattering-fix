use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, RECT, WPARAM},
        Graphics::Gdi::*,
        System::SystemServices::{SS_CENTER, SS_ENDELLIPSIS, SS_LEFT, SS_NOPREFIX, SS_OWNERDRAW},
        UI::{
            Controls::{
                ICC_LISTVIEW_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx, LVS_NOSORTHEADER,
                LVS_OWNERDATA, LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL,
            },
            Input::KeyboardAndMouse::{GetFocus, SetFocus},
            WindowsAndMessaging::*,
        },
    },
    core::{PCWSTR, w},
};

use super::super::{
    controls::child,
    history,
    ids::*,
    keys_page,
    layout::{
        CLIENT_H, CLIENT_W, Kind, Page, SPECS, Spec, current_page, fit_layout_dpi, is_visible, sc,
        set_current_page, set_dpi, showing_cleaning,
    },
    paint::font_for,
    widgets,
};
use crate::config::Settings;

use super::proc::wndproc;

fn style_for(spec: &Spec) -> WINDOW_STYLE {
    let tab = WS_TABSTOP.0;
    // Arrow keys move within a group: the tabs are one, the page another.
    let group = if matches!(spec.id, ID_TAB_HOME | ID_TOGGLE_ENABLE) {
        WS_GROUP.0
    } else {
        0
    };
    let style = match spec.kind {
        k if k.is_wrapped() => SS_OWNERDRAW.0 | SS_NOPREFIX.0,
        Kind::CleanTitle | Kind::Footer => SS_CENTER.0 | SS_NOPREFIX.0,
        Kind::Subtitle => SS_LEFT.0 | SS_NOPREFIX.0,
        k if k.is_static() => SS_LEFT.0 | SS_NOPREFIX.0 | SS_ENDELLIPSIS.0,
        Kind::Edit => WS_BORDER.0 | tab | ES_AUTOHSCROLL as u32,
        Kind::NumberEdit => WS_BORDER.0 | tab | ES_NUMBER as u32 | ES_CENTER as u32,
        Kind::Combo => CBS_DROPDOWNLIST as u32 | WS_VSCROLL.0 | tab,
        Kind::List => {
            WS_BORDER.0
                | tab
                | LVS_REPORT
                | LVS_OWNERDATA
                | LVS_SINGLESEL
                | LVS_SHOWSELALWAYS
                | LVS_NOSORTHEADER
        }
        // Real check boxes and radio buttons (state for screen readers, arrow
        // keys between tabs), painted in `widgets`. The radio buttons hand
        // the tab stop to the selected one themselves.
        Kind::Toggle | Kind::ToggleLarge => BS_CHECKBOX as u32 | tab,
        Kind::Tab => BS_AUTORADIOBUTTON as u32,
        k if k.is_push() => BS_OWNERDRAW as u32 | tab,
        _ => 0,
    };
    WINDOW_STYLE(style | group)
}

unsafe fn class_for(kind: Kind) -> PCWSTR {
    match kind {
        k if k.is_static() => w!("STATIC"),
        Kind::Edit | Kind::NumberEdit => w!("EDIT"),
        Kind::Combo => w!("COMBOBOX"),
        Kind::List => w!("SysListView32"),
        _ => w!("BUTTON"),
    }
}

pub(super) unsafe fn create_controls(hwnd: HWND, hinstance: HINSTANCE) {
    unsafe {
        for spec in SPECS {
            let (x, y, w_, h) = spec.rect;
            child(
                hwnd,
                class_for(spec.kind),
                "",
                style_for(spec),
                sc(x),
                sc(y),
                sc(w_),
                sc(h),
                spec.id,
                hinstance,
                font_for(spec.kind),
            );
        }
    }
}

/// Show the controls of the current page (or the cleaning overlay).
pub(crate) unsafe fn apply_visibility(hwnd: HWND) {
    unsafe {
        let page = current_page();
        let cleaning = showing_cleaning();
        let _ = SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(0)), Some(LPARAM(0)));
        widgets::sync_tabs(hwnd);
        for spec in SPECS {
            if let Ok(h) = GetDlgItem(Some(hwnd), spec.id) {
                let show = is_visible(spec.scope, page, cleaning);
                let _ = ShowWindow(h, if show { SW_SHOWNA } else { SW_HIDE });
            }
        }
        let _ = SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(1)), Some(LPARAM(0)));
        let _ = RedrawWindow(
            Some(hwnd),
            None,
            None,
            RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN,
        );

        // Never leave keyboard focus on a control that just disappeared.
        let focus = GetFocus();
        let focus_hidden = focus.is_invalid() || !IsWindowVisible(focus).as_bool();
        if focus_hidden && IsWindowVisible(hwnd).as_bool() {
            let target = if cleaning {
                ID_BTN_CLEAN_END
            } else {
                page.tab_id()
            };
            if let Ok(h) = GetDlgItem(Some(hwnd), target) {
                let _ = SetFocus(Some(h));
            }
        }
        match page {
            Page::History => history::refresh(hwnd, true),
            Page::Keys => keys_page::refresh(hwnd, true),
            Page::Home => keys_page::refresh_home(hwnd, true),
            _ => {}
        }
    }
}

pub(crate) unsafe fn switch_page(hwnd: HWND, page: Page) {
    unsafe {
        if page == current_page() {
            return;
        }
        let from_tab =
            GetDlgItem(Some(hwnd), current_page().tab_id()).is_ok_and(|old| old == GetFocus());
        set_current_page(page);
        apply_visibility(hwnd);
        // Ctrl+Tab with the focus on a tab: the focus moves along.
        if from_tab && let Ok(tab) = GetDlgItem(Some(hwnd), page.tab_id()) {
            let _ = SetFocus(Some(tab));
        }
    }
}

unsafe fn system_dpi() -> i32 {
    unsafe {
        let screen = GetDC(None);
        let dpi = GetDeviceCaps(Some(screen), LOGPIXELSY);
        ReleaseDC(None, screen);
        if dpi > 0 { dpi } else { 96 }
    }
}

pub(crate) unsafe fn create_window(hinstance: HINSTANCE, init: &Settings) -> HWND {
    unsafe {
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        // Caption, menu bar and borders (system DPI); then shrink the layout
        // if the window would not fit the work area (no scrolling here).
        let mut frame = RECT::default();
        let _ = AdjustWindowRectEx(&mut frame, style, true, WINDOW_EX_STYLE::default());
        let mut work = RECT::default();
        let have_work = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok();
        let dpi = system_dpi();
        set_dpi(if have_work {
            fit_layout_dpi(
                dpi,
                (CLIENT_W, CLIENT_H),
                (frame.right - frame.left, frame.bottom - frame.top),
                (work.right - work.left, work.bottom - work.top),
            )
        } else {
            dpi
        });

        let class = w!("KeyboardChatteringFixMain");
        // MAKEINTRESOURCE(1): see add_tray for why the lint is suppressed here.
        #[allow(clippy::manual_dangling_ptr)]
        let icon = LoadIconW(Some(hinstance), PCWSTR(1 as *const u16))
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinstance,
            hIcon: icon,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(std::ptr::null_mut()),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);

        // Outer size from the logical client size, including the menu bar.
        // WS_CLIPCHILDREN: the double-buffered BitBlt in WM_PAINT must never
        // paint over child controls that already drew themselves.
        let mut outer = RECT {
            left: 0,
            top: 0,
            right: sc(CLIENT_W),
            bottom: sc(CLIENT_H),
        };
        let _ = AdjustWindowRectEx(&mut outer, style, true, WINDOW_EX_STYLE::default());

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            w!("Keyboard Chatter Fix"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            outer.right - outer.left,
            outer.bottom - outer.top,
            Some(HWND::default()),
            Some(HMENU::default()),
            Some(hinstance),
            Some(init as *const Settings as *const _),
        )
        .unwrap_or_default();
        keep_inside_work_area(hwnd);

        if !icon.is_invalid() {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(icon.0 as isize)),
            );
        }

        hwnd
    }
}

/// Move the (still hidden) window so it lies inside its monitor's work
/// area: the default position may push the bottom under the taskbar.
unsafe fn keep_inside_work_area(hwnd: HWND) {
    unsafe {
        let mut rc = RECT::default();
        if GetWindowRect(hwnd, &mut rc).is_err() {
            return;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let (x, y) = clamp_into(rc, info.rcWork);
        if (x, y) != (rc.left, rc.top) {
            let _ = SetWindowPos(
                hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// Top-left that keeps `rc` inside `work` where it fits (the top-left
/// corner wins when it does not: the caption must stay reachable).
pub(super) fn clamp_into(rc: RECT, work: RECT) -> (i32, i32) {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    let x = rc.left.min(work.right - w).max(work.left);
    let y = rc.top.min(work.bottom - h).max(work.top);
    (x, y)
}

pub(crate) unsafe fn show_initial(hwnd: HWND, minimized: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if minimized { SW_HIDE } else { SW_SHOW });
        let _ = UpdateWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn window_is_pulled_back_above_the_taskbar() {
        let work = r(0, 0, 1366, 728);
        // Default position leaves the bottom under the taskbar: move up.
        assert_eq!(clamp_into(r(100, 60, 600, 760), work), (100, 28));
        // Already inside: unchanged.
        assert_eq!(clamp_into(r(10, 10, 510, 700), work), (10, 10));
        // Off the right edge of a second monitor's work area.
        let work2 = r(1920, 0, 3840, 1040);
        assert_eq!(clamp_into(r(3600, 0, 4100, 800), work2), (3340, 0));
        // Taller than the work area: the caption stays on screen.
        assert_eq!(clamp_into(r(0, 50, 500, 1000), work), (0, 0));
    }
}
