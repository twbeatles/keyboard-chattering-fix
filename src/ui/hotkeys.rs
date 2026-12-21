//! Global hotkeys: toggle protection and start cleaning mode from anywhere.
//!
//! The settings keep the text the user typed (`Ctrl+Alt+F12`); parsing is
//! pure and unit-tested, registration happens on the UI thread at startup
//! and after every save. `WM_HOTKEY` lands in `commands::run`.
//!
//! The two hotkey fields record a key combination as it is pressed
//! ([`capture`], [`install_capture`]) instead of asking the user to spell
//! it: typing `Ctrl+Alt+P` by hand was the main source of "hotkey not
//! recognized" errors.

use std::sync::Mutex;

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Controls::EM_SETSEL,
            Input::KeyboardAndMouse::{
                GetKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
                MOD_WIN, RegisterHotKey, UnregisterHotKey, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
                VK_SHIFT,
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

use super::{
    ids::{HOTKEY_CLEANING, HOTKEY_TOGGLE, ID_EDIT_HOTKEY_CLEAN, ID_EDIT_HOTKEY_TOGGLE},
    keys::vk_name,
    state::current_lang,
};
use crate::i18n::{fill, strings};

/// A parsed hotkey: `RegisterHotKey` modifiers, key, and display text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Hotkey {
    pub mods: u32,
    pub vk: u8,
    pub label: String,
}

/// Keys that may stand alone (rarely typed): F13–F24, Pause, Scroll Lock.
fn usable_without_modifier(vk: u8) -> bool {
    matches!(vk, 0x7C..=0x87 | 0x13 | 0x91)
}

/// Modifier keys themselves, and mouse buttons, are never the hotkey key.
fn is_plain_key(vk: u8) -> bool {
    !matches!(
        vk,
        0x01..=0x06 | 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5 | 0xE5 | 0xE7
    )
}

/// Parse `Ctrl+Alt+F12` (any case, spaces allowed). `Ok(None)` for an
/// empty text (no hotkey), `Err(())` when it is not a usable hotkey.
pub(crate) fn parse_hotkey(text: &str) -> Result<Option<Hotkey>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let mut mods = 0u32;
    let mut key: Option<u8> = None;
    for token in text.split('+').map(str::trim) {
        let lower = token.to_ascii_lowercase();
        let bit = match lower.as_str() {
            "ctrl" | "control" => MOD_CONTROL.0,
            "alt" => MOD_ALT.0,
            "shift" => MOD_SHIFT.0,
            "win" | "windows" => MOD_WIN.0,
            "" => return Err(()),
            _ => {
                if key.is_some() {
                    return Err(());
                }
                let vk = (0x07..=0xFEu8)
                    .filter(|&vk| is_plain_key(vk))
                    .find(|&vk| vk_name(vk).eq_ignore_ascii_case(token))
                    .ok_or(())?;
                key = Some(vk);
                continue;
            }
        };
        if mods & bit != 0 {
            return Err(());
        }
        mods |= bit;
    }
    let vk = key.ok_or(())?;
    if mods == 0 && !usable_without_modifier(vk) {
        return Err(());
    }
    let mut parts: Vec<String> = [
        (MOD_CONTROL.0, "Ctrl"),
        (MOD_ALT.0, "Alt"),
        (MOD_SHIFT.0, "Shift"),
        (MOD_WIN.0, "Win"),
    ]
    .iter()
    .filter(|(bit, _)| mods & bit != 0)
    .map(|(_, name)| name.to_string())
    .collect();
    parts.push(vk_name(vk));
    Ok(Some(Hotkey {
        mods,
        vk,
        label: parts.join("+"),
    }))
}

/// What a key press in a hotkey field does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Capture {
    /// Not ours: dialog navigation (Tab), Enter = Save, Esc, Alt+F4.
    Pass,
    /// Backspace or Delete alone: no hotkey.
    Clear,
    /// A usable combination: show this text.
    Set(String),
    /// A modifier on its own so far, or a key that needs a modifier.
    Ignore,
}

/// Decide what pressing `vk` with `mods` (`MOD_*` bits) means in a hotkey
/// field. Pure, so the rules are unit-tested; the text written is always
/// one [`parse_hotkey`] accepts.
pub(crate) fn capture(mods: u32, vk: u8) -> Capture {
    match (vk, mods) {
        (0x09, m) if m & !MOD_SHIFT.0 == 0 => Capture::Pass, // Tab, Shift+Tab
        (0x0D | 0x1B, 0) => Capture::Pass,                   // Enter, Esc
        (0x73, m) if m == MOD_ALT.0 => Capture::Pass,        // Alt+F4
        (0x08 | 0x2E, 0) => Capture::Clear,                  // Backspace, Delete
        (vk, _) if !is_plain_key(vk) => Capture::Ignore,
        (vk, mods) => {
            let text = [
                (MOD_CONTROL.0, "Ctrl"),
                (MOD_ALT.0, "Alt"),
                (MOD_SHIFT.0, "Shift"),
                (MOD_WIN.0, "Win"),
            ]
            .iter()
            .filter(|(bit, _)| mods & bit != 0)
            .map(|(_, name)| name.to_string())
            .chain(std::iter::once(vk_name(vk)))
            .collect::<Vec<_>>()
            .join("+");
            match parse_hotkey(&text) {
                Ok(Some(hk)) if hk.vk == vk => Capture::Set(hk.label),
                _ => Capture::Ignore,
            }
        }
    }
}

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

/// Labels of the registered hotkeys, for the menus: (toggle, cleaning).
static ACTIVE: Mutex<(Option<String>, Option<String>)> = Mutex::new((None, None));

pub(crate) fn toggle_label() -> Option<String> {
    ACTIVE.lock().unwrap().0.clone()
}

pub(crate) fn cleaning_label() -> Option<String> {
    ACTIVE.lock().unwrap().1.clone()
}

/// (Re)register both hotkeys. Returns user-facing problems, one per
/// hotkey that is invalid or taken by another program.
pub(crate) unsafe fn apply(hwnd: HWND, toggle: &str, cleaning: &str) -> Vec<String> {
    unsafe {
        let s = strings(current_lang());
        let mut problems = Vec::new();
        let mut labels = (None, None);
        for (id, text) in [(HOTKEY_TOGGLE, toggle), (HOTKEY_CLEANING, cleaning)] {
            let _ = UnregisterHotKey(Some(hwnd), id);
            match parse_hotkey(text) {
                Ok(None) => {}
                Err(()) => problems.push(fill(s.hotkey_invalid_fmt, &[text.trim()])),
                Ok(Some(hk)) => {
                    let mods = HOT_KEY_MODIFIERS(hk.mods | MOD_NOREPEAT.0);
                    if RegisterHotKey(Some(hwnd), id, mods, u32::from(hk.vk)).is_ok() {
                        if id == HOTKEY_TOGGLE {
                            labels.0 = Some(hk.label);
                        } else {
                            labels.1 = Some(hk.label);
                        }
                    } else {
                        problems.push(fill(s.hotkey_taken_fmt, &[&hk.label]));
                    }
                }
            }
        }
        *ACTIVE.lock().unwrap() = labels;
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_and_key_parse_in_any_order_and_case() {
        let hk = parse_hotkey(" alt + CTRL+f12 ").unwrap().unwrap();
        assert_eq!(hk.mods, MOD_CONTROL.0 | MOD_ALT.0);
        assert_eq!(hk.vk, 0x7B);
        assert_eq!(hk.label, "Ctrl+Alt+F12");
        let hk = parse_hotkey("Win+Shift+Space").unwrap().unwrap();
        assert_eq!((hk.vk, hk.label.as_str()), (0x20, "Shift+Win+Space"));
        assert_eq!(parse_hotkey("Ctrl+Alt+PageDown").unwrap().unwrap().vk, 0x22);
    }

    #[test]
    fn empty_text_means_no_hotkey() {
        assert_eq!(parse_hotkey(""), Ok(None));
        assert_eq!(parse_hotkey("   "), Ok(None));
    }

    #[test]
    fn plain_typing_keys_need_a_modifier() {
        assert_eq!(parse_hotkey("A"), Err(()));
        assert_eq!(parse_hotkey("Space"), Err(()));
        // Keys nobody types by accident may stand alone.
        assert_eq!(parse_hotkey("F13").unwrap().unwrap().mods, 0);
        assert_eq!(parse_hotkey("Pause").unwrap().unwrap().vk, 0x13);
    }

    #[test]
    fn pressed_combinations_become_parseable_text() {
        let set = |mods, vk| match capture(mods, vk) {
            Capture::Set(text) => text,
            other => panic!("{other:?}"),
        };
        assert_eq!(set(MOD_CONTROL.0 | MOD_ALT.0, 0x50), "Ctrl+Alt+P");
        assert_eq!(set(MOD_SHIFT.0 | MOD_WIN.0, 0x7B), "Shift+Win+F12");
        assert_eq!(set(0, 0x7C), "F13");
        assert_eq!(set(MOD_CONTROL.0, 0x22), "Ctrl+PageDown");
        // Every captured text parses back to the same key.
        for vk in [0x41u8, 0x30, 0x20, 0x70, 0x87, 0x2D, 0x24] {
            let text = set(MOD_CONTROL.0 | MOD_SHIFT.0, vk);
            assert_eq!(parse_hotkey(&text).unwrap().unwrap().vk, vk, "{text}");
        }
    }

    #[test]
    fn navigation_keys_pass_and_clearing_keys_clear() {
        assert_eq!(capture(0, 0x09), Capture::Pass);
        assert_eq!(capture(MOD_SHIFT.0, 0x09), Capture::Pass);
        assert_eq!(capture(0, 0x0D), Capture::Pass);
        assert_eq!(capture(0, 0x1B), Capture::Pass);
        assert_eq!(capture(MOD_ALT.0, 0x73), Capture::Pass);
        assert_eq!(capture(0, 0x08), Capture::Clear);
        assert_eq!(capture(0, 0x2E), Capture::Clear);
        // With a modifier they are ordinary hotkey keys.
        assert_eq!(
            capture(MOD_CONTROL.0, 0x2E),
            Capture::Set("Ctrl+Delete".into())
        );
        assert!(matches!(capture(MOD_CONTROL.0, 0x09), Capture::Set(_)));
    }

    #[test]
    fn modifiers_alone_and_plain_typing_keys_are_ignored() {
        for vk in [0x10u8, 0x11, 0x12, 0x5B, 0xA0, 0xA3] {
            assert_eq!(capture(MOD_CONTROL.0, vk), Capture::Ignore, "{vk:#x}");
        }
        assert_eq!(capture(0, 0x41), Capture::Ignore);
        assert_eq!(capture(0, 0x20), Capture::Ignore);
    }

    #[test]
    fn malformed_hotkeys_are_rejected() {
        for bad in [
            "Ctrl+",
            "Ctrl+Alt",
            "Ctrl+A+B",
            "Ctrl+Ctrl+A",
            "Ctrl+Nope",
            "Ctrl+Shift",
            "Ctrl+LShift",
            "Ctrl+Mouse Left",
        ] {
            assert_eq!(parse_hotkey(bad), Err(()), "{bad}");
        }
    }
}
