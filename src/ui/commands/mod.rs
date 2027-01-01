//! User commands shared by the menu bar, the tray menu, and buttons.
//!
//! Every entry point resolves to a `MENU_*` id and lands in [`run`], so a
//! feature reachable from three places has exactly one implementation.
//!
//! SOLID split (Single Responsibility + Open/Closed):
//!
//! - [`window`] — show / hide to tray.
//! - [`protection`] — protection on/off and timed pause.
//! - [`cleaning`] — cleaning mode and its countdown/expiry.
//! - [`trends`] — trend-watch throttle and balloons.
//! - [`shell`] — folder/URL launching on a worker thread.
//!
//! This module only dispatches `MENU_*` ids (DIP: it depends on the small
//! submodules above, not on Win32 details), so a new command adds a focused
//! submodule instead of growing a god file.

pub(crate) mod cleaning;
pub(crate) mod protection;
pub(crate) mod shell;
pub(crate) mod trends;
pub(crate) mod window;

pub(crate) use cleaning::{cleaning_tick, set_cleaning};
pub(crate) use protection::{pause_for, pause_tick, set_protection};
pub(crate) use trends::trends_tick;
pub(crate) use window::{hide_to_tray, show_window};

use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

use self::shell::shell_open;
use super::{
    dialog::{msg_box, show_about},
    elevation, files, foreground, history,
    ids::*,
    keys_page,
    settings_form::{confirm_unsaved, persist_live},
    state::{SAVED, current_lang},
    stats::update_stats,
    update::spawn_update_check,
};
use crate::{app::state::SHARED, config, i18n::strings};

pub(crate) unsafe fn run(hwnd: HWND, cmd: usize) {
    unsafe {
        let s = strings(current_lang());
        match cmd {
            MENU_SHOW => show_window(hwnd),
            // Unsaved Settings edits are asked about first (keep editing = stay).
            MENU_HIDE if confirm_unsaved(hwnd) => hide_to_tray(hwnd),
            // While paused for a set time, the toggle (pill, hotkey, menu)
            // resumes instead of switching protection off.
            MENU_TOGGLE => set_protection(
                hwnd,
                foreground::timed_pause_active() || !protection::protection_on(),
            ),
            MENU_PAUSE_15 => pause_for(hwnd, 15),
            MENU_PAUSE_60 => pause_for(hwnd, 60),
            // `--resume`: on again even if it was off (that is what
            // "resume" means), and a timed pause ends with it.
            MENU_RESUME => set_protection(hwnd, true),
            MENU_CLEANING => set_cleaning(hwnd, true),
            MENU_RESET_STATS => {
                let answer = msg_box(
                    hwnd,
                    s.reset_stats_btn,
                    s.reset_confirm,
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                );
                if answer == IDYES {
                    if let Some(g) = SHARED.get() {
                        g.lock().unwrap().debouncer.reset_stats();
                    }
                    // Day history is statistics too: a reset starts the
                    // trend watch over instead of mixing eras.
                    if let Some(saved) = SAVED.get() {
                        let mut saved = saved.lock().unwrap();
                        saved.day_history.clear();
                        saved.alerted.clear();
                    }
                    persist_live();
                    update_stats(hwnd);
                    history::refresh(hwnd, true);
                }
            }
            MENU_CLEAR_LOG => {
                if let Some(g) = SHARED.get() {
                    g.lock().unwrap().debouncer.clear_log();
                }
                history::refresh(hwnd, true);
            }
            MENU_OPEN_CPL => {
                let _ = std::process::Command::new("control.exe")
                    .arg("keyboard")
                    .spawn();
            }
            MENU_OPEN_CONFIG => {
                if let Some(dir) = config::config_path().parent() {
                    let _ = std::fs::create_dir_all(dir);
                    shell_open(dir.to_string_lossy().into_owned());
                }
            }
            MENU_UPDATE => spawn_update_check(hwnd),
            MENU_HOMEPAGE => shell_open(config::HOMEPAGE_URL.to_string()),
            MENU_ABOUT => show_about(hwnd),
            MENU_EXPORT_HISTORY => files::export_history(hwnd),
            MENU_EXPORT_SETTINGS => files::export_settings(hwnd),
            MENU_IMPORT_SETTINGS => files::import_settings(hwnd),
            MENU_COMPARE_START => keys_page::compare_start(hwnd),
            MENU_COMPARE_FINISH => keys_page::compare_finish(hwnd),
            MENU_RUN_ELEVATED => elevation::relaunch_elevated(hwnd),
            MENU_ELEVATED_AUTOSTART => elevation::toggle_task(hwnd),
            MENU_EXIT if confirm_unsaved(hwnd) => {
                let _ = DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}
