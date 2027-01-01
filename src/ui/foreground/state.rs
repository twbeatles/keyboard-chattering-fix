//! Foreground pause state (UI thread).
//!
//! Single Responsibility: owning the configured app lists, the cached
//! foreground window, the current pause status, and the timed pause.
//! No Win32 process lookup here ([`super::probe`]) and no pure parsing
//! ([`super::rules`]).

use std::{sync::Mutex, time::Instant};

use super::rules::{AppRuleIssue, Pause, parse_app_list, parse_app_profiles};

pub(super) struct Config {
    pub(super) apps: Vec<String>,
    pub(super) profiles: Vec<(String, u64)>,
    pub(super) fullscreen: bool,
    /// Raw field texts as last configured, so the save dialog only reports
    /// app-rule problems when the user actually changed these fields
    /// (ISSUE-002): re-showing the same warning on every save trains users
    /// to dismiss it.
    pub(super) apps_raw: String,
    pub(super) profiles_raw: String,
}

pub(super) struct Cache {
    pub(super) hwnd: isize,
    pub(super) exe: String,
    pub(super) elevated: bool,
}

pub(super) static CONFIG: Mutex<Config> = Mutex::new(Config {
    apps: Vec::new(),
    profiles: Vec::new(),
    fullscreen: false,
    apps_raw: String::new(),
    profiles_raw: String::new(),
});
pub(super) static CACHE: Mutex<Cache> = Mutex::new(Cache {
    hwnd: 0,
    exe: String::new(),
    elevated: false,
});
/// (pause reason, elevated window in front while we are not elevated).
pub(super) static STATUS: Mutex<(Option<Pause>, bool)> = Mutex::new((None, false));
/// Pause for a set time: when it ends, and that local time as `HH:MM`.
pub(super) static TIMED: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// Start (`Some`) or cancel (`None`) a pause for a set time. The next
/// `tick` applies it.
pub(crate) fn set_timed_pause(until: Option<(Instant, String)>) {
    *TIMED.lock().unwrap() = until;
}

pub(crate) fn timed_pause_active() -> bool {
    TIMED.lock().unwrap().is_some()
}

/// Clear a pause for a set time that has run out; `true` when one did.
pub(crate) fn end_expired_pause(now: Instant) -> bool {
    let mut timed = TIMED.lock().unwrap();
    if timed.as_ref().is_some_and(|(until, _)| now >= *until) {
        *timed = None;
        return true;
    }
    false
}

/// Apply the saved choices (startup and every save).
pub(crate) fn configure(apps: &str, profiles: &str, fullscreen: bool) {
    let mut c = CONFIG.lock().unwrap();
    c.apps = parse_app_list(apps);
    c.profiles = parse_app_profiles(profiles);
    c.fullscreen = fullscreen;
    c.apps_raw = apps.to_string();
    c.profiles_raw = profiles.to_string();
    // Re-evaluate the current window on the next tick.
    CACHE.lock().unwrap().hwnd = 0;
}

/// Raw app field texts as last configured.
pub(crate) fn configured_app_texts() -> (String, String) {
    let c = CONFIG.lock().unwrap();
    (c.apps_raw.clone(), c.profiles_raw.clone())
}

/// Whether the app-rule warning deserves a dialog: there are problems and
/// the fields changed since they were last configured. Unchanged fields
/// with known quirks stay quiet instead of nagging on every save.
pub(crate) fn app_problems_worth_showing(
    prev: (&str, &str),
    current: (&str, &str),
    issues: &[AppRuleIssue],
) -> bool {
    !issues.is_empty() && prev != current
}

/// Current pause reason and whether an elevated window is in front.
pub(crate) fn status() -> (Option<Pause>, bool) {
    STATUS.lock().unwrap().clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_warning_shows_only_for_changed_fields_with_problems() {
        let issues = super::super::rules::validate_app_rules("", "plain");
        assert!(!issues.is_empty());
        // Changed fields with problems: show.
        assert!(app_problems_worth_showing(("", ""), ("", "plain"), &issues));
        // Same text as last configured: quiet, even with problems.
        assert!(!app_problems_worth_showing(
            ("", "plain"),
            ("", "plain"),
            &issues
        ));
        // No problems: quiet even when the fields changed.
        assert!(!app_problems_worth_showing(
            ("", ""),
            ("", "game.exe=80"),
            &super::super::rules::validate_app_rules("", "game.exe=80")
        ));
    }

    #[test]
    fn a_timed_pause_ends_once_its_time_is_up() {
        let start = Instant::now();
        let until = start + std::time::Duration::from_secs(900);
        set_timed_pause(Some((until, "14:30".into())));
        assert!(timed_pause_active());
        assert!(!end_expired_pause(start));
        assert!(timed_pause_active());
        assert!(end_expired_pause(until));
        assert!(!timed_pause_active());
        assert!(!end_expired_pause(until), "ends only once");
    }
}
