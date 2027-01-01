//! Cached GDI brushes for theme colors.
//!
//! Single Responsibility: owning the brush cache so `WM_CTLCOLOR*` handlers
//! never create (and leak) one brush per message. Windows never deletes the
//! brush such a handler returns, so creating one per message leaks GDI
//! handles over long sessions (ISSUE-002).

use std::sync::{Mutex, OnceLock};

use windows::Win32::{Foundation::COLORREF, Graphics::Gdi::*};

/// Cached background brushes for `WM_CTLCOLOR*` handlers, keyed by color.
/// Entries are only ever touched on the UI thread; the `Send`/`Sync` impls
/// document that.
struct BrushEntry(u32, HBRUSH);
unsafe impl Send for BrushEntry {}
unsafe impl Sync for BrushEntry {}

static BRUSH_CACHE: OnceLock<Mutex<Vec<BrushEntry>>> = OnceLock::new();

/// Return a cached brush for `color`, creating it on first use. Replaces the
/// previous per-message `CreateSolidBrush` in every `WM_CTLCOLOR*` handler.
pub(crate) unsafe fn cached_brush(color: COLORREF) -> HBRUSH {
    unsafe {
        let mut cache = BRUSH_CACHE
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap();
        if let Some(entry) = cache.iter().find(|entry| entry.0 == color.0) {
            return entry.1;
        }
        let brush = CreateSolidBrush(color);
        cache.push(BrushEntry(color.0, brush));
        brush
    }
}

/// Delete all cached brushes. Called whenever the theme may have changed so
/// stale colors are never reused (and their handles are released).
pub(crate) unsafe fn clear_brush_cache() {
    unsafe {
        if let Some(cache) = BRUSH_CACHE.get() {
            let mut cache = cache.lock().unwrap();
            for entry in cache.drain(..) {
                let _ = DeleteObject(entry.1.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::theme::rgb;
    use super::*;

    #[test]
    fn ctlcolor_brushes_are_cached_per_color() {
        unsafe {
            // Same color: the same handle, no new GDI object (ISSUE-002).
            let a = cached_brush(rgb(11, 22, 33));
            let b = cached_brush(rgb(11, 22, 33));
            assert!(!a.is_invalid());
            assert_eq!(a.0, b.0);
            // Different color: a different live handle.
            let c = cached_brush(rgb(44, 55, 66));
            assert_ne!(a.0, c.0);
            // Clearing drops the cache; fetching again still yields a brush.
            clear_brush_cache();
            assert!(!cached_brush(rgb(11, 22, 33)).is_invalid());
            clear_brush_cache();
        }
    }
}
