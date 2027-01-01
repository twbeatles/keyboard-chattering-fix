//! System theme detection with caching.
//!
//! Single Responsibility: reading the Windows dark-mode and contrast flags
//! (registry once, re-read on `WM_SETTINGCHANGE`) and answering paint-time
//! queries without registry I/O.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use windows::{
    Win32::{
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
            RegQueryValueExW,
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::{
                SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
            },
        },
    },
    core::PCWSTR,
};

use crate::ui::text::to_wide;

/// Cached dark-mode flag: 0 = light, 1 = dark, 2 = unknown.
/// The registry is read once and re-read only when Windows broadcasts a
/// setting change, so per-control painting never performs registry I/O.
/// (Previously every `WM_CTLCOLOR*` did a full open/query/close cycle
/// per control, per paint.)
static THEME_DARK: AtomicU8 = AtomicU8::new(2);
/// Cached "a Windows contrast theme is on" flag, refreshed with the theme.
static HIGH_CONTRAST: AtomicBool = AtomicBool::new(false);

/// Re-read the system theme into the cache. Call on startup and on
/// `WM_SETTINGCHANGE`; painting paths must use [`theme_is_dark`] instead.
pub(crate) fn refresh_theme() {
    let (dark, contrast) = theme_override(std::env::var("KCFIX_THEME").ok().as_deref())
        .unwrap_or_else(|| (read_system_dark_mode(), read_high_contrast()));
    HIGH_CONTRAST.store(contrast, Ordering::Relaxed);
    THEME_DARK.store(dark as u8, Ordering::Relaxed);
}

/// `KCFIX_THEME` (`light`, `dark`, `contrast`) as (dark, contrast): shows a
/// theme without changing the Windows setting, for checking the window (what
/// `KCFIX_LOCALE` does for languages). Anything else follows Windows.
fn theme_override(value: Option<&str>) -> Option<(bool, bool)> {
    match value? {
        "light" => Some((false, false)),
        "dark" => Some((true, false)),
        "contrast" => Some((false, true)),
        _ => None,
    }
}

/// Whether a Windows contrast theme is on (cached; see [`refresh_theme`]).
pub(crate) fn high_contrast() -> bool {
    HIGH_CONTRAST.load(Ordering::Relaxed)
}

fn read_high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
            && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
    }
}

/// Cached system-theme lookup for paint paths: no registry I/O.
///
/// False while a contrast theme is on: native controls then keep their
/// default (contrast-aware) theme instead of our dark-mode skin.
pub(crate) fn theme_is_dark() -> bool {
    if THEME_DARK.load(Ordering::Relaxed) == 2 {
        refresh_theme();
    }
    !high_contrast() && THEME_DARK.load(Ordering::Relaxed) == 1
}

fn read_system_dark_mode() -> bool {
    unsafe {
        let key_path = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        let val_name = to_wide("AppsUseLightTheme");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key_path.as_ptr()),
            None,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let mut data = 0u32;
            let mut size = std::mem::size_of::<u32>() as u32;
            let mut type_ = REG_VALUE_TYPE(0);
            let res = RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut type_),
                Some(&mut data as *mut _ as *mut _),
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            if res.is_ok() {
                return data == 0;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_override_accepts_only_known_names() {
        assert_eq!(theme_override(Some("light")), Some((false, false)));
        assert_eq!(theme_override(Some("dark")), Some((true, false)));
        assert_eq!(theme_override(Some("contrast")), Some((false, true)));
        assert_eq!(theme_override(Some("Dark ")), None);
        assert_eq!(theme_override(None), None);
    }

    #[test]
    fn cached_theme_matches_registry_read() {
        // The cache must never disagree with the underlying registry value
        // (a contrast theme overrides it: native controls keep their default).
        refresh_theme();
        let expected = read_system_dark_mode() && !read_high_contrast();
        assert_eq!(theme_is_dark(), expected);
        // A second lookup hits the cache and returns the same answer.
        assert_eq!(theme_is_dark(), expected);
    }
}
