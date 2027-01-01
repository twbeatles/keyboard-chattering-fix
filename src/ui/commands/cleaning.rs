//! Cleaning-mode commands (input freeze with countdown).
//!
//! Single Responsibility: entering/exiting cleaning mode, its countdown
//! text, and its expiry policy. Pure time math stays unit-tested here.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use windows::Win32::Foundation::HWND;

use super::window;
use crate::{
    app::state::SHARED,
    i18n::{fill, strings},
    ui::{
        ids::ID_CLEAN_REMAIN,
        state::{SAVED, current_lang},
        stats::update_stats,
        text, tray,
    },
};

/// When cleaning mode was turned on from the UI (for its time limit).
static CLEANING_SINCE: Mutex<Option<Instant>> = Mutex::new(None);

pub(crate) unsafe fn set_cleaning(hwnd: HWND, on: bool) {
    unsafe {
        if let Some(g) = SHARED.get() {
            g.lock().unwrap().debouncer.cleaning_mode = on;
        }
        if on {
            // Held-back releases go out now, before input freezes: cleaning must
            // not start with keys that look stuck down (ISSUE-002).
            crate::input::hook::flush_deferred_releases();
        }
        *CLEANING_SINCE.lock().unwrap() = on.then(Instant::now);
        if on {
            window::show_window(hwnd);
        }
        show_cleaning_remaining(hwnd, on.then_some(Duration::ZERO));
        update_stats(hwnd);
    }
}

/// Time left in cleaning mode as `m:ss` (seconds rounded up, so it never
/// reads `0:00` while input is still blocked); `None` without a limit.
pub(crate) fn cleaning_remaining(elapsed: Duration, limit_min: u64) -> Option<String> {
    if limit_min == 0 {
        return None;
    }
    let left = Duration::from_secs(limit_min * 60).saturating_sub(elapsed);
    let secs = left.as_millis().div_ceil(1000) as u64;
    Some(format!("{}:{:02}", secs / 60, secs % 60))
}

/// Whether cleaning mode has run out of time (`limit_min` 0 = never).
pub(crate) fn cleaning_expired(elapsed: Duration, limit_min: u64) -> bool {
    limit_min > 0 && elapsed >= Duration::from_secs(limit_min * 60)
}

/// Last text of the cleaning countdown, so the 500 ms tick only touches the
/// control when the shown second changes.
static CLEANING_REMAIN_SHOWN: Mutex<String> = Mutex::new(String::new());

/// Show how long cleaning mode still runs (`elapsed` `None` = not cleaning).
unsafe fn show_cleaning_remaining(hwnd: HWND, elapsed: Option<Duration>) {
    unsafe {
        let limit = SAVED
            .get()
            .map_or(5, |s| s.lock().unwrap().cleaning_timeout_min);
        let text = elapsed
            .and_then(|e| cleaning_remaining(e, limit))
            .map(|left| fill(strings(current_lang()).clean_remaining_fmt, &[&left]))
            .unwrap_or_default();
        let mut shown = CLEANING_REMAIN_SHOWN.lock().unwrap();
        if *shown != text {
            text::set_text(hwnd, ID_CLEAN_REMAIN, &text);
            *shown = text;
        }
    }
}

/// Timer tick: end cleaning mode after its time limit, so a forgotten
/// cleaning session never leaves the keyboard dead.
pub(crate) unsafe fn cleaning_tick(hwnd: HWND) {
    unsafe {
        let since = *CLEANING_SINCE.lock().unwrap();
        let Some(since) = since else {
            return;
        };
        let active = SHARED
            .get()
            .is_some_and(|g| g.lock().unwrap().debouncer.cleaning_mode);
        if !active {
            // Ended with Enter or the button.
            *CLEANING_SINCE.lock().unwrap() = None;
            show_cleaning_remaining(hwnd, None);
            return;
        }
        let limit = SAVED
            .get()
            .map_or(5, |s| s.lock().unwrap().cleaning_timeout_min);
        if cleaning_expired(since.elapsed(), limit) {
            set_cleaning(hwnd, false);
            tray::balloon(hwnd, strings(current_lang()).cleaning_auto_ended);
        } else {
            show_cleaning_remaining(hwnd, Some(since.elapsed()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaning_countdown_rounds_up_and_needs_a_limit() {
        assert_eq!(
            cleaning_remaining(Duration::ZERO, 5).as_deref(),
            Some("5:00")
        );
        assert_eq!(
            cleaning_remaining(Duration::from_millis(1), 5).as_deref(),
            Some("5:00")
        );
        assert_eq!(
            cleaning_remaining(Duration::from_secs(61), 5).as_deref(),
            Some("3:59")
        );
        assert_eq!(
            cleaning_remaining(Duration::from_millis(299_500), 5).as_deref(),
            Some("0:01")
        );
        assert_eq!(
            cleaning_remaining(Duration::from_secs(900), 5).as_deref(),
            Some("0:00")
        );
        assert_eq!(cleaning_remaining(Duration::ZERO, 0), None);
    }

    #[test]
    fn cleaning_limit_counts_minutes_and_zero_disables_it() {
        assert!(!cleaning_expired(Duration::from_secs(299), 5));
        assert!(cleaning_expired(Duration::from_secs(300), 5));
        assert!(!cleaning_expired(Duration::from_secs(86_400), 0));
    }
}
