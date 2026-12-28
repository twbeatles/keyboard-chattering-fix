//! Controls painted by us: toggle switches, push buttons, tabs, the status
//! pill, and multi-line text.
//!
//! Native themed checkboxes ignore `WM_CTLCOLORSTATIC` text colors, so in
//! dark mode their labels turn black on gray. Drawing these few controls
//! ourselves keeps both themes consistent and lets the toggles look like
//! Windows 11 switches.
//!
//! Only the looks are ours. Toggles are real check boxes and tabs real
//! radio buttons whose `WM_PAINT` is handled in a subclass, so assistive
//! tools read their state and arrow keys step through the tabs; push buttons
//! are `BS_OWNERDRAW` and wrapped text is `SS_OWNERDRAW` (`WM_DRAWITEM`).

use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicIsize, Ordering},
};

use windows::Win32::{
    Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    UI::{
        Controls::*,
        Input::KeyboardAndMouse::{IsWindowEnabled, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
        Shell::{DefSubclassProc, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};

use super::{
    flash::{self, Tone},
    ids::{ID_HOME_NOTE, ID_SAVE_STATUS, ID_TAB_ADVANCED, ID_TAB_SETTINGS},
    layout::{Kind, Page, SPECS, Spec, current_page, sc, spec},
    paint::{ThemeColors, cached_brush, static_colors, theme_is_dark},
    settings_form,
    state::current_lang,
};
use crate::i18n::Language;

static TOGGLES: Mutex<Vec<(i32, bool)>> = Mutex::new(Vec::new());
/// Protection state as last rendered, read by the pill painter so paint
/// paths never lock the hook's shared state.
static PROTECTION_ON: AtomicBool = AtomicBool::new(true);
/// Whether the line under the protection switch is a notice (why nothing is
/// filtered) rather than the plain description.
static HOME_NOTICE: AtomicBool = AtomicBool::new(false);
/// The button under the mouse pointer (window handle, 0 = none).
static HOT: AtomicIsize = AtomicIsize::new(0);

const BUTTON_SUBCLASS_ID: usize = 0x4B43_4856; // "KCHV"

pub(crate) fn get_toggle(id: i32) -> bool {
    TOGGLES
        .lock()
        .unwrap()
        .iter()
        .find(|(i, _)| *i == id)
        .is_some_and(|(_, on)| *on)
}

fn store_toggle(id: i32, on: bool) {
    let mut t = TOGGLES.lock().unwrap();
    match t.iter_mut().find(|(i, _)| *i == id) {
        Some(slot) => slot.1 = on,
        None => t.push((id, on)),
    }
}

pub(crate) unsafe fn set_toggle(parent: HWND, id: i32, on: bool) {
    unsafe {
        store_toggle(id, on);
        if let Ok(h) = GetDlgItem(Some(parent), id) {
            let check = if on { BST_CHECKED } else { BST_UNCHECKED };
            SendMessageW(h, BM_SETCHECK, Some(WPARAM(check.0 as usize)), None);
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

/// Check the tab of the page being shown (the others are unchecked), which
/// also makes it the one the Tab key stops at.
pub(crate) unsafe fn sync_tabs(parent: HWND) {
    unsafe {
        for page in Page::ALL {
            if let Ok(h) = GetDlgItem(Some(parent), page.tab_id()) {
                let check = if page == current_page() {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                };
                SendMessageW(h, BM_SETCHECK, Some(WPARAM(check.0 as usize)), None);
            }
        }
    }
}

/// Repaint one control.
pub(crate) unsafe fn repaint(parent: HWND, id: i32) {
    unsafe {
        if let Ok(h) = GetDlgItem(Some(parent), id) {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

/// Flip a toggle after a click and return its new state.
pub(crate) unsafe fn flip_toggle(parent: HWND, id: i32) -> bool {
    unsafe {
        let on = !get_toggle(id);
        set_toggle(parent, id, on);
        on
    }
}

pub(crate) fn set_protection_on(on: bool) {
    PROTECTION_ON.store(on, Ordering::Relaxed);
}

pub(crate) fn set_home_notice(on: bool) {
    HOME_NOTICE.store(on, Ordering::Relaxed);
}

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

/// One filled shape of an owner-drawn control, in device pixels.
#[derive(Clone, Copy)]
enum Shape {
    /// Rounded rectangle with a `width`-px border; `radius` is the corner
    /// diameter.
    Round {
        rc: RECT,
        fill: COLORREF,
        border: COLORREF,
        width: i32,
        radius: i32,
    },
    Ellipse {
        rc: RECT,
        fill: COLORREF,
    },
}

/// Supersampling factor for [`paint_shapes`].
const SS: i32 = 4;

/// Paint `shapes` over `bg` inside `area` with smooth edges.
///
/// GDI draws `RoundRect`/`Ellipse` without anti-aliasing, so small curves
/// (the toggle track and knob above all) look jagged in both themes. The
/// shapes are drawn at `SS`× size into an off-screen bitmap and shrunk back
/// with `HALFTONE` filtering, which averages the edge pixels. Falls back to
/// direct (aliased) drawing if the bitmap cannot be created.
unsafe fn paint_shapes(hdc: HDC, area: RECT, bg: COLORREF, shapes: &[Shape]) {
    unsafe {
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        if w <= 0 || h <= 0 {
            return;
        }
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = if mem.is_invalid() {
            HBITMAP::default()
        } else {
            CreateCompatibleBitmap(hdc, w * SS, h * SS)
        };
        if bmp.is_invalid() {
            if !mem.is_invalid() {
                let _ = DeleteDC(mem);
            }
            let _ = FillRect(hdc, &area, cached_brush(bg));
            for shape in shapes {
                draw_shape(hdc, shape, 1);
            }
            return;
        }
        let old_bmp = SelectObject(mem, bmp.into());
        let full = RECT {
            left: 0,
            top: 0,
            right: w * SS,
            bottom: h * SS,
        };
        let _ = FillRect(mem, &full, cached_brush(bg));
        // Shapes are given in `hdc` coordinates; the bitmap starts at `area`.
        let _ = SetViewportOrgEx(mem, -area.left * SS, -area.top * SS, None);
        for shape in shapes {
            draw_shape(mem, shape, SS);
        }
        let _ = SetViewportOrgEx(mem, 0, 0, None);
        let old_mode = SetStretchBltMode(hdc, HALFTONE);
        let _ = SetBrushOrgEx(hdc, 0, 0, None);
        let _ = StretchBlt(
            hdc,
            area.left,
            area.top,
            w,
            h,
            Some(mem),
            0,
            0,
            w * SS,
            h * SS,
            SRCCOPY,
        );
        SetStretchBltMode(hdc, STRETCH_BLT_MODE(old_mode));
        SelectObject(mem, old_bmp);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
    }
}

/// Draw one shape scaled by `k` (coordinates and border multiplied, so it
/// shrinks back to the size asked for).
unsafe fn draw_shape(hdc: HDC, shape: &Shape, k: i32) {
    unsafe {
        let scaled = |rc: &RECT| (rc.left * k, rc.top * k, rc.right * k, rc.bottom * k);
        match *shape {
            Shape::Round {
                rc,
                fill,
                border,
                width,
                radius,
            } => {
                // INSIDEFRAME keeps the wide pen inside the rectangle.
                let pen = CreatePen(PS_INSIDEFRAME, k * width, border);
                let old_pen = SelectObject(hdc, pen.into());
                let old_brush = SelectObject(hdc, cached_brush(fill).into());
                let (l, t, r, b) = scaled(&rc);
                let _ = RoundRect(hdc, l, t, r, b, radius * k, radius * k);
                SelectObject(hdc, old_brush);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen.into());
            }
            Shape::Ellipse { rc, fill } => {
                let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
                let old_brush = SelectObject(hdc, cached_brush(fill).into());
                let (l, t, r, b) = scaled(&rc);
                // A null pen leaves the right/bottom edge unpainted: add it back.
                let _ = Ellipse(hdc, l, t, r + 1, b + 1);
                SelectObject(hdc, old_brush);
                SelectObject(hdc, old_pen);
            }
        }
    }
}

unsafe fn control_text(h: HWND) -> Vec<u16> {
    unsafe {
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(h, &mut buf) as usize;
        buf[..len.min(buf.len())].to_vec()
    }
}

unsafe fn draw_label(
    hdc: HDC,
    text: &mut [u16],
    rc: &mut RECT,
    color: COLORREF,
    flags: DRAW_TEXT_FORMAT,
) {
    unsafe {
        let _ = SetTextColor(hdc, color);
        let _ = SetBkMode(hdc, TRANSPARENT);
        let _ = DrawTextW(hdc, text, rc, flags | DT_NOPREFIX);
    }
}

/// What the pointer and keyboard are doing to a button.
#[derive(Clone, Copy)]
struct Look {
    hot: bool,
    pressed: bool,
    focused: bool,
    disabled: bool,
}

impl Look {
    /// `value` for the current state of a surface that reacts to the mouse.
    fn pick<T>(self, normal: T, hot: T, pressed: T) -> T {
        if self.disabled {
            normal
        } else if self.pressed {
            pressed
        } else if self.hot {
            hot
        } else {
            normal
        }
    }
}

/// Dialog convention: focus is shown once the keyboard has been used.
unsafe fn shows_focus(h: HWND) -> bool {
    unsafe { SendMessageW(h, WM_QUERYUISTATE, None, None).0 as u32 & UISF_HIDEFOCUS == 0 }
}

/// `WM_DRAWITEM`: push buttons and wrapped text.
pub(crate) unsafe fn draw_item(lparam: LPARAM) -> bool {
    unsafe {
        let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
        let Some(spec) = spec(dis.CtlID as i32) else {
            return false;
        };
        if dis.CtlType == ODT_STATIC && spec.kind.is_wrapped() {
            draw_wrapped(dis.hwndItem, dis.hDC, dis.rcItem, spec);
            return true;
        }
        if dis.CtlType != ODT_BUTTON {
            return false;
        }
        let state = dis.itemState.0;
        let look = Look {
            hot: HOT.load(Ordering::Relaxed) == dis.hwndItem.0 as isize,
            pressed: state & ODS_SELECTED.0 != 0,
            focused: state & ODS_FOCUS.0 != 0 && shows_focus(dis.hwndItem),
            disabled: state & ODS_DISABLED.0 != 0,
        };
        draw_button(dis.hwndItem, dis.hDC, dis.rcItem, spec, look);
        true
    }
}

/// Paint a toggle or tab in its current state.
unsafe fn draw_checkable(h: HWND, hdc: HDC, spec: &Spec) {
    unsafe {
        let state = SendMessageW(h, BM_GETSTATE, None, None).0 as u32;
        let look = Look {
            hot: HOT.load(Ordering::Relaxed) == h.0 as isize,
            pressed: state & BST_PUSHED != 0,
            focused: state & BST_FOCUS != 0 && shows_focus(h),
            disabled: !IsWindowEnabled(h).as_bool(),
        };
        let mut rc = RECT::default();
        let _ = GetClientRect(h, &mut rc);
        draw_button(h, hdc, rc, spec, look);
    }
}

/// Text color of a wrapped line: its role, unless it currently reports a
/// result, a notice, or unsaved changes.
fn wrapped_color(spec: &Spec, c: &ThemeColors) -> COLORREF {
    match flash::tone(spec.id) {
        Some(Tone::Done) => return c.status_active_fg,
        Some(Tone::Problem) => return c.warn,
        None => {}
    }
    match spec.id {
        ID_HOME_NOTE if HOME_NOTICE.load(Ordering::Relaxed) => c.status_paused_fg,
        ID_SAVE_STATUS if settings_form::has_unsaved_changes() => c.status_paused_fg,
        ID_SAVE_STATUS => c.status_active_fg,
        _ => static_colors(spec.kind, spec.on_card, c).0,
    }
}

/// How multi-line text of `lang` breaks. Korean separates words with
/// spaces; without this flag GDI also breaks between any two syllables.
/// Japanese has no spaces and needs those breaks.
pub(crate) fn wrap_flags(lang: Language) -> DRAW_TEXT_FORMAT {
    let base = DT_WORDBREAK | DT_NOPREFIX;
    if lang == Language::Ko {
        base | DT_NOFULLWIDTHCHARBREAK
    } else {
        base
    }
}

unsafe fn draw_wrapped(h: HWND, hdc: HDC, rc: RECT, spec: &Spec) {
    unsafe {
        let c = ThemeColors::new(theme_is_dark());
        let bg = if spec.on_card { c.card_bg } else { c.bg };
        let _ = FillRect(hdc, &rc, cached_brush(bg));
        let mut text = control_text(h);
        if text.is_empty() {
            return;
        }
        let font = SendMessageW(h, WM_GETFONT, None, None);
        let old_font = SelectObject(hdc, HFONT(font.0 as *mut _).into());
        let mut flags = wrap_flags(current_lang()) | DT_END_ELLIPSIS;
        if spec.kind == Kind::CleanBody {
            flags |= DT_CENTER;
        }
        let mut place = rc;
        if spec.kind == Kind::Status {
            // One line sits level with the Save button, two still fit.
            let mut size = rc;
            let _ = DrawTextW(hdc, &mut text.clone(), &mut size, flags | DT_CALCRECT);
            place.top += ((rc.bottom - rc.top) - (size.bottom - size.top)).max(0) / 2;
        }
        draw_label(hdc, &mut text, &mut place, wrapped_color(spec, &c), flags);
        SelectObject(hdc, old_font);
    }
}

fn inset(rc: RECT, dx: i32, dy: i32) -> RECT {
    RECT {
        left: rc.left + dx,
        top: rc.top + dy,
        right: rc.right - dx,
        bottom: rc.bottom - dy,
    }
}

const LINE: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_VCENTER.0 | DT_SINGLELINE.0 | DT_END_ELLIPSIS.0);

/// Paint one button of any kind.
unsafe fn draw_button(h: HWND, hdc: HDC, rc: RECT, spec: &Spec, look: Look) {
    unsafe {
        let c = ThemeColors::new(theme_is_dark());
        let parent_bg = match spec.kind {
            Kind::Tab => c.tab_track,
            _ if spec.on_card => c.card_bg,
            _ => c.bg,
        };
        let mut text = control_text(h);
        let font = SendMessageW(h, WM_GETFONT, None, None);
        let old_font = SelectObject(hdc, HFONT(font.0 as *mut _).into());
        // Focus replaces the 1-px border with a 2-px ring in the text color.
        let edge = |border: COLORREF| {
            if look.focused {
                (c.text_primary, sc(2).max(2))
            } else {
                (border, 1)
            }
        };

        match spec.kind {
            Kind::Toggle | Kind::ToggleLarge => {
                let on = get_toggle(spec.id);
                let (tw, th) = (sc(40), sc(20));
                let top = rc.top + (rc.bottom - rc.top - th) / 2;
                let track = RECT {
                    left: rc.left,
                    top,
                    right: rc.left + tw,
                    bottom: top + th,
                };
                // The knob grows a little under the pointer, like Windows 11.
                let grow = look.pick(0, sc(1), sc(1));
                let knob_d = th - sc(8);
                let knob_left = if on {
                    track.right - sc(4) - knob_d
                } else {
                    track.left + sc(4)
                };
                let knob = RECT {
                    left: knob_left - grow,
                    top: top + sc(4) - grow,
                    right: knob_left + knob_d + grow,
                    bottom: top + sc(4) + knob_d + grow,
                };
                let (fill, border, knob_fill) = if on {
                    let f = look.pick(c.accent, c.accent_hover, c.accent_pressed);
                    (f, f, c.on_accent)
                } else {
                    let f = look.pick(parent_bg, c.button_hover, c.button_pressed);
                    let line = look.pick(c.toggle_off, c.button_active_text, c.button_active_text);
                    (f, line, line)
                };
                let mut label = RECT {
                    left: track.right + sc(12),
                    ..rc
                };
                let mut shapes = vec![
                    Shape::Round {
                        rc: track,
                        fill,
                        border,
                        width: 1,
                        radius: th,
                    },
                    Shape::Ellipse {
                        rc: knob,
                        fill: knob_fill,
                    },
                ];
                if look.focused {
                    let mut size = label;
                    let _ = DrawTextW(
                        hdc,
                        &mut text.clone(),
                        &mut size,
                        DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
                    );
                    let (border, width) = edge(parent_bg);
                    shapes.push(Shape::Round {
                        rc: RECT {
                            left: label.left - sc(6),
                            top: rc.top,
                            right: (size.right + sc(6)).min(rc.right),
                            bottom: rc.bottom,
                        },
                        fill: parent_bg,
                        border,
                        width,
                        radius: sc(8),
                    });
                }
                paint_shapes(hdc, rc, parent_bg, &shapes);
                draw_label(hdc, &mut text, &mut label, c.text_primary, DT_LEFT | LINE);
            }
            Kind::Button | Kind::Primary => {
                let (fill, border, fg) = if spec.kind == Kind::Primary {
                    let f = look.pick(c.accent, c.accent_hover, c.accent_pressed);
                    (f, f, c.on_accent)
                } else if look.disabled {
                    (parent_bg, c.card_border, c.disabled_text)
                } else {
                    (
                        look.pick(c.button_bg, c.button_hover, c.button_pressed),
                        c.button_border,
                        look.pick(c.text_primary, c.button_active_text, c.button_active_text),
                    )
                };
                let (border, width) = edge(border);
                let shape = Shape::Round {
                    rc,
                    fill,
                    border,
                    width,
                    radius: sc(8),
                };
                paint_shapes(hdc, rc, parent_bg, &[shape]);
                draw_label(hdc, &mut text, &mut rc.clone(), fg, DT_CENTER | LINE);
            }
            Kind::Tab => {
                let selected = Page::from_tab_id(spec.id) == Some(current_page());
                let (fill, border, fg) = if selected {
                    (c.tab_selected, c.card_border, c.tab_selected_text)
                } else {
                    let f = look.pick(c.tab_track, c.button_hover, c.button_pressed);
                    let fg =
                        look.pick(c.text_secondary, c.button_active_text, c.button_active_text);
                    (f, f, fg)
                };
                let (border, width) = edge(border);
                let mut shapes = vec![Shape::Round {
                    rc: inset(rc, sc(2), sc(1)),
                    fill,
                    border,
                    width,
                    radius: sc(8),
                }];
                let unsaved = match spec.id {
                    ID_TAB_SETTINGS => settings_form::unsaved_on(Page::Settings),
                    ID_TAB_ADVANCED => settings_form::unsaved_on(Page::Advanced),
                    _ => false,
                };
                if unsaved {
                    // On the highlight color only its own text color is safe.
                    let dot = if fill == c.accent {
                        fg
                    } else {
                        c.status_paused_fg
                    };
                    let d = sc(6);
                    let (right, top) = (rc.right - sc(8), rc.top + sc(6));
                    shapes.push(Shape::Ellipse {
                        rc: RECT {
                            left: right - d,
                            top,
                            right,
                            bottom: top + d,
                        },
                        fill: dot,
                    });
                }
                paint_shapes(hdc, rc, parent_bg, &shapes);
                draw_label(hdc, &mut text, &mut rc.clone(), fg, DT_CENTER | LINE);
            }
            Kind::Pill => {
                let on = PROTECTION_ON.load(Ordering::Relaxed);
                let (fg, bg) = if on {
                    (c.status_active_fg, c.status_active_bg)
                } else {
                    (c.status_paused_fg, c.status_paused_bg)
                };
                // Hover shows the outline a button has; pressed empties it.
                let fill = look.pick(bg, bg, parent_bg);
                // (A contrast theme has no tinted background: outline always.)
                let rest = if bg == parent_bg { fg } else { bg };
                let (border, width) = edge(look.pick(rest, fg, fg));
                let mut size = rc;
                let _ = DrawTextW(
                    hdc,
                    &mut text.clone(),
                    &mut size,
                    DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX,
                );
                let (dot, gap) = (sc(8), sc(7));
                let content = dot + gap + (size.right - size.left);
                let left = rc.left + ((rc.right - rc.left) - content).max(0) / 2;
                let top = rc.top + (rc.bottom - rc.top - dot) / 2;
                let dot_rc = RECT {
                    left,
                    top,
                    right: left + dot,
                    bottom: top + dot,
                };
                let mut shapes = vec![
                    Shape::Round {
                        rc,
                        fill,
                        border,
                        width,
                        radius: rc.bottom - rc.top,
                    },
                    Shape::Ellipse {
                        rc: dot_rc,
                        fill: fg,
                    },
                ];
                if !on {
                    // A ring, so on/off does not rest on color alone.
                    shapes.push(Shape::Ellipse {
                        rc: inset(dot_rc, sc(2), sc(2)),
                        fill,
                    });
                }
                paint_shapes(hdc, rc, parent_bg, &shapes);
                let mut label = RECT {
                    left: dot_rc.right + gap,
                    ..rc
                };
                draw_label(hdc, &mut text, &mut label, fg, DT_LEFT | LINE);
            }
            _ => {}
        }
        SelectObject(hdc, old_font);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_state_round_trips_per_id() {
        // IDs outside the real layout so parallel UI tests cannot collide.
        store_toggle(9001, true);
        store_toggle(9002, false);
        assert!(get_toggle(9001));
        assert!(!get_toggle(9002));
        store_toggle(9001, false);
        assert!(!get_toggle(9001));
        // Unknown controls read as off instead of panicking.
        assert!(!get_toggle(9999));
    }
}
