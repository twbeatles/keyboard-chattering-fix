//! Hotkey registration with the OS.
//!
//! Single Responsibility: (re)register the two global hotkeys on the UI
//! thread and report user-facing problems. Parsing lives in
//! [`super::parse`].

use std::sync::Mutex;

use windows::Win32::{
    Foundation::HWND,
    UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    },
};

use super::parse::parse_hotkey;
use crate::{
    i18n::{fill, strings},
    ui::{
        ids::{HOTKEY_CLEANING, HOTKEY_TOGGLE},
        state::current_lang,
    },
};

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
