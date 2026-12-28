//! Control text helpers and full-window retranslation.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Gdi::InvalidateRect,
        UI::WindowsAndMessaging::*,
    },
    core::PCWSTR,
};

use super::{
    acc, cue, flash, history,
    ids::*,
    keys_page,
    layout::{SPECS, spec},
    menu,
    state::current_lang,
    stats, tooltip, tray,
};
use crate::{
    config,
    i18n::{Language, fill, strings},
};

pub(crate) fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) unsafe fn set_text(parent: HWND, id: i32, s: &str) {
    unsafe {
        if let Ok(h) = GetDlgItem(Some(parent), id) {
            let v = to_wide(s);
            let _ = SetWindowTextW(h, PCWSTR(v.as_ptr()));
            // `SS_OWNERDRAW` text is not repainted by every path.
            if spec(id).is_some_and(|s| s.kind.is_wrapped()) {
                let _ = InvalidateRect(Some(h), None, false);
            }
        }
    }
}

/// Current text of a child control, trimmed.
pub(crate) fn get_text(parent: HWND, id: i32) -> String {
    unsafe {
        if let Ok(h) = GetDlgItem(Some(parent), id) {
            let mut buf = [0u16; 1024];
            let len = GetWindowTextW(h, &mut buf) as usize;
            return String::from_utf16_lossy(&buf[..len.min(buf.len())])
                .trim()
                .to_string();
        }
    }
    String::new()
}

/// Replace a combo box's items and select `sel` (clamped to the list).
pub(crate) unsafe fn fill_combo(parent: HWND, id: i32, items: &[&str], sel: usize) {
    unsafe {
        let Ok(combo) = GetDlgItem(Some(parent), id) else {
            return;
        };
        let _ = SendMessageW(combo, CB_RESETCONTENT, Some(WPARAM(0)), Some(LPARAM(0)));
        for item in items {
            let v = to_wide(item);
            SendMessageW(
                combo,
                CB_ADDSTRING,
                Some(WPARAM(0)),
                Some(LPARAM(v.as_ptr() as isize)),
            );
        }
        let sel = sel.min(items.len().saturating_sub(1));
        SendMessageW(combo, CB_SETCURSEL, Some(WPARAM(sel)), Some(LPARAM(0)));
    }
}

/// Selected index of a combo box (0 when nothing is selected).
pub(crate) unsafe fn combo_sel(parent: HWND, id: i32) -> usize {
    unsafe {
        GetDlgItem(Some(parent), id)
            .map(|h| SendMessageW(h, CB_GETCURSEL, Some(WPARAM(0)), Some(LPARAM(0))).0)
            .ok()
            .filter(|&i| i >= 0)
            .map_or(0, |i| i as usize)
    }
}

/// Footer text depends on the close-to-tray choice.
pub(crate) unsafe fn refresh_footer(hwnd: HWND, close_to_tray: bool) {
    unsafe {
        let s = strings(current_lang());
        let template = if close_to_tray {
            s.footer_tray
        } else {
            s.footer_exit
        };
        set_text(hwnd, ID_FOOTER, &fill(template, &[config::VERSION]));
    }
}

/// Re-apply every visible string for the active language.
pub(crate) unsafe fn apply_language(hwnd: HWND) {
    unsafe {
        flash::forget_all();
        let s = strings(current_lang());
        let caption = to_wide("Keyboard Chatter Fix");
        let _ = SetWindowTextW(hwnd, PCWSTR(caption.as_ptr()));

        for spec in SPECS {
            if let Some(text) = spec.text {
                set_text(hwnd, spec.id, text(s));
            }
        }

        let measure = combo_sel(hwnd, ID_COMBO_MEASURE);
        fill_combo(hwnd, ID_COMBO_MEASURE, s.measure_options, measure);
        let lang = combo_sel(hwnd, ID_COMBO_LANG);
        // "Automatic" first, then every shipped language in its own name.
        let mut options: Vec<&str> = vec![s.language_auto];
        options.extend(Language::ALL.iter().map(|l| l.native_name()));
        fill_combo(hwnd, ID_COMBO_LANG, &options, lang);
        cue::set(hwnd, ID_EDIT_SOUND_FILE, s.sound_file_cue);
        cue::set(hwnd, ID_EDIT_AUTO_APPS, s.auto_apps_cue);
        cue::set(hwnd, ID_EDIT_APP_PROFILES, s.auto_profiles_cue);
        cue::set(hwnd, ID_EDIT_HOTKEY_TOGGLE, s.hotkey_toggle_cue);
        cue::set(hwnd, ID_EDIT_HOTKEY_CLEAN, s.hotkey_clean_cue);

        let close_to_tray = super::state::SAVED
            .get()
            .map(|g| g.lock().unwrap().close_to_tray)
            .unwrap_or(true);
        refresh_footer(hwnd, close_to_tray);

        acc::apply_language(hwnd);
        tooltip::apply_language(hwnd);
        menu::install(hwnd);
        history::apply_language(hwnd);
        keys_page::apply_language(hwnd);
        stats::invalidate();
        stats::update_stats(hwnd);
        tray::refresh_tip(hwnd);
    }
}
