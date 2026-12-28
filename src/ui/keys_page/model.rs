//! Keys & mouse tab: the mouse-button switch and per-key block windows,
//! each with a suggestion computed from the gaps measured for that key.
//!
//! Rendering (`render_rows`, `advice_cell`, `advice_line`, `prefill_ms`) is
//! pure and unit-tested. The list is a virtual (`LVS_OWNERDATA`) list view
//! like the History tab's: the timer re-renders only while this tab is
//! visible and the counters moved, and locks are never held across Win32
//! calls.

use super::super::history::threshold_cell_with_app;
use super::super::keys::vk_name;
use crate::{
    debounce::{GAP_BUCKETS, GapHistogram, KeySet},
    i18n::{Strings, fill},
    recommend::{Advice, recommend},
};

/// Per-key data the tab shows, copied under one short lock.
pub(crate) struct KeysSnapshot {
    pub presses: [u64; 256],
    pub blocked: [u64; 256],
    /// (ms, is a per-key override)
    pub thresholds: [(u64, bool); 256],
    pub hist: Box<[GapHistogram; 256]>,
    /// Block window of the front app's profile (`None` = global window).
    pub app_threshold: Option<u64>,
}

impl KeysSnapshot {
    pub(super) fn empty() -> Box<Self> {
        Box::new(Self {
            presses: [0; 256],
            blocked: [0; 256],
            thresholds: [(0, false); 256],
            hist: vec![[0; GAP_BUCKETS]; 256]
                .into_boxed_slice()
                .try_into()
                .expect("256 histograms"),
            app_threshold: None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeyRow {
    pub vk: u8,
    pub cells: Vec<String>,
    pub highlight: bool,
}

/// Short form of the advice for the list's "Suggested" column.
pub(crate) fn advice_cell(s: &Strings, advice: Advice) -> String {
    match advice {
        Advice::NeedMoreData { .. } => s.reco_cell_need.to_string(),
        Advice::NoChatter => s.reco_cell_ok.to_string(),
        Advice::Suggest { ms, .. } => format!("{ms} ms"),
        Advice::Overlap => s.reco_cell_overlap.to_string(),
    }
}

/// The sentence under the list explaining the advice for one key.
pub(crate) fn advice_line(s: &Strings, vk: u8, advice: Advice) -> String {
    let name = vk_name(vk);
    match advice {
        Advice::NeedMoreData { have, need } => fill(
            s.advice_need_fmt,
            &[&name, &have.to_string(), &need.to_string()],
        ),
        Advice::NoChatter => fill(s.advice_ok_fmt, &[&name]),
        Advice::Suggest {
            ms,
            chatter_below_ms,
            normal_from_ms: Some(normal),
        } => fill(
            s.advice_suggest_fmt,
            &[
                &name,
                &ms.to_string(),
                &chatter_below_ms.to_string(),
                &normal.to_string(),
            ],
        ),
        Advice::Suggest {
            ms,
            chatter_below_ms,
            normal_from_ms: None,
        } => fill(
            s.advice_suggest_only_fmt,
            &[&name, &ms.to_string(), &chatter_below_ms.to_string()],
        ),
        Advice::Overlap => fill(s.advice_overlap_fmt, &[&name]),
    }
}

/// "Capped keys: Space, Left, …", or the empty-list hint.
pub(crate) fn repeat_keys_line(s: &Strings, keys: &KeySet) -> String {
    let names: Vec<String> = (0..=255u8)
        .filter(|&vk| keys[vk as usize])
        .map(vk_name)
        .collect();
    if names.is_empty() {
        s.repeat_keys_none.to_string()
    } else {
        fill(s.repeat_keys_fmt, &[&names.join(", ")])
    }
}

/// Keys worth listing: a per-key override, a blocked press, or measured
/// gaps that call for action. Most-blocked first, then overrides, then by
/// key code. Every other key is reachable through the picker.
pub(crate) fn render_rows(s: &Strings, snap: &KeysSnapshot) -> Vec<KeyRow> {
    let mut rows: Vec<(u8, Advice)> = (0..=255u8)
        .map(|vk| (vk, recommend(&snap.hist[vk as usize])))
        .filter(|&(vk, advice)| {
            let i = vk as usize;
            snap.thresholds[i].1
                || snap.blocked[i] > 0
                || matches!(advice, Advice::Suggest { .. } | Advice::Overlap)
        })
        .collect();
    rows.sort_by(|&(a, _), &(b, _)| {
        let (a, b) = (a as usize, b as usize);
        snap.blocked[b]
            .cmp(&snap.blocked[a])
            .then(snap.thresholds[b].1.cmp(&snap.thresholds[a].1))
            .then(a.cmp(&b))
    });
    rows.into_iter()
        .map(|(vk, advice)| {
            let i = vk as usize;
            let (ms, custom) = snap.thresholds[i];
            KeyRow {
                vk,
                cells: vec![
                    vk_name(vk),
                    threshold_cell_with_app(s, ms, custom, snap.app_threshold),
                    advice_cell(s, advice),
                    snap.blocked[i].to_string(),
                ],
                highlight: snap.blocked[i] > 0,
            }
        })
        .collect()
}

/// Minimum presses in a comparison segment before its rate means
/// anything; below it the result carries a small-sample note.
pub const COMPARE_MIN_PRESSES: u64 = 20;

/// One end of a before/after comparison of a single key.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ComparePoint {
    pub threshold_ms: u64,
    pub custom: bool,
    pub app_threshold: Option<u64>,
    /// `true` = measured from release (the default baseline).
    pub measure_release: bool,
    pub presses: u64,
    pub blocked: u64,
}

/// What changed between two [`ComparePoint`]s, plus the caveats the result
/// must carry so a changed app, baseline, reset counter, or tiny sample is
/// not read as a better or worse window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CompareOutcome {
    pub press_delta: u64,
    pub blocked_delta: u64,
    /// Block rate of the comparison segment alone (0 with no presses):
    /// the cumulative rates below dilute the segment, so the dialog leads
    /// with this one (ISSUE-001).
    pub segment_rate: f64,
    pub before_rate: f64,
    pub after_rate: f64,
    pub baseline_changed: bool,
    pub app_changed: bool,
    pub counters_reset: bool,
    pub sample_small: bool,
}

pub(crate) fn block_rate(presses: u64, blocked: u64) -> f64 {
    if presses == 0 {
        0.0
    } else {
        blocked as f64 * 100.0 / presses as f64
    }
}

/// Compare two segments of the same key: only this key's deltas are used,
/// never the global log, so the default recording mode is enough.
pub(crate) fn compare_points(before: &ComparePoint, after: &ComparePoint) -> CompareOutcome {
    let counters_reset = after.presses < before.presses || after.blocked < before.blocked;
    let press_delta = after.presses.saturating_sub(before.presses);
    let blocked_delta = after.blocked.saturating_sub(before.blocked);
    CompareOutcome {
        press_delta,
        blocked_delta,
        segment_rate: block_rate(press_delta, blocked_delta),
        before_rate: block_rate(before.presses, before.blocked),
        after_rate: block_rate(after.presses, after.blocked),
        baseline_changed: before.measure_release != after.measure_release,
        app_changed: before.app_threshold != after.app_threshold,
        counters_reset,
        sample_small: press_delta < COMPARE_MIN_PRESSES,
    }
}

/// Whether finishing with "revert" may restore the override from before
/// the comparison: only when the live value is untouched since (`Restore`),
/// already back (`AlreadySame`), or changed elsewhere (`ExternalChange`,
/// which must be kept, not overwritten).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RevertAction {
    Restore,
    AlreadySame,
    ExternalChange,
}

pub(crate) fn revert_action(
    current: Option<u64>,
    before: Option<u64>,
    last_applied: Option<Option<u64>>,
) -> RevertAction {
    if current == before {
        RevertAction::AlreadySame
    } else if last_applied.is_some_and(|applied| applied == current) {
        RevertAction::Restore
    } else {
        RevertAction::ExternalChange
    }
}

/// Result dialog body: deltas and rates with the caveat notes appended.
pub(crate) fn compare_text(
    s: &Strings,
    vk: u8,
    before: &ComparePoint,
    after: &ComparePoint,
    outcome: &CompareOutcome,
) -> String {
    let mut notes = String::new();
    if outcome.counters_reset {
        notes.push_str(s.compare_note_reset);
    }
    if outcome.baseline_changed {
        notes.push_str(s.compare_note_baseline);
    }
    if outcome.app_changed {
        notes.push_str(s.compare_note_app);
    }
    if outcome.sample_small {
        notes.push_str(&fill(
            s.compare_note_small_fmt,
            &[&outcome.press_delta.to_string()],
        ));
    }
    let after_ms = after.threshold_ms.to_string();
    fill(
        s.compare_result_fmt,
        &[
            &vk_name(vk),
            &before.threshold_ms.to_string(),
            &after_ms,
            &outcome.press_delta.to_string(),
            &outcome.blocked_delta.to_string(),
            &format!("{:.1}", outcome.segment_rate),
            &before.presses.to_string(),
            &after.presses.to_string(),
            &before.blocked.to_string(),
            &after.blocked.to_string(),
            &format!("{:.1}", outcome.before_rate),
            &format!("{:.1}", outcome.after_rate),
            &notes,
            &after_ms,
        ],
    )
}

/// Value put in the edit box when a key is picked: the suggestion when
/// there is one (so Apply takes it), otherwise the key's current window.
pub(crate) fn prefill_ms(snap: &KeysSnapshot, vk: u8) -> u64 {
    match recommend(&snap.hist[vk as usize]) {
        Advice::Suggest { ms, .. } => ms,
        _ => snap.thresholds[vk as usize].0,
    }
}

/// What "Apply suggestions" changes: (key, current window, suggested
/// window) for every key whose suggestion differs from its window. Keys
/// set to 0 were left unfiltered on purpose and are skipped.
pub(crate) fn suggested_changes(snap: &KeysSnapshot) -> Vec<(u8, u64, u64)> {
    (0..=255u8)
        .filter_map(|vk| {
            let (cur, custom) = snap.thresholds[vk as usize];
            match recommend(&snap.hist[vk as usize]) {
                Advice::Suggest { ms, .. } if ms != cur && !(custom && cur == 0) => {
                    Some((vk, cur, ms))
                }
                _ => None,
            }
        })
        .collect()
}

/// The Home card's summary of the suggestions: keys a better window was
/// found for, else keys whose switch needs a look, else all is well (or
/// nothing has been measured yet).
pub(crate) fn home_advice(s: &Strings, snap: &KeysSnapshot) -> String {
    let better: Vec<u8> = suggested_changes(snap).iter().map(|c| c.0).collect();
    if !better.is_empty() {
        return fill(s.home_reco_suggest_fmt, &[&key_names(s, &better)]);
    }
    let with = |wanted: fn(Advice) -> bool| -> Vec<u8> {
        (0..=255u8)
            .filter(|&vk| wanted(recommend(&snap.hist[vk as usize])))
            .collect()
    };
    let worn = with(|a| a == Advice::Overlap);
    if !worn.is_empty() {
        return fill(s.home_reco_overlap_fmt, &[&key_names(s, &worn)]);
    }
    if with(|a| !matches!(a, Advice::NeedMoreData { .. })).is_empty() {
        s.home_reco_wait.to_string()
    } else {
        s.home_reco_ok.to_string()
    }
}

/// "A, S, Space and 2 more".
fn key_names(s: &Strings, vks: &[u8]) -> String {
    const MAX_NAMED: usize = 3;
    let named: Vec<String> = vks.iter().take(MAX_NAMED).map(|&vk| vk_name(vk)).collect();
    let named = named.join(", ");
    match vks.len().saturating_sub(MAX_NAMED) {
        0 => named,
        more => fill(s.more_keys_fmt, &[&named, &more.to_string()]),
    }
}

/// A block window as shown in feedback: "60 ms", or "Not filtered" for 0.
pub(crate) fn window_text(s: &Strings, ms: u64) -> String {
    if ms == 0 {
        s.threshold_off.to_string()
    } else {
        format!("{ms} ms")
    }
}

/// Confirmation text listing the changes (`A: 35 -> 20 ms`), at most
/// `MAX_LISTED` lines.
pub(crate) fn changes_text(s: &Strings, changes: &[(u8, u64, u64)]) -> String {
    const MAX_LISTED: usize = 12;
    let mut lines: Vec<String> = changes
        .iter()
        .take(MAX_LISTED)
        .map(|&(vk, cur, ms)| format!("{}: {cur} → {ms} ms", vk_name(vk)))
        .collect();
    if changes.len() > MAX_LISTED {
        lines.push("…".to_string());
    }
    fill(
        s.apply_all_confirm_fmt,
        &[
            &changes.len().to_string(),
            &lines.join(
                "
",
            ),
        ],
    )
}
