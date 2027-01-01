//! Scaled UI fonts.
//!
//! Single Responsibility: creating the per-role fonts once (after
//! `layout::set_dpi`) and mapping control roles to them.

use std::sync::OnceLock;

use windows::{Win32::Graphics::Gdi::*, core::PCWSTR};

use super::super::{
    layout::{Kind, sc},
    text::to_wide,
};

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
