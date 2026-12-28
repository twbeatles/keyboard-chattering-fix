//! Settings and Advanced tabs: load into the form, track unsaved edits,
//! validate, persist, and apply.
//!
//! Protection on/off, the language, and the Keys tab (per-key windows,
//! mouse filter) apply immediately (they are not "settings to review");
//! everything else is applied by the Save button, and the status line says
//! when there are unsaved changes.

use std::sync::Mutex;

use crate::{
    app::state::{SHARED, Shared},
    config::Settings,
    config::storage::tests::with_blocked_appdata,
    debounce::{Debouncer, MeasureFrom, SLOTS},
    ui::state::SAVED,
};

use super::fields::{clamp_u64, was_adjusted};
use super::persist::{
    AUTOSAVE_INTERVAL_TICKS, LiveFingerprint, autosave_due, baseline_changed, save_base,
    set_key_overrides,
};

#[test]
fn save_starts_from_the_file_but_never_from_an_unreadable_one() {
    let mut saved = Settings::default();
    saved.per_key_ms[0x41] = Some(90);
    let mut disk = Settings::default();
    disk.per_key_ms[0x42] = Some(120);
    // Readable file: its per-key values win (edits made in the file).
    let base = save_base(Some(disk), saved.clone());
    assert_eq!(
        (base.per_key_ms[0x41], base.per_key_ms[0x42]),
        (None, Some(120))
    );
    // Unreadable file: the last saved values stay, nothing is wiped.
    let base = save_base(None, saved);
    assert_eq!(
        (base.per_key_ms[0x41], base.per_key_ms[0x42]),
        (Some(90), None)
    );
}

/// `on_save` never assigns the check timestamp: whatever `save_base`
/// yields is what gets saved, so a Save must not clobber the worker's
/// newer stamp (or an older one on disk).
#[test]
fn save_base_preserves_the_update_check_timestamp() {
    let saved = Settings {
        last_update_check_unix: 1000,
        ..Settings::default()
    };
    let disk = Settings {
        last_update_check_unix: 2000,
        ..Settings::default()
    };
    assert_eq!(
        save_base(Some(disk), saved.clone()).last_update_check_unix,
        2000
    );
    assert_eq!(save_base(None, saved).last_update_check_unix, 1000);
}

#[test]
fn only_a_switched_baseline_voids_the_measured_gaps() {
    assert!(baseline_changed(MeasureFrom::Release, MeasureFrom::Press));
    assert!(baseline_changed(MeasureFrom::Press, MeasureFrom::Release));
    assert!(!baseline_changed(
        MeasureFrom::Release,
        MeasureFrom::Release
    ));
}

#[test]
fn clamp_accepts_value_inside_range() {
    assert_eq!(clamp_u64("80", 50, 1, 1000), 80);
    assert_eq!(clamp_u64("  80  ", 50, 1, 1000), 80);
}

#[test]
fn clamp_pins_to_bounds() {
    assert_eq!(clamp_u64("0", 50, 1, 1000), 1);
    assert_eq!(clamp_u64("5000", 50, 1, 1000), 1000);
    // Zero is a valid minimum for the min-chatter gap (disables it).
    assert_eq!(clamp_u64("0", 9, 0, 1000), 0);
}

fn fp(total: u64, blocked: u64, enabled: bool) -> Option<LiveFingerprint> {
    Some(LiveFingerprint {
        total,
        blocked,
        enabled,
    })
}

#[test]
fn autosave_waits_for_the_interval() {
    let (old, new) = (fp(1, 0, true), fp(5, 1, true));
    assert!(!autosave_due(AUTOSAVE_INTERVAL_TICKS - 1, old, new));
    assert!(autosave_due(AUTOSAVE_INTERVAL_TICKS, old, new));
}

#[test]
fn autosave_skips_when_nothing_changed() {
    let same = fp(5, 1, true);
    assert!(!autosave_due(AUTOSAVE_INTERVAL_TICKS, same, same));
    // Toggling protection alone is worth persisting.
    assert!(autosave_due(AUTOSAVE_INTERVAL_TICKS, same, fp(5, 1, false)));
    // No live state (filter not initialized): nothing to write.
    assert!(!autosave_due(AUTOSAVE_INTERVAL_TICKS, same, None));
    // Never persisted yet: the first live state is written.
    assert!(autosave_due(AUTOSAVE_INTERVAL_TICKS, None, same));
}

/// A failed disk write must not roll back the live filter: `set_key_overrides`
/// applies to the running filter first and only reports the disk outcome, so
/// the next successful persist flushes the live state to disk.
///
/// Process-global state note: this initializes `SHARED`/`SAVED` once, like
/// the hook lifecycle tests do for `SHARED`. It uses Scroll Lock (0x91), which
/// no hook test presses, and a dedicated APPDATA blocker serialized with the
/// storage tests' env lock; cleanup runs under the blocked APPDATA too, so a
/// real settings file is never touched.
#[test]
fn set_key_override_applies_live_even_when_disk_write_fails() {
    const VK: u8 = 0x91;
    SHARED.get_or_init(|| {
        Mutex::new(Shared {
            debouncer: Debouncer::new(50),
            enabled: false,
            filter_mouse: false,
            filter_wheel: false,
            play_sound: false,
            sound_file: None,
            exclude_injected: true,
            suspended: false,
            pending_scan: [0; SLOTS],
            inject: Default::default(),
        })
    });
    SAVED.get_or_init(|| Mutex::new(Settings::default()));
    let live = |vk: u8| {
        SHARED
            .get()
            .map(|g| g.lock().unwrap().debouncer.key_threshold_ms(vk))
    };
    let (written_set, live_set, written_clear, live_clear) = with_blocked_appdata(|| {
        let written_set = set_key_overrides(&[(VK, Some(80))]);
        let live_set = live(VK);
        let written_clear = set_key_overrides(&[(VK, None)]);
        let live_clear = live(VK);
        (written_set, live_set, written_clear, live_clear)
    });
    assert!(!written_set, "blocked disk must report failure");
    assert_eq!(live_set, Some((80, true)));
    assert!(!written_clear, "blocked disk must report failure");
    assert!(
        live_clear.is_some_and(|(_, custom)| !custom),
        "clearing must reach the live filter: {live_clear:?}"
    );
}

#[test]
fn clamp_keeps_fallback_on_garbage() {
    assert_eq!(clamp_u64("", 50, 1, 1000), 50);
    assert_eq!(clamp_u64("abc", 50, 1, 1000), 50);
    assert_eq!(clamp_u64("-3", 50, 1, 1000), 50);
}

#[test]
fn a_changed_number_is_reported_but_not_a_kept_one() {
    for (typed, kept) in [("35", 35), (" 35 ", 35), ("035", 35)] {
        assert!(!was_adjusted(typed, kept), "{typed}");
    }
    // Below the minimum, above the maximum, empty (falls back to the live
    // value).
    for (typed, used) in [("0", 1), ("9999", 1000), ("", 35)] {
        assert_eq!(clamp_u64(typed, 35, 1, 1000), used);
        assert!(was_adjusted(typed, used), "{typed}");
    }
}
