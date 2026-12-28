//! What assistive tools cannot tell from the controls themselves.
//!
//! Names: //! lists, combo boxes and edits are announced by the label before them; the
//! ones here have none, or three buttons share the caption "Apply".
//! Roles: wrapped hints are `SS_OWNERDRAW`, which reads as a picture.

use std::cell::RefCell;

use windows::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            },
            Variant::VARIANT,
        },
        UI::{
            Accessibility::{
                CAccPropServices, IAccPropServices, PROPID_ACC_NAME, PROPID_ACC_ROLE,
                ROLE_SYSTEM_STATICTEXT,
            },
            WindowsAndMessaging::{CHILDID_SELF, GetDlgItem, OBJID_CLIENT},
        },
    },
    core::PCWSTR,
};

use super::{ids::*, layout::SPECS, state::current_lang, text::to_wide};
use crate::i18n::{Strings, strings};

thread_local! {
    /// Kept for the life of the UI thread, which owns every control.
    static SERVICE: RefCell<Option<IAccPropServices>> = const { RefCell::new(None) };
}

/// Control and its spoken name in one language.
fn names(s: &Strings) -> Vec<(i32, String)> {
    let apply = |what: &str| format!("{}: {}", what.trim(), s.key_set_btn);
    vec![
        (ID_HIST_VIEW, s.acc_history_view.to_string()),
        (ID_HIST_SEARCH, s.history_search_cue.to_string()),
        (ID_HIST_LIST, s.tab_history.to_string()),
        (ID_KEYS_LIST, s.card_keys.to_string()),
        (ID_KEYS_COMBO, s.col_key.to_string()),
        (ID_KEYS_EDIT, s.col_threshold.to_string()),
        (ID_EDIT_SOUND_FILE, s.sound_file_cue.to_string()),
        (ID_BTN_MOUSE_MS_SET, apply(s.mouse_threshold_label)),
        (ID_BTN_KEY_SET, apply(s.card_keys)),
        (ID_BTN_REPEAT_SET, apply(s.repeat_cap_label)),
    ]
}

/// Say that the wrapped hints are text (once, after creation).
pub(crate) unsafe fn install(parent: HWND) {
    unsafe {
        with_service(|service| {
            let role = VARIANT::from(ROLE_SYSTEM_STATICTEXT as i32);
            for spec in SPECS.iter().filter(|s| s.kind.is_wrapped()) {
                if let Ok(h) = GetDlgItem(Some(parent), spec.id) {
                    let _ = service.SetHwndProp(
                        h,
                        OBJID_CLIENT.0 as u32,
                        CHILDID_SELF,
                        PROPID_ACC_ROLE,
                        &role,
                    );
                }
            }
        });
    }
}

/// Name the controls in the active language (start and language change).
pub(crate) unsafe fn apply_language(parent: HWND) {
    unsafe {
        with_service(|service| {
            for (id, name) in names(strings(current_lang())) {
                if let Ok(h) = GetDlgItem(Some(parent), id) {
                    let name = to_wide(&name);
                    let _ = service.SetHwndPropStr(
                        h,
                        OBJID_CLIENT.0 as u32,
                        CHILDID_SELF,
                        PROPID_ACC_NAME,
                        PCWSTR(name.as_ptr()),
                    );
                }
            }
        });
    }
}

/// Run `f` with the annotation service. Failure to get it only costs the
/// names, so it is logged and otherwise ignored.
unsafe fn with_service(f: impl FnOnce(&IAccPropServices)) {
    SERVICE.with_borrow_mut(|service| {
        if service.is_none() {
            let created = unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                CoCreateInstance(&CAccPropServices, None, CLSCTX_INPROC_SERVER)
            };
            match created {
                Ok(created) => *service = Some(created),
                Err(e) => tracing::warn!("no accessible names: {e}"),
            }
        }
        if let Some(service) = service {
            f(service);
        }
    });
}
