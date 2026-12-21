//! Window-wide keyboard shortcuts that dialog navigation does not cover:
//! Ctrl+Tab / Ctrl+Shift+Tab and Ctrl+PgDn / Ctrl+PgUp step through the
//! tabs, Ctrl+S saves on the Settings and Advanced tabs. Checked in the
//! message loop before `IsDialogMessageW`, which would otherwise treat
//! Ctrl+Tab as a plain Tab.

use windows::Win32::{
    Foundation::HWND,
    UI::{
        Input::KeyboardAndMouse::{
            GetKeyState, VK_CONTROL, VK_MENU, VK_NEXT, VK_PRIOR, VK_SHIFT, VK_TAB,
        },
        WindowsAndMessaging::{IsChild, MSG, WM_KEYDOWN},
    },
};

use super::super::{
    layout::{Page, current_page, showing_cleaning},
    settings_form::on_save,
};
use super::create::switch_page;

/// What a key press with Ctrl held asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shortcut {
    NextTab,
    PrevTab,
    Save,
}

/// Map a key (with Ctrl held, Alt not) to a shortcut.
pub(super) fn shortcut(vk: u16, shift: bool) -> Option<Shortcut> {
    match vk {
        v if v == VK_TAB.0 => Some(if shift {
            Shortcut::PrevTab
        } else {
            Shortcut::NextTab
        }),
        v if v == VK_NEXT.0 => Some(Shortcut::NextTab),
        v if v == VK_PRIOR.0 => Some(Shortcut::PrevTab),
        0x53 if !shift => Some(Shortcut::Save), // S
        _ => None,
    }
}

fn down(vk: u16) -> bool {
    unsafe { GetKeyState(i32::from(vk)) < 0 }
}

/// Handle `msg` if it is one of the shortcuts; true = consumed.
pub(crate) unsafe fn pre_translate(hwnd: HWND, msg: &MSG) -> bool {
    unsafe {
        if msg.message != WM_KEYDOWN
            || !(msg.hwnd == hwnd || IsChild(hwnd, msg.hwnd).as_bool())
            || showing_cleaning()
            || !down(VK_CONTROL.0)
            || down(VK_MENU.0)
        {
            return false;
        }
        let Some(cut) = shortcut(msg.wParam.0 as u16, down(VK_SHIFT.0)) else {
            return false;
        };
        let page = current_page();
        match cut {
            Shortcut::NextTab => switch_page(hwnd, page.cycle(true)),
            Shortcut::PrevTab => switch_page(hwnd, page.cycle(false)),
            Shortcut::Save if matches!(page, Page::Settings | Page::Advanced) => on_save(hwnd),
            Shortcut::Save => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_shortcuts_map_to_tab_steps_and_save() {
        assert_eq!(shortcut(VK_TAB.0, false), Some(Shortcut::NextTab));
        assert_eq!(shortcut(VK_TAB.0, true), Some(Shortcut::PrevTab));
        assert_eq!(shortcut(VK_NEXT.0, false), Some(Shortcut::NextTab));
        assert_eq!(shortcut(VK_PRIOR.0, true), Some(Shortcut::PrevTab));
        assert_eq!(shortcut(0x53, false), Some(Shortcut::Save));
        // Ctrl+Shift+S and other letters are not ours (copy, paste, ...).
        assert_eq!(shortcut(0x53, true), None);
        assert_eq!(shortcut(0x43, false), None);
        assert_eq!(shortcut(0x56, false), None);
    }
}
