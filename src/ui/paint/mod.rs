//! Look and feel: theme colors, system dark-mode detection, font cache,
//! and card-background painting.
//!
//! SOLID split (Single Responsibility):
//!
//! - [`theme`] — [`ThemeColors`](theme::ThemeColors) palettes and static
//!   role colors, with contrast tests.
//! - [`detection`] — cached system dark-mode / contrast lookup.
//! - [`brushes`] — cached GDI brushes for `WM_CTLCOLOR*` handlers.
//! - [`fonts`] — scaled per-role fonts created once.
//! - [`chrome`] — window frame, control themes, and card painting.

pub(crate) mod brushes;
pub(crate) mod chrome;
pub(crate) mod detection;
pub(crate) mod fonts;
pub(crate) mod theme;

pub(crate) use brushes::cached_brush;
pub(crate) use chrome::{
    apply_control_themes, apply_window_chrome, draw_rounded_card, scaled_rect,
};
pub(crate) use detection::theme_is_dark;
// `create_font`/`font_spec` are test-only (`layout::tests`), but stay on the
// façade so the pre-split `paint::` paths keep working.
#[allow(unused_imports)]
pub(crate) use fonts::{create_font, font_for, font_spec};
pub(crate) use theme::{ThemeColors, static_colors};
