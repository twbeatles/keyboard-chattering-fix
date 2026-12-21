//! Declarative window layout: every child control, the page it belongs
//! to, its logical (96-DPI) rectangle, and its text binding.
//!
//! Construction, retranslation, theming, color lookup, and page switching
//! all iterate this one table, so adding a control is a single entry here
//! instead of edits scattered across five handlers. The table is pure data
//! and unit-tested without any window.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, Ordering};

use super::page::Page;

pub(super) static PAGE: AtomicU8 = AtomicU8::new(0);
/// Whether the cleaning overlay is what the window currently shows.
pub(super) static SHOWING_CLEANING: AtomicBool = AtomicBool::new(false);
pub(super) static DPI: AtomicI32 = AtomicI32::new(96);

pub(crate) fn current_page() -> Page {
    Page::from_index(PAGE.load(Ordering::Relaxed))
}

pub(crate) fn set_current_page(page: Page) {
    PAGE.store(page as u8, Ordering::Relaxed);
}

pub(crate) fn showing_cleaning() -> bool {
    SHOWING_CLEANING.load(Ordering::Relaxed)
}

pub(crate) fn set_showing_cleaning(on: bool) {
    SHOWING_CLEANING.store(on, Ordering::Relaxed);
}

/// Smallest layout scale (75 %): below it text stops being readable, so a
/// screen smaller still gets a window that hangs off the edge instead.
pub(crate) const MIN_LAYOUT_DPI: i32 = 72;

pub(crate) fn set_dpi(dpi: i32) {
    DPI.store(dpi.max(MIN_LAYOUT_DPI), Ordering::Relaxed);
}

/// Layout DPI that lets the whole window fit the work area.
///
/// The layout has a fixed logical size (`client`, 96-DPI units) and no
/// scrolling, so on a short screen (1366×768 at 100 %, 1920×1080 at 150 %)
/// the bottom row — Save, the footer — used to fall below the taskbar.
/// `frame` is the caption, menu bar and borders at the system DPI and
/// `work` the work area, both in device pixels. Never larger than the
/// system DPI, never smaller than [`MIN_LAYOUT_DPI`].
pub(crate) fn fit_layout_dpi(
    system_dpi: i32,
    client: (i32, i32),
    frame: (i32, i32),
    work: (i32, i32),
) -> i32 {
    let fit = |logical: i32, frame: i32, work: i32| (work - frame).max(0) * 96 / logical.max(1);
    system_dpi
        .min(fit(client.0, frame.0, work.0))
        .min(fit(client.1, frame.1, work.1))
        .max(MIN_LAYOUT_DPI)
}

/// Scale a logical (96-DPI) length to device pixels.
pub(crate) fn sc(v: i32) -> i32 {
    let dpi = DPI.load(Ordering::Relaxed);
    (v * dpi + 48) / 96
}
