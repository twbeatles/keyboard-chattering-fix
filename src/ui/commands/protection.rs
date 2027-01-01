//! Protection and timed-pause commands.
//!
//! Single Responsibility: turning protection on/off and pausing it for a
//! set time. The tick that ends the pause lives here so the timing policy
//! (`clock_after`) stays with its callers.

use std::time::{Duration, Instant};

use windows::Win32::{Foundation::HWND, System::SystemInformation::GetLocalTime};

use crate::{
    app::state::SHARED,
    i18n::strings,
    ui::{foreground, state::current_lang, stats::update_stats, tray},
};

/// Turn protection on/off immediately; the tick syncs pill, toggle, tray.
/// Either choice ends a pause for a set time: the user decided.
pub(crate) unsafe fn set_protection(hwnd: HWND, on: bool) {
    unsafe {
        if let Some(g) = SHARED.get() {
            g.lock().unwrap().enabled = on;
        }
        if foreground::timed_pause_active() {
            foreground::set_timed_pause(None);
            foreground::tick(hwnd);
            crate::ui::stats::invalidate();
        }
        update_stats(hwnd);
    }
}

pub(crate) fn protection_on() -> bool {
    SHARED.get().is_none_or(|g| g.lock().unwrap().enabled)
}

/// Local `HH:MM` that is `minutes` after `now_minute_of_day` (wraps at
/// midnight): when a pause for a set time ends.
pub(crate) fn clock_after(now_minute_of_day: u32, minutes: u32) -> String {
    let t = (now_minute_of_day + minutes) % (24 * 60);
    format!("{:02}:{:02}", t / 60, t % 60)
}

/// Pause protection for `minutes` (tray and Tools menus). Protection is on
/// again afterwards, even if it was off before: that is what "pause" means.
/// Not saved: a restart during the pause starts protected.
pub(crate) unsafe fn pause_for(hwnd: HWND, minutes: u32) {
    unsafe {
        let now = GetLocalTime();
        let ends = clock_after(u32::from(now.wHour) * 60 + u32::from(now.wMinute), minutes);
        let until = Instant::now() + Duration::from_secs(u64::from(minutes) * 60);
        if let Some(g) = SHARED.get() {
            g.lock().unwrap().enabled = true;
        }
        foreground::set_timed_pause(Some((until, ends)));
        // Release delay: the hook stops judging events while paused, so a
        // held-back release must not be sent after a press that passed.
        crate::input::hook::flush_deferred_releases();
        foreground::tick(hwnd);
        crate::ui::stats::invalidate();
        update_stats(hwnd);
    }
}

/// Timer tick: end a pause for a set time once it has run out.
pub(crate) unsafe fn pause_tick(hwnd: HWND) {
    unsafe {
        if foreground::end_expired_pause(Instant::now()) {
            foreground::tick(hwnd);
            crate::ui::stats::invalidate();
            update_stats(hwnd);
            tray::balloon(hwnd, strings(current_lang()).pause_ended);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_end_is_shown_as_a_local_clock_time() {
        assert_eq!(clock_after(14 * 60 + 5, 15), "14:20");
        assert_eq!(clock_after(23 * 60 + 50, 60), "00:50");
        assert_eq!(clock_after(0, 0), "00:00");
    }
}
