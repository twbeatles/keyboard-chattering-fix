//! Shell launching on a worker thread.
//!
//! Single Responsibility: opening a folder or URL without freezing the
//! message loop. `ShellExecuteW` can take seconds, and the shell requires
//! COM on the calling thread.

use windows::{
    Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    core::{PCWSTR, w},
};

use crate::ui::text::to_wide;

/// Open a folder or URL with the shell on a worker thread: `ShellExecuteW`
/// can take seconds (cold browser or Explorer start), which must not freeze
/// the window (G7). The shell requires COM on the calling thread.
pub(super) fn shell_open(target: String) {
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    std::thread::spawn(move || unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let t = to_wide(&target);
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(t.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        if com.is_ok() {
            CoUninitialize();
        }
    });
}
