//! Settings and Advanced tabs: load into the form, track unsaved edits,
//! validate, persist, and apply.
//!
//! Protection on/off, the language, and the Keys tab (per-key windows,
//! mouse filter) apply immediately (they are not "settings to review");
//! everything else is applied by the Save button, and the status line says
//! when there are unsaved changes.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use windows::Win32::{
    Foundation::HWND,
    UI::{Controls::EM_SETLIMITTEXT, WindowsAndMessaging::*},
};

use super::super::{
    ids::*,
    layout::{Page, spec},
    state::current_lang,
    text::{get_text, set_text},
    widgets::{repaint, set_toggle},
};
use super::persist::{LiveFingerprint, PERSISTED};
use crate::{
    config::{self, Settings},
    debounce::MeasureFrom,
    i18n::strings,
};

/// Set while the program itself writes into fields, so the resulting
/// `EN_CHANGE` notifications are not mistaken for user edits.
pub(super) static SUPPRESS_DIRTY: AtomicBool = AtomicBool::new(false);
/// Pages (scope bits) holding edits that Save has not applied.
static DIRTY_PAGES: AtomicU8 = AtomicU8::new(0);
/// Timer ticks left before the "Saved" confirmation disappears.
pub(super) static SAVED_TICKS: AtomicU32 = AtomicU32::new(0);
/// 500 ms ticks the "Saved" confirmation stays visible.
pub(super) const SAVED_VISIBLE_TICKS: u32 = 6;
/// Longer when it also lists values that were changed to fit.
pub(super) const ADJUSTED_VISIBLE_TICKS: u32 = 16;

/// Parse `text` as `u64` clamped to `[min, max]`; unparsable input keeps
/// `fallback` (the live value), so a typo never resets a setting.
pub(super) fn clamp_u64(text: &str, fallback: u64, min: u64, max: u64) -> u64 {
    text.trim()
        .parse::<u64>()
        .map(|n| n.clamp(min, max))
        .unwrap_or(fallback)
}

pub(super) unsafe fn set_field(hwnd: HWND, id: i32, text: &str) {
    unsafe {
        SUPPRESS_DIRTY.store(true, Ordering::Relaxed);
        set_text(hwnd, id, text);
        SUPPRESS_DIRTY.store(false, Ordering::Relaxed);
    }
}

/// Whether using `value` for what was typed changes it (out of range, or not
/// a number at all): the user must be told, not just shown another number.
pub(super) fn was_adjusted(typed: &str, value: u64) -> bool {
    typed.trim().parse::<u64>() != Ok(value)
}

/// Read a numeric edit, normalize the visible text to the clamped value,
/// and return it. A value that had to be changed is added to `adjusted` as
/// "label value".
pub(super) unsafe fn read_bounded_number(
    hwnd: HWND,
    id: i32,
    fallback: u64,
    (min, max): (u64, u64),
    label: &str,
    adjusted: &mut Vec<String>,
) -> u64 {
    unsafe {
        let typed = get_text(hwnd, id);
        let value = clamp_u64(&typed, fallback, min, max);
        if was_adjusted(&typed, value) {
            adjusted.push(format!("{label} {value}"));
        }
        set_field(hwnd, id, &value.to_string());
        value
    }
}

pub(super) unsafe fn select(hwnd: HWND, id: i32, index: usize) {
    unsafe {
        if let Ok(h) = GetDlgItem(Some(hwnd), id) {
            SendMessageW(
                h,
                CB_SETCURSEL,
                Some(windows::Win32::Foundation::WPARAM(index)),
                Some(windows::Win32::Foundation::LPARAM(0)),
            );
        }
    }
}

/// Show `init` in every field (startup, import).
pub(crate) unsafe fn load_into_form(hwnd: HWND, init: &Settings) {
    unsafe {
        load_saved_fields(hwnd, init);
        for id in [
            ID_EDIT_THRESHOLD,
            ID_EDIT_MIN_CHATTER,
            ID_EDIT_LOG_LIMIT,
            ID_EDIT_DEFER,
        ] {
            if let Ok(h) = GetDlgItem(Some(hwnd), id) {
                SendMessageW(
                    h,
                    EM_SETLIMITTEXT,
                    Some(windows::Win32::Foundation::WPARAM(4)),
                    Some(windows::Win32::Foundation::LPARAM(0)),
                );
            }
        }
        // Applied at once (not by Save), so not part of a discard either.
        set_toggle(hwnd, ID_TOGGLE_ENABLE, init.enabled);
        set_toggle(hwnd, ID_TOGGLE_MOUSE, init.filter_mouse);
        set_toggle(hwnd, ID_TOGGLE_WHEEL, init.filter_wheel);
        set_toggle(hwnd, ID_TOGGLE_REPEAT, init.repeat_cap);
        select(hwnd, ID_COMBO_LANG, init.language.combo_index());
        // What is on disk now: the autosave only writes once this moves.
        *PERSISTED.lock().unwrap() = Some(LiveFingerprint {
            total: init.total_presses,
            blocked: init.blocked_presses,
            enabled: init.enabled,
        });
        clear_dirty(hwnd);
        set_text(hwnd, ID_SAVE_STATUS, "");
    }
}

/// The fields the Save button applies (Settings and Advanced tabs), shown
/// as `saved` has them: startup, and throwing away unsaved edits.
unsafe fn load_saved_fields(hwnd: HWND, saved: &Settings) {
    unsafe {
        set_field(hwnd, ID_EDIT_THRESHOLD, &saved.threshold_ms.to_string());
        set_field(hwnd, ID_EDIT_MIN_CHATTER, &saved.min_chatter_ms.to_string());
        set_field(hwnd, ID_EDIT_LOG_LIMIT, &saved.log_limit.to_string());
        set_field(
            hwnd,
            ID_EDIT_SOUND_FILE,
            saved.sound_file.as_deref().unwrap_or(""),
        );
        set_field(hwnd, ID_EDIT_DEFER, &saved.release_defer_ms.to_string());
        set_field(hwnd, ID_EDIT_AUTO_APPS, &saved.auto_disable_apps);
        set_field(hwnd, ID_EDIT_APP_PROFILES, &saved.app_profiles);
        set_field(hwnd, ID_EDIT_HOTKEY_TOGGLE, &saved.hotkey_toggle);
        set_field(hwnd, ID_EDIT_HOTKEY_CLEAN, &saved.hotkey_cleaning);
        set_toggle(hwnd, ID_TOGGLE_SOUND, saved.play_sound);
        set_toggle(hwnd, ID_TOGGLE_AUTOSTART, config::autostart_enabled());
        set_toggle(hwnd, ID_TOGGLE_MINIMIZE, saved.minimize_on_launch);
        set_toggle(hwnd, ID_TOGGLE_CLOSE_TO_TRAY, saved.close_to_tray);
        set_toggle(hwnd, ID_TOGGLE_AUTO_UPDATE, saved.auto_check_update);
        set_toggle(hwnd, ID_TOGGLE_EXCLUDE_INJECTED, saved.exclude_injected);
        set_toggle(hwnd, ID_TOGGLE_RECORD_ALL, saved.record_all_keys);
        set_toggle(
            hwnd,
            ID_TOGGLE_AUTO_FULLSCREEN,
            saved.auto_disable_fullscreen,
        );
        select(
            hwnd,
            ID_COMBO_MEASURE,
            if saved.measure_from == MeasureFrom::Press {
                1
            } else {
                0
            },
        );
    }
}

/// Whether the Settings/Advanced form holds edits that Save has not applied.
pub(crate) fn has_unsaved_changes() -> bool {
    DIRTY_PAGES.load(Ordering::Relaxed) != 0
}

/// Whether `page` itself holds such edits (its tab shows a dot).
pub(crate) fn unsaved_on(page: Page) -> bool {
    DIRTY_PAGES.load(Ordering::Relaxed) & page.bit() != 0
}

/// Everything is saved or thrown away: the dots on the tabs go.
pub(super) unsafe fn clear_dirty(hwnd: HWND) {
    unsafe {
        if DIRTY_PAGES.swap(0, Ordering::Relaxed) != 0 {
            repaint(hwnd, ID_TAB_SETTINGS);
            repaint(hwnd, ID_TAB_ADVANCED);
        }
    }
}

/// Throw away unsaved edits: the form shows the saved values again.
pub(super) unsafe fn discard_changes(hwnd: HWND, saved: &Settings) {
    unsafe {
        load_saved_fields(hwnd, saved);
        clear_dirty(hwnd);
        SAVED_TICKS.store(0, Ordering::Relaxed);
        set_text(hwnd, ID_SAVE_STATUS, "");
    }
}

/// The settings field `id` was changed by the user: say it is not saved
/// yet, here and on the tab of its page.
pub(crate) unsafe fn mark_dirty(hwnd: HWND, id: i32) {
    unsafe {
        if SUPPRESS_DIRTY.load(Ordering::Relaxed) {
            return;
        }
        SAVED_TICKS.store(0, Ordering::Relaxed);
        let page = spec(id).map_or(0, |s| s.scope);
        let before = DIRTY_PAGES.fetch_or(page, Ordering::Relaxed);
        if before == 0 {
            set_text(hwnd, ID_SAVE_STATUS, strings(current_lang()).status_dirty);
        }
        if before & page != page {
            repaint(hwnd, ID_TAB_SETTINGS);
            repaint(hwnd, ID_TAB_ADVANCED);
        }
    }
}

/// Timer tick: let the "Saved" confirmation fade out.
pub(crate) unsafe fn tick(hwnd: HWND) {
    unsafe {
        let left = SAVED_TICKS.load(Ordering::Relaxed);
        if left == 0 {
            return;
        }
        SAVED_TICKS.store(left - 1, Ordering::Relaxed);
        if left == 1 && !has_unsaved_changes() {
            set_text(hwnd, ID_SAVE_STATUS, "");
        }
    }
}

/// Retranslate the status line after a language switch.
pub(crate) unsafe fn refresh_status(hwnd: HWND) {
    unsafe {
        let s = strings(current_lang());
        let text = if has_unsaved_changes() {
            s.status_dirty
        } else if SAVED_TICKS.load(Ordering::Relaxed) > 0 {
            s.status_saved
        } else {
            ""
        };
        set_text(hwnd, ID_SAVE_STATUS, text);
    }
}
