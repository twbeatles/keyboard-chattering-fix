//! History tab: blocked/all key events and a per-key summary.
//!
//! Rendering is pure (`render_events`, `render_keys`, `render_info`) and
//! unit-tested. The list control is a virtual (`LVS_OWNERDATA`) list view:
//! the timer tick only swaps the cached row vector and the item count, and
//! the control pulls cell text on demand through `LVN_GETDISPINFOW`, so a
//! 5000-entry history costs no per-item Win32 inserts.

use std::sync::Mutex;

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            DT_CALCRECT, DT_CENTER, DrawTextW, FillRect, HDC, InvalidateRect, SetBkMode,
            SetTextColor, TRANSPARENT,
        },
        UI::{
            Controls::*,
            Input::KeyboardAndMouse::EnableWindow,
            WindowsAndMessaging::{CB_GETCURSEL, GetClientRect, GetDlgItem, SendMessageW},
        },
    },
    core::{PCWSTR, PWSTR, w},
};

use super::super::{
    cue,
    ids::{ID_BTN_CLEAR_LOG, ID_HIST_INFO, ID_HIST_LIST, ID_HIST_SEARCH, ID_HIST_VIEW},
    layout::{Page, current_page, sc, showing_cleaning},
    paint::{ThemeColors, cached_brush, theme_is_dark},
    state::current_lang,
    text::{fill_combo, get_text, set_text, to_wide},
    widgets::wrap_flags,
};
use super::clock::Clock;
use super::rows::{KeyTotals, render_events, render_info, render_keys};
use super::view::{HistoryView, Row};
use crate::{
    app::state::SHARED,
    debounce::LogEvent,
    i18n::{Strings, fill, strings},
};

/// One report column. Its width is measured from the title and the longest
/// cells it is expected to hold, so no language or value is cut off.
pub(crate) struct Column {
    pub title: &'static str,
    pub cells: Vec<String>,
    pub right: bool,
    /// Takes the space the other columns leave (one per list).
    pub fill: bool,
}

pub(crate) fn column(title: &'static str, cells: &[&str], right: bool) -> Column {
    Column {
        title,
        cells: cells.iter().map(|c| c.to_string()).collect(),
        right,
        fill: false,
    }
}

/// The key-name column of a list: it gets the remaining width.
pub(crate) fn key_column(s: &Strings) -> Column {
    Column {
        fill: true,
        ..column(s.col_key, &["PageDown"], false)
    }
}

pub(super) fn columns(s: &Strings, view: HistoryView) -> Vec<Column> {
    match view {
        HistoryView::Keys => vec![
            key_column(s),
            column(s.col_presses, &["1234567"], true),
            column(s.col_blocked, &["12345"], true),
            column(s.col_rate, &["100.0%"], true),
            column(
                s.col_threshold,
                &[&fill(s.threshold_custom_fmt, &["100"])],
                true,
            ),
            column(s.col_week, &["12345"], true),
        ],
        _ => vec![
            column(s.col_time, &["12-28 23:59:59"], false),
            key_column(s),
            column(s.col_result, &[s.result_blocked, s.result_passed], false),
            column(s.col_gap, &["123456 ms"], true),
        ],
    }
}

/// Final widths: every column as wide as its content, the `fill` one takes
/// what is left of `client` but never less than its own content.
pub(crate) fn column_widths(client: i32, natural: &[i32], fill: usize) -> Vec<i32> {
    let others: i32 = natural.iter().sum::<i32>() - natural[fill];
    let mut widths = natural.to_vec();
    widths[fill] = natural[fill].max(client - others);
    widths
}

// --- Window glue (UI thread) ---------------------------------------------

/// Change key of the last render: (log seq, total, blocked, record-all,
/// front-app window).
pub(super) type RenderKey = (u64, u64, u64, bool, Option<u64>);

pub(super) struct State {
    view: HistoryView,
    query: String,
    rows: Vec<Row>,
    last_key: Option<RenderKey>,
}

pub(super) static STATE: Mutex<State> = Mutex::new(State {
    view: HistoryView::Blocked,
    query: String::new(),
    rows: Vec::new(),
    last_key: None,
});

pub(super) enum Snapshot {
    Events(Vec<LogEvent>),
    Keys(Box<KeyTotals>),
}

pub(super) unsafe fn list(hwnd: HWND) -> Option<HWND> {
    unsafe { GetDlgItem(Some(hwnd), ID_HIST_LIST).ok() }
}

/// One-time list view setup after creation.
pub(crate) unsafe fn init(hwnd: HWND) {
    unsafe {
        if let Some(lv) = list(hwnd) {
            setup_list(lv);
        }
    }
}

/// Full-row selection, double buffering, and the themed header; shared by
/// every report list in the window.
pub(crate) unsafe fn setup_list(lv: HWND) {
    unsafe {
        let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
        SendMessageW(
            lv,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            Some(WPARAM(ex as usize)),
            Some(LPARAM(ex as isize)),
        );
        let header =
            HWND(SendMessageW(lv, LVM_GETHEADER, Some(WPARAM(0)), Some(LPARAM(0))).0 as *mut _);
        dark_header::install(header);
        theme_list(lv);
    }
}

pub(crate) unsafe fn apply_theme(hwnd: HWND) {
    unsafe {
        if let Some(lv) = list(hwnd) {
            theme_list(lv);
        }
    }
}

/// Colors and visual style of a report list for the current theme.
pub(crate) unsafe fn theme_list(lv: HWND) {
    unsafe {
        let dark = theme_is_dark();
        let c = ThemeColors::new(dark);
        for msg in [LVM_SETBKCOLOR, LVM_SETTEXTBKCOLOR] {
            SendMessageW(lv, msg, Some(WPARAM(0)), Some(LPARAM(c.card_bg.0 as isize)));
        }
        SendMessageW(
            lv,
            LVM_SETTEXTCOLOR,
            Some(WPARAM(0)),
            Some(LPARAM(c.text_primary.0 as isize)),
        );
        let header =
            HWND(SendMessageW(lv, LVM_GETHEADER, Some(WPARAM(0)), Some(LPARAM(0))).0 as *mut _);
        if dark {
            let _ = SetWindowTheme(lv, w!("DarkMode_Explorer"), PCWSTR::null());
            let _ = SetWindowTheme(header, w!("DarkMode_ItemsView"), PCWSTR::null());
        } else {
            let _ = SetWindowTheme(lv, w!("Explorer"), PCWSTR::null());
            let _ = SetWindowTheme(header, PCWSTR::null(), PCWSTR::null());
        }
        let _ = InvalidateRect(Some(lv), None, true);
        let _ = InvalidateRect(Some(header), None, true);
    }
}

pub(super) unsafe fn rebuild_columns(hwnd: HWND, view: HistoryView) {
    unsafe {
        if let Some(lv) = list(hwnd) {
            set_columns(lv, &columns(strings(current_lang()), view));
        }
        // "Clear history" empties the event log; the per-key totals are not
        // part of it, so the button would seem to do nothing there.
        if let Ok(clear) = GetDlgItem(Some(hwnd), ID_BTN_CLEAR_LOG) {
            let _ = EnableWindow(clear, view != HistoryView::Keys);
        }
    }
}

/// Replace every column.
pub(crate) unsafe fn set_columns(lv: HWND, cols: &[Column]) {
    unsafe {
        while SendMessageW(lv, LVM_DELETECOLUMN, Some(WPARAM(0)), Some(LPARAM(0))).0 != 0 {}
        let width = |text: &str| {
            let text = to_wide(text);
            SendMessageW(
                lv,
                LVM_GETSTRINGWIDTHW,
                Some(WPARAM(0)),
                Some(LPARAM(text.as_ptr() as isize)),
            )
            .0 as i32
        };
        let natural: Vec<i32> = cols
            .iter()
            .map(|c| {
                let cells = c.cells.iter().map(|text| width(text));
                cells.fold(width(c.title), i32::max) + sc(16)
            })
            .collect();
        let fill = cols.iter().position(|c| c.fill).unwrap_or(0);
        let client = client_width(lv);
        let widths = column_widths(client, &natural, fill);
        for (i, col) in cols.iter().enumerate() {
            let mut text = to_wide(col.title);
            let item = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT,
                fmt: if col.right { LVCFMT_RIGHT } else { LVCFMT_LEFT },
                cx: widths[i],
                pszText: PWSTR(text.as_mut_ptr()),
                ..Default::default()
            };
            SendMessageW(
                lv,
                LVM_INSERTCOLUMNW,
                Some(WPARAM(i)),
                Some(LPARAM(&item as *const _ as isize)),
            );
        }
        FITTED.lock().unwrap().retain(|f| f.0 != lv.0 as isize);
        FITTED.lock().unwrap().push((lv.0 as isize, client, fill));
    }
}

/// Per list: (window handle, client width its columns fit, `fill` column).
static FITTED: Mutex<Vec<(isize, i32, usize)>> = Mutex::new(Vec::new());

unsafe fn client_width(lv: HWND) -> i32 {
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(lv, &mut rc);
        rc.right - rc.left
    }
}

/// The vertical scroll bar came or went: give the difference to the `fill`
/// column, so no horizontal scroll bar appears. Widths the user dragged are
/// left alone otherwise.
unsafe fn refit_columns(lv: HWND) {
    unsafe {
        let client = client_width(lv);
        let (delta, fill) = {
            let mut fitted = FITTED.lock().unwrap();
            let Some(f) = fitted.iter_mut().find(|f| f.0 == lv.0 as isize) else {
                return;
            };
            let delta = client - f.1;
            f.1 = client;
            (delta, f.2)
        };
        if delta != 0 {
            let now = SendMessageW(lv, LVM_GETCOLUMNWIDTH, Some(WPARAM(fill)), None).0 as i32;
            SendMessageW(
                lv,
                LVM_SETCOLUMNWIDTH,
                Some(WPARAM(fill)),
                Some(LPARAM((now + delta).max(sc(48)) as isize)),
            );
        }
    }
}

/// Show `count` rows of a virtual list whose rows were just replaced.
pub(crate) unsafe fn set_row_count(lv: HWND, count: usize) {
    unsafe {
        SendMessageW(
            lv,
            LVM_SETITEMCOUNT,
            Some(WPARAM(count)),
            Some(LPARAM(LVSICF_NOSCROLL as isize)),
        );
        refit_columns(lv);
        let _ = InvalidateRect(Some(lv), None, false);
    }
}

/// Retranslate the view selector, search hint, and columns.
pub(crate) unsafe fn apply_language(hwnd: HWND) {
    unsafe {
        let s = strings(current_lang());
        let view = STATE.lock().unwrap().view;
        fill_combo(hwnd, ID_HIST_VIEW, s.history_views, view.index());
        cue::set(hwnd, ID_HIST_SEARCH, s.history_search_cue);
        rebuild_columns(hwnd, view);
        refresh(hwnd, true);
    }
}

pub(crate) unsafe fn on_view_changed(hwnd: HWND) {
    unsafe {
        let sel = GetDlgItem(Some(hwnd), ID_HIST_VIEW)
            .map(|h| SendMessageW(h, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0)
            .unwrap_or(0);
        let view = HistoryView::from_index(sel);
        STATE.lock().unwrap().view = view;
        rebuild_columns(hwnd, view);
        refresh(hwnd, true);
    }
}

pub(crate) unsafe fn on_search_changed(hwnd: HWND) {
    unsafe {
        STATE.lock().unwrap().query = get_text(hwnd, ID_HIST_SEARCH);
        refresh(hwnd, true);
    }
}

/// Force the next refresh to re-render (thresholds or language changed).
pub(crate) fn invalidate() {
    STATE.lock().unwrap().last_key = None;
}

/// Re-render when the History tab is visible and something changed.
/// Locks are taken one at a time and released before any Win32 call.
pub(crate) unsafe fn refresh(hwnd: HWND, force: bool) {
    unsafe {
        if current_page() != Page::History || showing_cleaning() {
            return;
        }
        let (view, query, last_key) = {
            let st = STATE.lock().unwrap();
            (st.view, st.query.clone(), st.last_key)
        };
        // The 7-day column comes from the saved day history, read first so
        // the lock order stays SAVED before SHARED everywhere.
        let week_blocked = if view == HistoryView::Keys {
            super::rows::week_blocked_now()
        } else {
            [0; 256]
        };
        let Some(shared) = SHARED.get() else {
            return;
        };
        let (key, snapshot) = {
            let g = shared.lock().unwrap();
            let d = &g.debouncer;
            let key: RenderKey = match view {
                HistoryView::Keys => (
                    d.log_seq,
                    d.total_presses,
                    d.blocked_presses,
                    d.record_all_keys,
                    d.app_threshold_ms(),
                ),
                _ => (d.log_seq, 0, 0, d.record_all_keys, d.app_threshold_ms()),
            };
            if !force && last_key == Some(key) {
                return;
            }
            let snapshot = match view {
                HistoryView::Keys => {
                    let mut thresholds = [(0u64, false); 256];
                    for (vk, slot) in thresholds.iter_mut().enumerate() {
                        *slot = d.key_threshold_ms(vk as u8);
                    }
                    Snapshot::Keys(Box::new(KeyTotals {
                        presses: d.per_key_presses,
                        blocked: d.per_key_blocked,
                        week_blocked,
                        thresholds,
                        app_threshold: d.app_threshold_ms(),
                    }))
                }
                _ => Snapshot::Events(d.log_events.iter().copied().collect()),
            };
            (key, snapshot)
        };

        let s = strings(current_lang());
        let rows = match &snapshot {
            Snapshot::Events(events) => render_events(s, events, view, &query, &Clock::now()),
            Snapshot::Keys(totals) => render_keys(s, totals, &query),
        };
        let count = rows.len();
        {
            let mut st = STATE.lock().unwrap();
            st.rows = rows;
            st.last_key = Some(key);
        }

        if let Some(lv) = list(hwnd) {
            set_row_count(lv, count);
        }
        set_text(hwnd, ID_HIST_INFO, &render_info(s, view, count, key.3));
    }
}

/// Dark-mode column headers. The themed header ignores `SetTextColor`
/// (black text on the dark list) and the list view swallows custom-draw
/// results for it, so the header is subclassed and painted here whenever
/// the app theme is dark. Light mode defers to the system look.
pub(super) mod dark_header {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
            Graphics::Gdi::{
                BeginPaint, CreatePen, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT,
                DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FillRect, HFONT,
                LineTo, MoveToEx, PAINTSTRUCT, PS_SOLID, SelectObject, SetBkMode, SetTextColor,
                TRANSPARENT,
            },
            UI::{
                Controls::*,
                Shell::{DefSubclassProc, SetWindowSubclass},
                WindowsAndMessaging::{GetClientRect, WM_ERASEBKGND, WM_GETFONT, WM_PAINT},
            },
        },
        core::PWSTR,
    };

    use super::{ThemeColors, cached_brush, sc, theme_is_dark};

    const SUBCLASS_ID: usize = 0x4B43_4844; // "KCHD"

    pub(super) unsafe fn install(header: HWND) {
        unsafe {
            if !header.is_invalid() {
                let _ = SetWindowSubclass(header, Some(proc), SUBCLASS_ID, 0);
            }
        }
    }

    unsafe extern "system" fn proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        unsafe {
            if theme_is_dark() {
                match msg {
                    WM_ERASEBKGND => return LRESULT(1),
                    WM_PAINT => {
                        let mut ps = PAINTSTRUCT::default();
                        let hdc = BeginPaint(hwnd, &mut ps);
                        paint(hwnd, hdc);
                        let _ = EndPaint(hwnd, &ps);
                        return LRESULT(0);
                    }
                    _ => {}
                }
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }

    pub(super) unsafe fn paint(header: HWND, hdc: windows::Win32::Graphics::Gdi::HDC) {
        unsafe {
            let c = ThemeColors::new(true);
            let mut client = RECT::default();
            let _ = GetClientRect(header, &mut client);
            // Background, including the strip right of the last column.
            FillRect(hdc, &client, cached_brush(c.tab_track));

            let font = windows::Win32::UI::WindowsAndMessaging::SendMessageW(
                header,
                WM_GETFONT,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
            let old_font = SelectObject(hdc, HFONT(font.0 as *mut _).into());
            let _ = SetTextColor(hdc, c.text_secondary);
            let _ = SetBkMode(hdc, TRANSPARENT);
            let pen = CreatePen(PS_SOLID, 1, c.card_border);
            let old_pen = SelectObject(hdc, pen.into());

            use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
            let count = SendMessageW(header, HDM_GETITEMCOUNT, Some(WPARAM(0)), Some(LPARAM(0))).0;
            for index in 0..count.max(0) as usize {
                let mut item_rc = RECT::default();
                SendMessageW(
                    header,
                    HDM_GETITEMRECT,
                    Some(WPARAM(index)),
                    Some(LPARAM(&mut item_rc as *mut _ as isize)),
                );
                let mut text = [0u16; 64];
                let mut item = HDITEMW {
                    mask: HDI_TEXT | HDI_FORMAT,
                    pszText: PWSTR(text.as_mut_ptr()),
                    cchTextMax: text.len() as i32,
                    ..Default::default()
                };
                SendMessageW(
                    header,
                    HDM_GETITEMW,
                    Some(WPARAM(index)),
                    Some(LPARAM(&mut item as *mut _ as isize)),
                );
                let len = text.iter().position(|&u| u == 0).unwrap_or(text.len());
                let mut rc = item_rc;
                rc.left += sc(6);
                rc.right -= sc(6);
                let align = if item.fmt.0 & HDF_RIGHT.0 != 0 {
                    DT_RIGHT
                } else {
                    DT_LEFT
                };
                DrawTextW(
                    hdc,
                    &mut text[..len],
                    &mut rc,
                    align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
                // Thin divider on the item's right edge.
                let _ = MoveToEx(hdc, item_rc.right - 1, item_rc.top + sc(4), None);
                let _ = LineTo(hdc, item_rc.right - 1, item_rc.bottom - sc(4));
            }
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(pen.into());
            SelectObject(hdc, old_font);
        }
    }
}

/// Copy `text` into the list's cell buffer (truncated, NUL-terminated).
/// The caller has checked that the buffer exists.
pub(crate) unsafe fn write_cell(info: &mut NMLVDISPINFOW, text: &str) {
    unsafe {
        let buf =
            std::slice::from_raw_parts_mut(info.item.pszText.0, info.item.cchTextMax as usize);
        let mut n = 0;
        for unit in text.encode_utf16() {
            if n + 1 >= buf.len() {
                break;
            }
            buf[n] = unit;
            n += 1;
        }
        buf[n] = 0;
    }
}

/// `NM_CUSTOMDRAW` of a report list: highlighted rows in the warning color,
/// and `empty` centered in the body while there are no rows (the list's own
/// empty text is unreadable in the dark theme).
pub(crate) unsafe fn list_custom_draw(
    lparam: LPARAM,
    empty: Option<&str>,
    highlight: impl Fn(usize) -> bool,
) -> LRESULT {
    unsafe {
        let cd = &mut *(lparam.0 as *mut NMLVCUSTOMDRAW);
        let reply = match cd.nmcd.dwDrawStage {
            CDDS_PREPAINT if empty.is_some() => CDRF_NOTIFYPOSTPAINT,
            CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW,
            CDDS_ITEMPREPAINT if highlight(cd.nmcd.dwItemSpec) => {
                cd.clrText = ThemeColors::new(theme_is_dark()).warn;
                CDRF_NEWFONT
            }
            CDDS_POSTPAINT => {
                if let Some(text) = empty {
                    draw_empty(cd.nmcd.hdr.hwndFrom, cd.nmcd.hdc, text);
                }
                CDRF_DODEFAULT
            }
            _ => CDRF_DODEFAULT,
        };
        LRESULT(reply as isize)
    }
}

unsafe fn draw_empty(lv: HWND, hdc: HDC, text: &str) {
    unsafe {
        let c = ThemeColors::new(theme_is_dark());
        let mut body = RECT::default();
        let _ = GetClientRect(lv, &mut body);
        let header =
            HWND(SendMessageW(lv, LVM_GETHEADER, Some(WPARAM(0)), Some(LPARAM(0))).0 as *mut _);
        let mut head = RECT::default();
        let _ = GetClientRect(header, &mut head);
        body.top += head.bottom;
        FillRect(hdc, &body, cached_brush(c.card_bg));
        body.left += sc(24);
        body.right -= sc(24);
        let mut text: Vec<u16> = text.encode_utf16().collect();
        let flags = wrap_flags(current_lang()) | DT_CENTER;
        let mut size = body;
        let _ = DrawTextW(hdc, &mut text.clone(), &mut size, flags | DT_CALCRECT);
        body.top += ((body.bottom - body.top) - (size.bottom - size.top)).max(0) * 2 / 5;
        let _ = SetTextColor(hdc, c.text_secondary);
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = DrawTextW(hdc, &mut text, &mut body, flags);
    }
}

/// The key of the row double-clicked in the per-key summary, if that is
/// what this `WM_NOTIFY` is.
pub(crate) unsafe fn double_clicked_vk(lparam: LPARAM) -> Option<u8> {
    unsafe {
        let hdr = &*(lparam.0 as *const windows::Win32::UI::Controls::NMHDR);
        if hdr.idFrom != ID_HIST_LIST as usize || hdr.code != NM_DBLCLK {
            return None;
        }
        let item = (*(lparam.0 as *const NMITEMACTIVATE)).iItem;
        let st = STATE.lock().unwrap();
        if st.view != HistoryView::Keys || item < 0 {
            return None;
        }
        st.rows.get(item as usize).and_then(|r| r.vk)
    }
}

/// `WM_NOTIFY` from the list: serve cell text and color blocked rows.
pub(crate) unsafe fn on_notify(lparam: LPARAM) -> Option<LRESULT> {
    unsafe {
        let hdr = &*(lparam.0 as *const windows::Win32::UI::Controls::NMHDR);
        if hdr.idFrom != ID_HIST_LIST as usize {
            return None;
        }
        match hdr.code {
            LVN_GETDISPINFOW => {
                let info = &mut *(lparam.0 as *mut NMLVDISPINFOW);
                if (info.item.mask & LVIF_TEXT).0 != 0
                    && !info.item.pszText.is_null()
                    && info.item.cchTextMax > 0
                {
                    let st = STATE.lock().unwrap();
                    let text = st
                        .rows
                        .get(info.item.iItem as usize)
                        .and_then(|r| r.cells.get(info.item.iSubItem as usize))
                        .map(String::as_str)
                        .unwrap_or("");
                    write_cell(info, text);
                }
                Some(LRESULT(0))
            }
            NM_CUSTOMDRAW => {
                let st = STATE.lock().unwrap();
                let empty = st
                    .rows
                    .is_empty()
                    .then(|| strings(current_lang()).history_empty);
                Some(list_custom_draw(lparam, empty, |i| {
                    st.rows.get(i).is_some_and(|r| r.highlight)
                }))
            }
            _ => None,
        }
    }
}
