//! Look and feel: theme colors, system dark-mode detection, font cache,
//! and card-background painting.

use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicBool, AtomicU8, Ordering},
};

use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, RECT},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE, DwmSetWindowAttribute},
            Gdi::*,
        },
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
            RegQueryValueExW,
        },
    },
    core::PCWSTR,
};

use windows::{
    Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        Controls::SetWindowTheme,
        WindowsAndMessaging::{
            GetDlgItem, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
            SystemParametersInfoW,
        },
    },
    core::w,
};

use super::{
    layout::{Kind, SPECS, sc},
    text::to_wide,
};

#[inline]
pub(crate) fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

pub(crate) struct ThemeColors {
    pub(crate) bg: COLORREF,
    pub(crate) card_bg: COLORREF,
    pub(crate) card_border: COLORREF,
    pub(crate) text_primary: COLORREF,
    pub(crate) text_secondary: COLORREF,
    pub(crate) accent: COLORREF,
    pub(crate) accent_hover: COLORREF,
    pub(crate) accent_pressed: COLORREF,
    /// Accent used as text on a card (a contrast theme's highlight color is
    /// only guaranteed readable as a background).
    pub(crate) accent_text: COLORREF,
    pub(crate) on_accent: COLORREF,
    pub(crate) status_active_bg: COLORREF,
    pub(crate) status_active_fg: COLORREF,
    pub(crate) status_paused_bg: COLORREF,
    pub(crate) status_paused_fg: COLORREF,
    pub(crate) warn: COLORREF,
    pub(crate) edit_bg: COLORREF,
    pub(crate) tab_track: COLORREF,
    pub(crate) tab_selected: COLORREF,
    /// Text on `tab_selected`.
    pub(crate) tab_selected_text: COLORREF,
    pub(crate) button_bg: COLORREF,
    pub(crate) button_hover: COLORREF,
    pub(crate) button_pressed: COLORREF,
    /// Text on `button_hover` and `button_pressed`.
    pub(crate) button_active_text: COLORREF,
    pub(crate) button_border: COLORREF,
    pub(crate) disabled_text: COLORREF,
    pub(crate) toggle_off: COLORREF,
}

impl ThemeColors {
    /// Colors for painting now: the Windows high-contrast palette while a
    /// contrast theme is on (its colors are the user's, not ours to pick),
    /// otherwise our own dark or light palette.
    pub(crate) fn new(is_dark: bool) -> Self {
        if high_contrast() {
            Self::system()
        } else {
            Self::palette(is_dark)
        }
    }

    /// A contrast theme's system colors. Every text sits on the window color
    /// in the window-text color (no gray text: contrast themes reserve it
    /// for disabled items), and accents use the highlight pair.
    fn system() -> Self {
        let sys = |i: SYS_COLOR_INDEX| COLORREF(unsafe { GetSysColor(i) });
        let (window, text) = (sys(COLOR_WINDOW), sys(COLOR_WINDOWTEXT));
        let (highlight, on_highlight) = (sys(COLOR_HIGHLIGHT), sys(COLOR_HIGHLIGHTTEXT));
        let link = sys(COLOR_HOTLIGHT);
        Self {
            bg: window,
            card_bg: window,
            card_border: text,
            text_primary: text,
            text_secondary: text,
            accent: highlight,
            accent_hover: highlight,
            accent_pressed: highlight,
            accent_text: text,
            on_accent: on_highlight,
            status_active_bg: window,
            status_active_fg: text,
            status_paused_bg: window,
            status_paused_fg: link,
            warn: link,
            edit_bg: window,
            tab_track: window,
            tab_selected: highlight,
            tab_selected_text: on_highlight,
            button_bg: window,
            button_hover: highlight,
            button_pressed: highlight,
            button_active_text: on_highlight,
            button_border: text,
            disabled_text: sys(COLOR_GRAYTEXT),
            toggle_off: text,
        }
    }

    /// Our own palette (no contrast theme).
    pub(crate) fn palette(is_dark: bool) -> Self {
        if is_dark {
            Self {
                bg: rgb(32, 32, 32),
                card_bg: rgb(43, 43, 43),
                card_border: rgb(60, 60, 60),
                text_primary: rgb(242, 242, 242),
                text_secondary: rgb(170, 170, 170),
                accent: rgb(96, 205, 255),
                accent_hover: rgb(130, 217, 255),
                accent_pressed: rgb(72, 170, 220),
                accent_text: rgb(96, 205, 255),
                on_accent: rgb(0, 0, 0),
                status_active_bg: rgb(30, 70, 40),
                status_active_fg: rgb(108, 203, 95),
                status_paused_bg: rgb(70, 62, 30),
                status_paused_fg: rgb(252, 225, 0),
                warn: rgb(255, 153, 120),
                edit_bg: rgb(52, 52, 52),
                tab_track: rgb(40, 40, 40),
                tab_selected: rgb(64, 64, 64),
                tab_selected_text: rgb(96, 205, 255),
                button_bg: rgb(58, 58, 58),
                button_hover: rgb(70, 70, 70),
                button_active_text: rgb(242, 242, 242),
                disabled_text: rgb(125, 125, 125),
                button_pressed: rgb(46, 46, 46),
                button_border: rgb(74, 74, 74),
                toggle_off: rgb(160, 160, 160),
            }
        } else {
            Self {
                bg: rgb(243, 243, 243),
                card_bg: rgb(255, 255, 255),
                card_border: rgb(229, 229, 229),
                text_primary: rgb(26, 26, 26),
                text_secondary: rgb(96, 96, 96),
                accent: rgb(0, 103, 192),
                accent_hover: rgb(20, 118, 206),
                accent_pressed: rgb(0, 84, 160),
                accent_text: rgb(0, 103, 192),
                on_accent: rgb(255, 255, 255),
                status_active_bg: rgb(223, 246, 221),
                status_active_fg: rgb(16, 124, 16),
                status_paused_bg: rgb(255, 244, 206),
                status_paused_fg: rgb(157, 93, 0),
                warn: rgb(196, 43, 28),
                edit_bg: rgb(255, 255, 255),
                tab_track: rgb(232, 232, 232),
                tab_selected: rgb(255, 255, 255),
                tab_selected_text: rgb(0, 103, 192),
                button_bg: rgb(251, 251, 251),
                button_hover: rgb(240, 240, 240),
                button_pressed: rgb(228, 228, 228),
                button_active_text: rgb(26, 26, 26),
                disabled_text: rgb(150, 150, 150),
                button_border: rgb(208, 208, 208),
                toggle_off: rgb(118, 118, 118),
            }
        }
    }
}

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

/// Cached background brushes for `WM_CTLCOLOR*` handlers, keyed by color.
/// Windows never deletes the brush such a handler returns, so creating one
/// per message leaks GDI handles over long sessions (ISSUE-002). Entries are
/// only ever touched on the UI thread; the `Send`/`Sync` impls document that.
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

pub(crate) struct GuiFonts {
    pub(crate) title: HFONT,
    pub(crate) section: HFONT,
    pub(crate) stat_val: HFONT,
    pub(crate) body: HFONT,
    pub(crate) small: HFONT,
    pub(crate) badge: HFONT,
}

unsafe impl Send for GuiFonts {}
unsafe impl Sync for GuiFonts {}

static FONTS: OnceLock<GuiFonts> = OnceLock::new();

/// Logical pixel height and weight of a control role's text.
pub(crate) fn font_spec(kind: Kind) -> (i32, i32) {
    match kind {
        Kind::Title | Kind::CleanTitle => (20, FW_BOLD.0 as i32),
        Kind::Section | Kind::ToggleLarge => (14, FW_SEMIBOLD.0 as i32),
        Kind::StatValue | Kind::StatAccent => (24, FW_SEMIBOLD.0 as i32),
        Kind::Subtitle | Kind::Hint | Kind::Footer | Kind::Status | Kind::StatLabel => {
            (12, FW_NORMAL.0 as i32)
        }
        Kind::Pill => (12, FW_SEMIBOLD.0 as i32),
        _ => (13, FW_NORMAL.0 as i32),
    }
}

/// Fonts are created once, after `layout::set_dpi`, at the scaled size.
pub(crate) fn get_fonts() -> &'static GuiFonts {
    FONTS.get_or_init(|| unsafe {
        let font = |kind| {
            let (px, weight) = font_spec(kind);
            create_font(sc(px), weight)
        };
        GuiFonts {
            title: font(Kind::Title),
            section: font(Kind::Section),
            stat_val: font(Kind::StatValue),
            body: font(Kind::Label),
            small: font(Kind::Hint),
            badge: font(Kind::Pill),
        }
    })
}

/// Font for a control role.
pub(crate) fn font_for(kind: Kind) -> HFONT {
    let f = get_fonts();
    match font_spec(kind) {
        (20, _) => f.title,
        (14, _) => f.section,
        (24, _) => f.stat_val,
        (12, weight) if weight == FW_SEMIBOLD.0 as i32 => f.badge,
        (12, _) => f.small,
        _ => f.body,
    }
}

/// Text color and background for a static control role.
pub(crate) fn static_colors(kind: Kind, on_card: bool, c: &ThemeColors) -> (COLORREF, COLORREF) {
    let bg = if on_card { c.card_bg } else { c.bg };
    let fg = match kind {
        Kind::Subtitle | Kind::Hint | Kind::Footer | Kind::StatLabel | Kind::Status => {
            c.text_secondary
        }
        Kind::StatAccent => c.accent_text,
        Kind::CleanTitle => c.status_paused_fg,
        _ => c.text_primary,
    };
    (fg, bg)
}

pub(crate) unsafe fn create_font(height_px: i32, weight: i32) -> HFONT {
    unsafe {
        // Segoe UI first; Korean glyphs fall back to Malgun Gothic via font
        // linking, so mixed Korean/Latin text keeps Latin digits in Segoe UI.
        let font_names = ["Segoe UI", "맑은 고딕", "Malgun Gothic"];
        for name in font_names {
            let wname = to_wide(name);
            let hf = CreateFontW(
                -height_px,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
                PCWSTR(wname.as_ptr()),
            );
            if !hf.is_invalid() {
                return hf;
            }
        }
        HFONT(GetStockObject(DEFAULT_GUI_FONT).0 as *mut _)
    }
}

/// Logical (96-DPI) rect to device pixels.
pub(crate) fn scaled_rect((x, y, w, h): (i32, i32, i32, i32)) -> RECT {
    RECT {
        left: sc(x),
        top: sc(y),
        right: sc(x + w),
        bottom: sc(y + h),
    }
}

pub(crate) unsafe fn draw_rounded_card(
    hdc: HDC,
    rect: &RECT,
    bg: COLORREF,
    border: COLORREF,
    radius: i32,
) {
    unsafe {
        let brush = CreateSolidBrush(bg);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_brush = SelectObject(hdc, brush.into());
        let old_pen = SelectObject(hdc, pen.into());

        let _ = RoundRect(
            hdc,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );

        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush.into());
        let _ = DeleteObject(pen.into());
    }
}

/// Apply the Windows 11 dark title bar and rounded corners to a new window.
pub(crate) unsafe fn apply_window_chrome(hwnd: HWND) {
    unsafe {
        // The theme may have changed: drop cached brushes with it.
        clear_brush_cache();
        refresh_theme();
        let is_dark = theme_is_dark();
        let dark_attr: i32 = if is_dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_attr as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );

        // Windows 11 Rounded Window Corners: DWMWA_WINDOW_CORNER_PREFERENCE (33) = ROUND (2)
        let corner: i32 = 2;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33),
            &corner as *const _ as *const _,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Re-skin native child controls for the current theme. Owner-drawn and
/// static controls follow `ThemeColors` on their own; edits and combos need
/// the system dark-mode class to darken their frames and drop-downs.
pub(crate) unsafe fn apply_control_themes(hwnd: HWND) {
    unsafe {
        let dark = theme_is_dark();
        for spec in SPECS {
            if !matches!(spec.kind, Kind::Edit | Kind::NumberEdit | Kind::Combo) {
                continue;
            }
            if let Ok(h) = GetDlgItem(Some(hwnd), spec.id) {
                let _ = if dark {
                    SetWindowTheme(h, w!("DarkMode_CFD"), PCWSTR::null())
                } else {
                    SetWindowTheme(h, PCWSTR::null(), PCWSTR::null())
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn dark_and_light_themes_differ() {
        let dark = ThemeColors::palette(true);
        let light = ThemeColors::palette(false);
        assert_ne!(dark.bg.0, light.bg.0);
        assert_ne!(dark.text_primary.0, light.text_primary.0);
        assert_ne!(dark.accent.0, light.accent.0);
    }

    /// WCAG contrast ratio of two colors.
    fn contrast(a: COLORREF, b: COLORREF) -> f64 {
        let luminance = |c: COLORREF| {
            let channel = |shift: u32| {
                let v = f64::from((c.0 >> shift) & 0xFF) / 255.0;
                if v <= 0.03928 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * channel(0) + 0.7152 * channel(8) + 0.0722 * channel(16)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn every_text_color_is_readable_on_its_background() {
        for dark in [true, false] {
            let c = ThemeColors::palette(dark);
            for (what, fg, bg) in [
                ("text on window", c.text_primary, c.bg),
                ("text on card", c.text_primary, c.card_bg),
                ("hint on window", c.text_secondary, c.bg),
                ("hint on card", c.text_secondary, c.card_bg),
                ("placeholder in edit", c.text_secondary, c.edit_bg),
                ("tab", c.text_secondary, c.tab_track),
                ("selected tab", c.tab_selected_text, c.tab_selected),
                ("accent text", c.accent_text, c.card_bg),
                ("primary button", c.on_accent, c.accent),
                ("primary button hover", c.on_accent, c.accent_hover),
                ("primary button pressed", c.on_accent, c.accent_pressed),
                ("button hover", c.button_active_text, c.button_hover),
                ("button pressed", c.button_active_text, c.button_pressed),
                ("badge on", c.status_active_fg, c.status_active_bg),
                ("badge paused", c.status_paused_fg, c.status_paused_bg),
                ("notice on card", c.status_paused_fg, c.card_bg),
                ("unsaved on window", c.status_paused_fg, c.bg),
                ("done on card", c.status_active_fg, c.card_bg),
                ("problem on card", c.warn, c.card_bg),
            ] {
                let ratio = contrast(fg, bg);
                assert!(ratio >= 4.5, "{what} (dark {dark}): {ratio:.2}");
            }
        }
    }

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

    #[test]
    fn contrast_palette_keeps_text_readable_on_every_surface() {
        // Whatever contrast theme is active, every surface is the window
        // color and every text the window-text color (no gray-on-gray).
        let c = ThemeColors::system();
        for surface in [c.bg, c.card_bg, c.edit_bg, c.tab_track, c.button_bg] {
            assert_eq!(surface.0, c.bg.0);
        }
        // The highlight color is only ever a background, always with its
        // own text color on top.
        for (fill, text) in [
            (c.tab_selected, c.tab_selected_text),
            (c.button_hover, c.button_active_text),
            (c.button_pressed, c.button_active_text),
        ] {
            assert_eq!((fill.0, text.0), (c.accent.0, c.on_accent.0));
        }
        assert_eq!(c.accent_text.0, c.text_primary.0);
        assert_eq!(c.text_secondary.0, c.text_primary.0);
        assert_eq!(c.status_active_fg.0, c.text_primary.0);
    }
}
