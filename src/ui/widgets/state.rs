//! Toggle/tab state owned by the painted controls.
//!
//! Single Responsibility: remembering toggle positions, the protection
//! rendering flag, and the home notice flag. Painting lives in
//! [`super::draw`], subclassing in [`super::subclass`].

use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicIsize, Ordering},
};

use windows::Win32::{
    Foundation::{HWND, WPARAM},
    Graphics::Gdi::InvalidateRect,
    UI::{Controls::*, WindowsAndMessaging::*},
};

use crate::ui::layout::{Page, current_page};

static TOGGLES: Mutex<Vec<(i32, bool)>> = Mutex::new(Vec::new());
/// Protection state as last rendered, read by the pill painter so paint
/// paths never lock the hook's shared state.
pub(super) static PROTECTION_ON: AtomicBool = AtomicBool::new(true);
/// Whether the line under the protection switch is a notice (why nothing is
/// filtered) rather than the plain description.
pub(super) static HOME_NOTICE: AtomicBool = AtomicBool::new(false);
/// The button under the mouse pointer (window handle, 0 = none).
pub(super) static HOT: AtomicIsize = AtomicIsize::new(0);

pub(crate) fn get_toggle(id: i32) -> bool {
    TOGGLES
        .lock()
        .unwrap()
        .iter()
        .find(|(i, _)| *i == id)
        .is_some_and(|(_, on)| *on)
}

fn store_toggle(id: i32, on: bool) {
    let mut t = TOGGLES.lock().unwrap();
    match t.iter_mut().find(|(i, _)| *i == id) {
        Some(slot) => slot.1 = on,
        None => t.push((id, on)),
    }
}

pub(crate) unsafe fn set_toggle(parent: HWND, id: i32, on: bool) {
    unsafe {
        store_toggle(id, on);
        if let Ok(h) = GetDlgItem(Some(parent), id) {
            let check = if on { BST_CHECKED } else { BST_UNCHECKED };
            SendMessageW(h, BM_SETCHECK, Some(WPARAM(check.0 as usize)), None);
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

/// Check the tab of the page being shown (the others are unchecked), which
/// also makes it the one the Tab key stops at.
pub(crate) unsafe fn sync_tabs(parent: HWND) {
    unsafe {
        for page in Page::ALL {
            if let Ok(h) = GetDlgItem(Some(parent), page.tab_id()) {
                let check = if page == current_page() {
                    BST_CHECKED
                } else {
                    BST_UNCHECKED
                };
                SendMessageW(h, BM_SETCHECK, Some(WPARAM(check.0 as usize)), None);
            }
        }
    }
}

/// Repaint one control.
pub(crate) unsafe fn repaint(parent: HWND, id: i32) {
    unsafe {
        if let Ok(h) = GetDlgItem(Some(parent), id) {
            let _ = InvalidateRect(Some(h), None, false);
        }
    }
}

/// Flip a toggle after a click and return its new state.
pub(crate) unsafe fn flip_toggle(parent: HWND, id: i32) -> bool {
    unsafe {
        let on = !get_toggle(id);
        set_toggle(parent, id, on);
        on
    }
}

pub(crate) fn set_protection_on(on: bool) {
    PROTECTION_ON.store(on, Ordering::Relaxed);
}

pub(crate) fn set_home_notice(on: bool) {
    HOME_NOTICE.store(on, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_state_round_trips_per_id() {
        // IDs outside the real layout so parallel UI tests cannot collide.
        store_toggle(9001, true);
        store_toggle(9002, false);
        assert!(get_toggle(9001));
        assert!(!get_toggle(9002));
        store_toggle(9001, false);
        assert!(!get_toggle(9001));
        // Unknown controls read as off instead of panicking.
        assert!(!get_toggle(9999));
    }
}
