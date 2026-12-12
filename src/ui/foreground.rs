//! Foreground check on the 500 ms timer: pause protection while a listed or
//! full-screen app is in front (games, anti-cheat), or for a set time
//! (tray menu), and notice windows that run as administrator, whose input a
//! non-elevated hook cannot see.
//!
//! The process name and elevation are looked up only when the foreground
//! window changes; the hook reads a single `suspended` flag.

use std::{
    sync::{Mutex, OnceLock},
    time::Instant,
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        },
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{
            GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
        UI::WindowsAndMessaging::{
            GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect,
            GetWindowThreadProcessId,
        },
    },
    core::PWSTR,
};

use crate::{
    app::state::SHARED,
    i18n::{Strings, fill},
};

/// Normalized app names from the settings text (`game.exe; Other.EXE`):
/// lowercase, without `.exe`. Separators: `;` `,` `/` and line breaks.
pub(crate) fn parse_app_list(text: &str) -> Vec<String> {
    text.split([';', ',', '/', '\n', '\r'])
        .map(normalize)
        .filter(|s| !s.is_empty())
        .collect()
}

fn normalize(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    lower
        .strip_suffix(".exe")
        .unwrap_or(&lower)
        .trim()
        .to_string()
}

/// Whether the executable file name (`Game.exe`) is on the list.
pub(crate) fn app_listed(list: &[String], exe_file: &str) -> bool {
    let name = normalize(exe_file);
    !name.is_empty() && list.contains(&name)
}

/// Per-app block windows (`game.exe=80; editor.exe=25`), latest entry wins.
/// `0` never filters that app (but still counts presses), like `key.XX=0`.
pub(crate) fn parse_app_profiles(text: &str) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = Vec::new();
    for item in text.split([';', ',', '/', '\n', '\r']) {
        let Some((name, ms)) = item.split_once('=') else {
            continue;
        };
        let name = normalize(name);
        let Ok(ms) = ms.trim().parse::<u64>() else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        // Later entries replace earlier ones for the same app.
        if let Some(slot) = out.iter_mut().find(|(n, _)| *n == name) {
            slot.1 = ms.min(1000);
        } else {
            out.push((name, ms.min(1000)));
        }
    }
    out
}

/// Block window for `exe_file` from the parsed profiles, if it has one.
pub(crate) fn active_profile(profiles: &[(String, u64)], exe_file: &str) -> Option<u64> {
    let name = normalize(exe_file);
    if name.is_empty() {
        return None;
    }
    profiles.iter().find(|(n, _)| *n == name).map(|(_, ms)| *ms)
}

/// One app rule the parser skipped, corrected, or deprioritized, so the
/// save dialog can say which entry was affected and why instead of only
/// showing that the save succeeded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AppRuleIssue {
    /// A profile entry with no usable value (`game.exe`, `=80`, `game.exe=`).
    Ignored { entry: String },
    /// A profile entry whose value is not a number (`game.exe=fast`).
    BadValue { entry: String, value: String },
    /// A profile value over the 1000 ms cap, saved clamped.
    Clamped { name: String, from: u64 },
    /// A profile name listed more than once; the last value wins.
    Duplicate { name: String, winner: u64 },
    /// An app that is both excluded and profiled; exclusion wins because it
    /// pauses protection entirely, while `=0` would still count presses.
    OverlapsExclude { name: String },
}

/// Check the two app text fields the way [`parse_app_list`] and
/// [`parse_app_profiles`] read them: empty fragments are skipped silently,
/// everything else that does not take effect is reported with its cause.
/// Pure and unit-tested; the caller decides when to show the result.
pub(crate) fn validate_app_rules(apps_text: &str, profiles_text: &str) -> Vec<AppRuleIssue> {
    let mut issues = Vec::new();
    // Normalized (name, clamped ms); mirrors `parse_app_profiles` exactly.
    let mut seen: Vec<(String, u64)> = Vec::new();
    // (issue index, name) for duplicates, fixed to the final value below.
    let mut dup_fix: Vec<(usize, String)> = Vec::new();
    for item in profiles_text.split([';', ',', '/', '\n', '\r']) {
        let entry = item.trim();
        if entry.is_empty() {
            continue;
        }
        let Some((raw_name, raw_ms)) = entry.split_once('=') else {
            issues.push(AppRuleIssue::Ignored {
                entry: entry.to_string(),
            });
            continue;
        };
        let name = normalize(raw_name);
        let value = raw_ms.trim();
        if name.is_empty() || value.is_empty() {
            issues.push(AppRuleIssue::Ignored {
                entry: entry.to_string(),
            });
            continue;
        }
        let Ok(ms) = value.parse::<u64>() else {
            issues.push(AppRuleIssue::BadValue {
                entry: entry.to_string(),
                value: value.to_string(),
            });
            continue;
        };
        let clamped = ms.min(1000);
        if ms > 1000 {
            issues.push(AppRuleIssue::Clamped {
                name: name.clone(),
                from: ms,
            });
        }
        match seen.iter_mut().find(|(n, _)| *n == name) {
            Some(slot) => {
                slot.1 = clamped;
                if !dup_fix.iter().any(|(_, n)| *n == name) {
                    dup_fix.push((issues.len(), name.clone()));
                    issues.push(AppRuleIssue::Duplicate {
                        name: name.clone(),
                        winner: clamped,
                    });
                }
            }
            None => seen.push((name, clamped)),
        }
    }
    // A name listed three times still reports once, with the value in force.
    for (idx, name) in &dup_fix {
        let winner = seen
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, ms)| *ms)
            .unwrap_or(0);
        if let Some(AppRuleIssue::Duplicate { winner: w, .. }) = issues.get_mut(*idx) {
            *w = winner;
        }
    }
    let excluded = parse_app_list(apps_text);
    for (name, _) in &seen {
        if excluded.contains(name) {
            issues.push(AppRuleIssue::OverlapsExclude { name: name.clone() });
        }
    }
    issues
}

/// User-facing lines for [`validate_app_rules`], one per issue.
pub(crate) fn format_app_rule_issues(s: &Strings, issues: &[AppRuleIssue]) -> Vec<String> {
    issues
        .iter()
        .map(|issue| match issue {
            AppRuleIssue::Ignored { entry } => fill(s.app_rule_ignored_fmt, &[entry.as_str()]),
            AppRuleIssue::BadValue { entry, value } => {
                fill(s.app_rule_bad_value_fmt, &[entry.as_str(), value.as_str()])
            }
            AppRuleIssue::Clamped { name, from } => {
                let from = from.to_string();
                fill(s.app_rule_clamped_fmt, &[name.as_str(), from.as_str()])
            }
            AppRuleIssue::Duplicate { name, winner } => {
                let winner = winner.to_string();
                fill(s.app_rule_dup_fmt, &[name.as_str(), winner.as_str()])
            }
            AppRuleIssue::OverlapsExclude { name } => {
                fill(s.app_rule_overlap_fmt, &[name.as_str()])
            }
        })
        .collect()
}

/// A window covering its whole monitor is full screen.
pub(crate) fn covers_monitor(win: RECT, monitor: RECT) -> bool {
    win.left <= monitor.left
        && win.top <= monitor.top
        && win.right >= monitor.right
        && win.bottom >= monitor.bottom
}

/// Why protection is paused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pause {
    /// Paused for a set time, until this local time (`HH:MM`).
    Timed(String),
    /// A listed app (its file name).
    App(String),
    /// A full-screen app (its file name).
    Fullscreen(String),
}

/// A pause for a set time wins over the app in front: it holds whatever
/// window is active, including this program's own.
pub(crate) fn with_timed_pause(timed: Option<String>, app: Option<Pause>) -> Option<Pause> {
    timed.map(Pause::Timed).or(app)
}

pub(crate) fn pause_reason(
    listed: bool,
    fullscreen: bool,
    pause_fullscreen: bool,
    exe_file: &str,
) -> Option<Pause> {
    if listed {
        Some(Pause::App(exe_file.to_string()))
    } else if fullscreen && pause_fullscreen {
        Some(Pause::Fullscreen(exe_file.to_string()))
    } else {
        None
    }
}

// --- Window glue (UI thread) ---------------------------------------------

struct Config {
    apps: Vec<String>,
    profiles: Vec<(String, u64)>,
    fullscreen: bool,
    /// Raw field texts as last configured, so the save dialog only reports
    /// app-rule problems when the user actually changed these fields
    /// (ISSUE-002): re-showing the same warning on every save trains users
    /// to dismiss it.
    apps_raw: String,
    profiles_raw: String,
}

struct Cache {
    hwnd: isize,
    exe: String,
    elevated: bool,
}

static CONFIG: Mutex<Config> = Mutex::new(Config {
    apps: Vec::new(),
    profiles: Vec::new(),
    fullscreen: false,
    apps_raw: String::new(),
    profiles_raw: String::new(),
});
static CACHE: Mutex<Cache> = Mutex::new(Cache {
    hwnd: 0,
    exe: String::new(),
    elevated: false,
});
/// (pause reason, elevated window in front while we are not elevated).
static STATUS: Mutex<(Option<Pause>, bool)> = Mutex::new((None, false));
/// Pause for a set time: when it ends, and that local time as `HH:MM`.
static TIMED: Mutex<Option<(Instant, String)>> = Mutex::new(None);

/// Start (`Some`) or cancel (`None`) a pause for a set time. The next
/// [`tick`] applies it.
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

/// Whether this process runs elevated (checked once).
pub(crate) fn self_elevated() -> bool {
    static ELEVATED: OnceLock<bool> = OnceLock::new();
    *ELEVATED.get_or_init(|| unsafe { token_elevated(GetCurrentProcess()).unwrap_or(false) })
}

unsafe fn token_elevated(process: HANDLE) -> Option<bool> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok.then_some(elevation.TokenIsElevated != 0)
    }
}

/// File name and elevation of a process. A token that cannot be read
/// belongs to a process above our integrity level: treat it as elevated.
unsafe fn describe_process(pid: u32) -> (String, bool) {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (String::new(), false);
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let exe = if QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
        {
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            full.rsplit(['\\', '/']).next().unwrap_or("").to_string()
        } else {
            String::new()
        };
        let elevated = token_elevated(process).unwrap_or(true);
        let _ = CloseHandle(process);
        (exe, elevated)
    }
}

/// Desktop and shell windows are never "full-screen apps".
unsafe fn is_shell(hwnd: HWND) -> bool {
    unsafe {
        if hwnd == GetDesktopWindow() || hwnd == GetShellWindow() {
            return true;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(hwnd, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
    }
}

unsafe fn is_fullscreen(hwnd: HWND) -> bool {
    unsafe {
        if is_shell(hwnd) {
            return false;
        }
        let mut win = RECT::default();
        if GetWindowRect(hwnd, &mut win).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info).as_bool() && covers_monitor(win, info.rcMonitor)
    }
}

/// Timer tick. `own` is the main window (never paused for itself).
/// Returns whether the status changed.
pub(crate) unsafe fn tick(own: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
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
            want_app = active_profile(&profiles, &exe);
            let listed = app_listed(&apps, &exe);
            let fullscreen = pause_fullscreen && !listed && is_fullscreen(fg);
            let reason = pause_reason(listed, fullscreen, pause_fullscreen, &exe);
            (reason, elevated && !self_elevated())
        };
        next.0 = with_timed_pause(timed, next.0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_list_accepts_common_separators_and_spellings() {
        let list = parse_app_list(" Game.exe; obs64 ,  /other.EXE\n\nmy game.exe ");
        assert_eq!(list, ["game", "obs64", "other", "my game"]);
        assert!(app_listed(&list, "GAME.EXE"));
        assert!(app_listed(&list, "my game.exe"));
        assert!(!app_listed(&list, "gamer.exe"));
        assert!(!app_listed(&list, ""));
        assert!(parse_app_list(" ; , ").is_empty());
    }

    #[test]
    fn full_screen_means_covering_the_whole_monitor() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert!(covers_monitor(mon, mon));
        // Borderless windows often overhang by a few pixels.
        let over = RECT {
            left: -8,
            top: -8,
            right: 1928,
            bottom: 1088,
        };
        assert!(covers_monitor(over, mon));
        let maximized_with_taskbar = RECT {
            bottom: 1040,
            ..mon
        };
        assert!(!covers_monitor(maximized_with_taskbar, mon));
    }

    #[test]
    fn app_profiles_parse_name_equals_ms_and_dedupe() {
        assert_eq!(
            parse_app_profiles("game.exe=80; editor.exe=25"),
            [("game".to_string(), 80), ("editor".to_string(), 25)]
        );
        // Case, `.exe`, separators, and clamping match the pause list.
        assert_eq!(
            parse_app_profiles("  GAME.EXE = 2000 ,, noexe\n; bad=\n; =50\n; plain\n"),
            [("game".to_string(), 1000)]
        );
        // Later entries win; 0 survives (never filter that app).
        assert_eq!(
            parse_app_profiles("g.exe=30; G.EXE=0"),
            [("g".to_string(), 0)]
        );
        assert!(parse_app_profiles("").is_empty());
    }

    #[test]
    fn active_profile_matches_by_normalized_exe_name() {
        let profiles = parse_app_profiles("game.exe=80; editor.exe=0");
        assert_eq!(active_profile(&profiles, "GAME.EXE"), Some(80));
        assert_eq!(active_profile(&profiles, "game"), Some(80));
        assert_eq!(active_profile(&profiles, "editor.exe"), Some(0));
        assert_eq!(active_profile(&profiles, "other.exe"), None);
        assert_eq!(active_profile(&profiles, ""), None);
        assert_eq!(active_profile(&[], "game.exe"), None);
    }

    #[test]
    fn app_rule_validation_names_every_cause() {
        // Valid rules report nothing.
        assert!(validate_app_rules("", "").is_empty());
        assert!(validate_app_rules("game.exe", "game.exe=80").len() == 1); // overlap only
        assert!(validate_app_rules("other.exe", "game.exe=80; edit.exe=0").is_empty());
        // Empty fragments from trailing separators stay silent.
        assert!(validate_app_rules("", "game.exe=80; ").is_empty());

        // Entries with no usable value name the raw entry.
        assert_eq!(
            validate_app_rules("", "plain; =50; novalue=;"),
            [
                AppRuleIssue::Ignored {
                    entry: "plain".into()
                },
                AppRuleIssue::Ignored {
                    entry: "=50".into()
                },
                AppRuleIssue::Ignored {
                    entry: "novalue=".into()
                },
            ]
        );
        // A non-number names the entry and the bad value.
        assert_eq!(
            validate_app_rules("", "game.exe=fast"),
            [AppRuleIssue::BadValue {
                entry: "game.exe=fast".into(),
                value: "fast".into(),
            }]
        );
        // Over the cap: clamped, with the original value.
        assert_eq!(
            validate_app_rules("", "game.exe=2000"),
            [AppRuleIssue::Clamped {
                name: "game".into(),
                from: 2000,
            }]
        );
        // Listed twice: one report, the last value wins (case-insensitive).
        assert_eq!(
            validate_app_rules("", "G.exe=30; g.EXE=40; g.exe=50"),
            [AppRuleIssue::Duplicate {
                name: "g".into(),
                winner: 50,
            }]
        );
        // Boundary shapes from the audit's isolated parser run: a value
        // containing '=' is a bad value, bare names and empty sides are
        // ignored, and clamping is reported per occurrence.
        assert_eq!(
            validate_app_rules("", "a=b=c"),
            [AppRuleIssue::BadValue {
                entry: "a=b=c".into(),
                value: "b=c".into(),
            }]
        );
        assert_eq!(
            validate_app_rules("", "=80; x=; 0; +80"),
            [
                AppRuleIssue::Ignored {
                    entry: "=80".into()
                },
                AppRuleIssue::Ignored { entry: "x=".into() },
                AppRuleIssue::Ignored { entry: "0".into() },
                AppRuleIssue::Ignored {
                    entry: "+80".into()
                },
            ]
        );
        assert_eq!(
            validate_app_rules("", "g=2000; g=2000"),
            [
                AppRuleIssue::Clamped {
                    name: "g".into(),
                    from: 2000
                },
                AppRuleIssue::Clamped {
                    name: "g".into(),
                    from: 2000
                },
                AppRuleIssue::Duplicate {
                    name: "g".into(),
                    winner: 1000,
                },
            ]
        );
        // Exclusion pauses protection, so the profile never applies.
        assert_eq!(
            validate_app_rules("Game.EXE", "game.exe=80"),
            [AppRuleIssue::OverlapsExclude {
                name: "game".into()
            }]
        );
    }

    #[test]
    fn app_rule_messages_fill_every_placeholder_in_every_language() {
        use crate::i18n::Language;
        let issues = vec![
            AppRuleIssue::Ignored {
                entry: "plain".into(),
            },
            AppRuleIssue::BadValue {
                entry: "game.exe=fast".into(),
                value: "fast".into(),
            },
            AppRuleIssue::Clamped {
                name: "game".into(),
                from: 2000,
            },
            AppRuleIssue::Duplicate {
                name: "g".into(),
                winner: 50,
            },
            AppRuleIssue::OverlapsExclude {
                name: "game".into(),
            },
        ];
        for lang in Language::ALL.iter().copied() {
            let lines = format_app_rule_issues(crate::i18n::strings(lang), &issues);
            assert_eq!(lines.len(), issues.len(), "{lang:?}");
            for line in &lines {
                assert!(!line.contains("{}"), "{lang:?}: {line}");
                assert!(line.contains("game") || line.contains("plain") || line.contains('g'));
            }
        }
        // The overlap message states the precedence (exclusion over profile).
        let en = format_app_rule_issues(
            crate::i18n::strings(Language::En),
            &[AppRuleIssue::OverlapsExclude {
                name: "game".into(),
            }],
        );
        assert!(en[0].contains("exclusion"), "{}", en[0]);
    }

    #[test]
    fn app_warning_shows_only_for_changed_fields_with_problems() {
        let issues = validate_app_rules("", "plain");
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
            &validate_app_rules("", "game.exe=80")
        ));
    }

    #[test]
    fn listed_apps_win_and_full_screen_needs_the_option() {
        assert_eq!(
            pause_reason(true, true, true, "game.exe"),
            Some(Pause::App("game.exe".into()))
        );
        assert_eq!(
            pause_reason(false, true, true, "video.exe"),
            Some(Pause::Fullscreen("video.exe".into()))
        );
        assert_eq!(pause_reason(false, true, false, "video.exe"), None);
        assert_eq!(pause_reason(false, false, true, "x.exe"), None);
    }

    #[test]
    fn a_timed_pause_wins_over_the_app_in_front() {
        let app = Some(Pause::App("game.exe".into()));
        assert_eq!(
            with_timed_pause(Some("14:30".into()), app.clone()),
            Some(Pause::Timed("14:30".into()))
        );
        assert_eq!(with_timed_pause(None, app.clone()), app);
        assert_eq!(with_timed_pause(None, None), None);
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
