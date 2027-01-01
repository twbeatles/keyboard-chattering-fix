//! Theme color palettes.
//!
//! Single Responsibility: the [`ThemeColors`] palettes and the static-role
//! color mapping. Detection/caching lives in sibling modules.

use windows::Win32::{Foundation::COLORREF, Graphics::Gdi::*};

use super::detection::high_contrast;
use crate::ui::layout::Kind;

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

#[cfg(test)]
mod tests {
    use super::*;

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
