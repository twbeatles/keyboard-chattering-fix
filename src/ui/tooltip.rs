//! Tooltips: the status pill (it does not look like a button at rest) and
//! the accepted range of every number field.

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::{Controls::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, PWSTR, w},
};

use super::{ids::*, layout::sc, paint::theme_is_dark, state::current_lang, text::to_wide};
use crate::{
    debounce::{LOG_LIMIT_MAX, LOG_LIMIT_MIN, RELEASE_DEFER_MAX_MS},
    i18n::{Strings, fill, strings},
};

static TIP: AtomicIsize = AtomicIsize::new(0);

fn tip() -> Option<HWND> {
    let h = TIP.load(Ordering::Relaxed);
    (h != 0).then_some(HWND(h as *mut _))
}

/// Number fields and the range each one accepts (the same limits Save and
/// Apply enforce).
const RANGES: &[(i32, u64, u64)] = &[
    (ID_EDIT_THRESHOLD, 1, 1000),
    (ID_EDIT_MIN_CHATTER, 0, 1000),
    (
        ID_EDIT_LOG_LIMIT,
        LOG_LIMIT_MIN as u64,
        LOG_LIMIT_MAX as u64,
    ),
    (ID_EDIT_DEFER, 0, RELEASE_DEFER_MAX_MS),
    (ID_KEYS_EDIT, 0, 1000),
    (ID_MOUSE_MS_EDIT, 1, 1000),
    (ID_REPEAT_EDIT, 1, 1000),
];

/// Controls that have a tooltip.
fn tools() -> impl Iterator<Item = i32> {
    std::iter::once(ID_PILL).chain(RANGES.iter().map(|&(id, ..)| id))
}

fn tip_text(s: &Strings, id: i32) -> String {
    match RANGES.iter().find(|&&(range_id, ..)| range_id == id) {
        Some(&(_, min, max)) => fill(s.value_range_fmt, &[&min.to_string(), &max.to_string()]),
        None => s.pill_tip.to_string(),
    }
}

unsafe fn send_tool(tip: HWND, parent: HWND, id: i32, msg: u32) {
    unsafe {
        let Ok(control) = GetDlgItem(Some(parent), id) else {
            return;
        };
        let mut text = to_wide(&tip_text(strings(current_lang()), id));
        let tool = TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_IDISHWND | TTF_SUBCLASS,
            hwnd: parent,
            uId: control.0 as usize,
            lpszText: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        };
        SendMessageW(
            tip,
            msg,
            Some(WPARAM(0)),
            Some(LPARAM(&tool as *const _ as isize)),
        );
    }
}

pub(crate) unsafe fn install(parent: HWND) {
    unsafe {
        let Ok(tip) = CreateWindowExW(
            WS_EX_TOPMOST,
            w!("tooltips_class32"),
            PCWSTR::null(),
            WINDOW_STYLE(WS_POPUP.0 | TTS_ALWAYSTIP | TTS_NOPREFIX),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            Some(parent),
            None,
            None,
            None,
        ) else {
            return;
        };
        TIP.store(tip.0 as isize, Ordering::Relaxed);
        // A width limit is what makes the text wrap.
        SendMessageW(
            tip,
            TTM_SETMAXTIPWIDTH,
            Some(WPARAM(0)),
            Some(LPARAM(sc(280) as isize)),
        );
        for id in tools() {
            send_tool(tip, parent, id, TTM_ADDTOOLW);
        }
        apply_theme();
    }
}

pub(crate) unsafe fn apply_language(parent: HWND) {
    unsafe {
        if let Some(tip) = tip() {
            for id in tools() {
                send_tool(tip, parent, id, TTM_UPDATETIPTEXTW);
            }
        }
    }
}

pub(crate) unsafe fn apply_theme() {
    unsafe {
        if let Some(tip) = tip() {
            let _ = if theme_is_dark() {
                SetWindowTheme(tip, w!("DarkMode_Explorer"), PCWSTR::null())
            } else {
                SetWindowTheme(tip, PCWSTR::null(), PCWSTR::null())
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[test]
    fn number_fields_name_their_range_and_the_pill_keeps_its_own_tip() {
        for &lang in Language::ALL {
            let s = strings(lang);
            assert_eq!(tip_text(s, ID_PILL), s.pill_tip);
            for &(id, min, max) in RANGES {
                let text = tip_text(s, id);
                assert!(min < max, "{id}");
                assert!(text.contains(&min.to_string()), "{text}");
                assert!(text.contains(&max.to_string()), "{text}");
            }
        }
    }
}
