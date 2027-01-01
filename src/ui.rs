//! Native Win32 presentation layer.
//!
//! - `layout`: declarative control table (page, rect, text) and page state
//! - `ids`: control IDs, menu command IDs, private window messages
//! - `state`: UI-owned state (active language, last saved settings)
//! - `text`: control text helpers and full-window retranslation
//! - `widgets`: painting of toggles, buttons, tabs, status pill, wrapped text
//!   (`state`/`subclass`/`draw`)
//! - `flash`: short "saved"/"wrong value" feedback in a hint line
//! - `cue`: readable edit placeholders in the dark theme
//! - `tooltip`: tooltip of the status pill
//! - `acc`: names of unlabeled controls for assistive tools
//! - `stats`: Home statistics refreshed on the 500 ms timer
//! - `history`: History tab (event log and per-key summary list view)
//! - `keys`: virtual-key names and the key filter
//! - `keys_page`: Keys & mouse tab (mouse switch, per-key windows, advice)
//! - `commands`: actions shared by the menu bar, tray, and buttons
//!   (`window`/`protection`/`cleaning`/`trends`/`shell`; dispatch in `mod`)
//! - `menu`: window menu bar
//! - `tray`: system-tray icon, tooltip, balloon, and context menu
//! - `dialog`: modal dialogs owned by the main window
//! - `diag`: diagnostic file log (the GUI has no console)
//! - `files`: File menu (history CSV export, settings export/import)
//! - `foreground`: pause for listed/full-screen apps, elevated-window notice
//!   (pure `rules`, UI-thread `state`, Win32 `probe`)
//! - `hotkeys`: global hotkeys (`parse` pure + `capture` subclassing +
//!   `register`)
//! - `watchdog`: restarts the hook when the OS dropped it
//! - `elevation`: run as administrator, elevated sign-in task
//! - `update`: release-update flow (worker thread + prompts)
//! - `settings_form`: load/validate/persist/apply for the settings tabs
//! - `paint`: theme colors, fonts, and card-background painting
//!   (`theme`/`detection`/`brushes`/`fonts`/`chrome`)
//! - `controls`: Win32 control factory for window construction
//! - `window`: message dispatch, window lifecycle, teardown
//!
//! Only the window entry points are re-exported; every other module talks
//! to its siblings through `super::`, keeping the Win32 surface contained.

mod acc;
mod commands;
mod controls;
mod cue;
mod diag;
mod dialog;
mod elevation;
mod files;
mod flash;
mod foreground;
mod history;
mod hotkeys;
pub(crate) mod ids;
mod keys;
mod keys_page;
mod layout;
mod menu;
mod paint;
mod settings_form;
mod state;
mod stats;
mod text;
mod tooltip;
mod tray;
mod update;
mod watchdog;
mod widgets;
mod window;

pub(crate) use dialog::show_hook_failed;
pub(crate) use foreground::self_elevated;
pub(crate) use window::{create_window, pre_translate, show_initial};
