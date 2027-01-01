//! Pure app-rule policy: parsing, validation, and pause reasons.
//!
//! Single Responsibility: everything here is pure and unit-tested — no
//! Win32 calls, no statics. The UI thread glue lives in [`super::state`]
//! and [`super::probe`], orchestration in the parent module.

use windows::Win32::Foundation::RECT;

use crate::i18n::{Strings, fill};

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
        assert!(active_profile(&[], "game.exe").is_none());
    }

    #[test]
    fn app_rule_validation_names_every_cause() {
        // Valid rules report nothing.
        assert!(validate_app_rules("", "").is_empty());
        assert_eq!(validate_app_rules("game.exe", "game.exe=80").len(), 1); // overlap only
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
        // Boundary shapes: a value containing '=' is a bad value, bare names
        // and empty sides are ignored, and clamping is reported per occurrence.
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
}
