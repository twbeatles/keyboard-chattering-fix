//! Foreground check on the 500 ms timer: pause protection while a listed or
//! full-screen app is in front (games, anti-cheat), or for a set time
//! (tray menu), and notice windows that run as administrator, whose input a
//! non-elevated hook cannot see.
//!
//! The process name and elevation are looked up only when the foreground
//! window changes; the hook reads a single `suspended` flag.
//!
//! SOLID split (Single Responsibility + Interface Segregation):
//!
//! - [`rules`] — pure parsing/validation/pause policy, fully unit-tested.
//! - [`state`] — UI-thread-owned configuration, cache, status, timed pause.
//! - [`probe`] — Win32 foreground/elevation/full-screen lookup.
//!
//! This module only orchestrates one timer tick (Dependency Inversion: it
//! depends on the three focused submodules, not on Win32 details inline).

pub(crate) mod probe;
pub(crate) mod rules;
pub(crate) mod state;

pub(crate) use probe::self_elevated;
#[allow(unused_imports)]
pub(crate) use rules::AppRuleIssue;
pub(crate) use rules::{Pause, format_app_rule_issues, validate_app_rules};
pub(crate) use state::{
    app_problems_worth_showing, configure, configured_app_texts, end_expired_pause,
    set_timed_pause, status, timed_pause_active,
};

use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::GetWindowThreadProcessId};

use crate::app::state::SHARED;

use self::{
    probe::{describe_process, foreground_window, is_fullscreen},
    state::{CACHE, CONFIG, Cache, STATUS, TIMED},
};

/// Timer tick. `own` is the main window (never paused for itself).
/// Returns whether the status changed.
pub(crate) unsafe fn tick(own: HWND) -> bool {
    unsafe {
        let fg = foreground_window();
        let (apps, profiles, pause_fullscreen) = {
            let c = CONFIG.lock().unwrap();
            (c.apps.clone(), c.profiles.clone(), c.fullscreen)
        };
        let timed = TIMED.lock().unwrap().as_ref().map(|(_, at)| at.clone());
        // Block window for the front app, if it has its own profile
        // (`None` = global window). Updated even when the pause reason did
        // not change: switching between two unlisted profiled apps leaves
        // the pause state alone but must still swap the threshold.
        let mut want_app: Option<u64> = None;
        let mut next = if fg.is_invalid() || fg == own {
            (None, false)
        } else {
            let (exe, elevated) = {
                let mut cache = CACHE.lock().unwrap();
                if cache.hwnd != fg.0 as isize {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(fg, Some(&mut pid));
                    let (exe, elevated) = describe_process(pid);
                    *cache = Cache {
                        hwnd: fg.0 as isize,
                        exe,
                        elevated,
                    };
                }
                (cache.exe.clone(), cache.elevated)
            };
            want_app = rules::active_profile(&profiles, &exe);
            let listed = rules::app_listed(&apps, &exe);
            let fullscreen = pause_fullscreen && !listed && is_fullscreen(fg);
            let reason = rules::pause_reason(listed, fullscreen, pause_fullscreen, &exe);
            (reason, elevated && !self_elevated())
        };
        next.0 = rules::with_timed_pause(timed, next.0);
        let changed = {
            let mut st = STATUS.lock().unwrap();
            let changed = *st != next;
            *st = next.clone();
            changed
        };
        if let Some(shared) = SHARED.get() {
            let mut g = shared.lock().unwrap();
            if changed {
                g.suspended = next.0.is_some();
            }
            if g.debouncer.app_threshold_ms() != want_app {
                g.debouncer.set_app_threshold(want_app);
            }
        }
        changed
    }
}
