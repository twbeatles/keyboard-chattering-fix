//! Trend-watch commands (per-key block surge balloons).
//!
//! Single Responsibility: throttling the trend check and warning once per
//! key per day when its blocked count jumps. Pure throttle math is tested.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

use windows::Win32::Foundation::HWND;

use crate::{
    i18n::{fill, strings},
    ui::{keys, settings_form::persist_live, state::SAVED, state::current_lang, tray},
};

/// Trend watches run at most this often (the day history only changes on
/// save, so checking every tick would be pure overhead).
const TREND_CHECK_EVERY: Duration = Duration::from_secs(300);
/// Last trend check (UI thread only).
static LAST_TREND_CHECK: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether a trend check is due: the first tick runs at once (a switch
/// that already went bad is worth knowing about right away), later ticks
/// at most every few minutes.
pub(crate) fn trend_check_due(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.duration_since(at) >= TREND_CHECK_EVERY)
}

/// Timer tick: warn once per key per day when its blocked count jumped
/// (see `recommend::worst_keys`). At most three keys per balloon; the rest
/// surface on later ticks.
pub(crate) unsafe fn trends_tick(hwnd: HWND) {
    unsafe {
        {
            let mut last = LAST_TREND_CHECK.lock().unwrap();
            if !trend_check_due(*last, Instant::now()) {
                return;
            }
            *last = Some(Instant::now());
        }
        let Some(saved) = SAVED.get() else {
            return;
        };
        let today = crate::config::today_yyyymmdd();
        let unalerted: Vec<(u8, u64, u64, f64, f64)> = {
            let saved = saved.lock().unwrap();
            crate::recommend::worst_keys(&saved.day_history, today, usize::MAX)
                .into_iter()
                .filter(|(vk, _, _, _, _)| {
                    !saved
                        .alerted
                        .iter()
                        .any(|(d, vks)| *d == today && vks.contains(vk))
                })
                .take(3)
                .collect()
        };
        if unalerted.is_empty() {
            return;
        }
        let s = strings(current_lang());
        let lines: Vec<String> = unalerted
            .iter()
            .map(|(vk, recent, prev, recent_rate, prev_rate)| {
                fill(
                    s.trend_key_fmt,
                    &[
                        &keys::vk_name(*vk),
                        &recent.to_string(),
                        &prev.to_string(),
                        &format!("{recent_rate:.1}"),
                        &format!("{prev_rate:.1}"),
                    ],
                )
            })
            .collect();
        let text = fill(
            s.trend_alert_fmt,
            &[&unalerted.len().to_string(), &lines.join("\n")],
        );
        tray::balloon(hwnd, &text);
        if let Some(saved) = SAVED.get() {
            let mut saved = saved.lock().unwrap();
            let vks: Vec<u8> = unalerted.iter().map(|(vk, _, _, _, _)| *vk).collect();
            match saved.alerted.iter_mut().find(|(d, _)| *d == today) {
                Some((_, list)) => {
                    list.extend(vks.iter().copied());
                    list.sort_unstable();
                    list.dedup();
                }
                None => saved.alerted.push((today, vks)),
            }
        }
        persist_live();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trend_check_runs_once_then_at_most_every_five_minutes() {
        let now = Instant::now();
        assert!(trend_check_due(None, now));
        assert!(!trend_check_due(Some(now), now));
        assert!(!trend_check_due(Some(now), now + Duration::from_secs(299)));
        assert!(trend_check_due(Some(now), now + Duration::from_secs(300)));
    }
}
