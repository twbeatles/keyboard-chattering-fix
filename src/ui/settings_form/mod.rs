//! Settings tab (form load/save, autosave, sound preview).
mod fields;
mod persist;
mod save;
mod sound;
#[cfg(test)]
mod tests;
pub(crate) use fields::{has_unsaved_changes, load_into_form, mark_dirty, tick, unsaved_on};
pub(crate) use persist::{
    autosave_tick, note_update_checked, persist_live, set_key_override, set_key_overrides,
    set_mouse_filter, set_mouse_threshold, set_repeat_tap, set_wheel_filter,
};
pub(crate) use save::{confirm_unsaved, on_save};
pub(crate) use sound::{browse_sound, on_language_changed, preview_sound};
