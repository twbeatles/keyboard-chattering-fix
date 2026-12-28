//! Keys tab (per-key windows, mouse switch, threshold advice).
mod actions;
mod model;
mod table;
#[cfg(test)]
mod tests;
pub(crate) use actions::{
    apply_all_suggestions, apply_mouse_threshold, apply_override, apply_repeat_cap,
    clear_key_stats, clear_override, compare_finish, compare_running, compare_start,
    on_combo_changed, on_enter, on_mouse_toggled, on_notify, on_repeat_toggled, on_wheel_toggled,
    select_key, show_repeat_keys, toggle_repeat_key,
};
pub(crate) use table::{apply_language, apply_theme, init, invalidate, refresh, refresh_home};
