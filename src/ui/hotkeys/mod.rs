//! Global hotkeys: toggle protection and start cleaning mode from anywhere.
//!
//! The settings keep the text the user typed (`Ctrl+Alt+F12`); parsing is
//! pure and unit-tested, registration happens on the UI thread at startup
//! and after every save. `WM_HOTKEY` lands in `commands::run`.
//!
//! The two hotkey fields record a key combination as it is pressed
//! ([`parse::capture`], [`capture::install_capture`]) instead of asking the
//! user to spell it: typing `Ctrl+Alt+P` by hand was the main source of
//! "hotkey not recognized" errors.
//!
//! SOLID split (Single Responsibility):
//!
//! - [`parse`] — pure text parsing and key-press classification, with tests.
//! - [`capture`] — Win32 edit-field subclassing for live key capture.
//! - [`register`] — OS hotkey registration and active-label state.

pub(crate) mod capture;
pub(crate) mod parse;
pub(crate) mod register;

pub(crate) use capture::install_capture;
pub(crate) use register::{apply, cleaning_label, toggle_label};
