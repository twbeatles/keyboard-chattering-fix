//! Short feedback shown in place of a hint line: "saved", or what is wrong
//! with the value. After a few seconds the line's own text returns.

use std::sync::Mutex;

use windows::Win32::Foundation::HWND;

use super::text::{get_text, set_text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tone {
    Done,
    Problem,
}

struct Entry {
    id: i32,
    tone: Tone,
    ticks: u32,
    /// The line's own text, put back at the end.
    restore: String,
}

/// 500 ms ticks a message stays.
const VISIBLE_TICKS: u32 = 8;

/// Never held while a window is touched: `set_text` repaints the line, and
/// painting asks for [`tone`].
static ACTIVE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

fn begin(list: &mut Vec<Entry>, id: i32, tone: Tone, current: String) {
    match list.iter_mut().find(|e| e.id == id) {
        // Already showing a message: `current` is that message, not the
        // text to go back to.
        Some(e) => {
            e.tone = tone;
            e.ticks = VISIBLE_TICKS;
        }
        None => list.push(Entry {
            id,
            tone,
            ticks: VISIBLE_TICKS,
            restore: current,
        }),
    }
}

/// Count one tick and take out the messages whose time is up.
fn expire(list: &mut Vec<Entry>) -> Vec<(i32, String)> {
    let mut done = Vec::new();
    list.retain_mut(|e| {
        e.ticks = e.ticks.saturating_sub(1);
        if e.ticks == 0 {
            done.push((e.id, std::mem::take(&mut e.restore)));
        }
        e.ticks > 0
    });
    done
}

/// Remember `text` for later if `id` is showing a message right now.
fn defer(list: &mut [Entry], id: i32, text: &str) -> bool {
    match list.iter_mut().find(|e| e.id == id) {
        Some(e) => {
            e.restore = text.to_string();
            true
        }
        None => false,
    }
}

/// How the line `id` is to be colored, while it shows a message.
pub(crate) fn tone(id: i32) -> Option<Tone> {
    let list = ACTIVE.lock().unwrap();
    list.iter().find(|e| e.id == id).map(|e| e.tone)
}

pub(crate) unsafe fn show(hwnd: HWND, id: i32, tone: Tone, text: &str) {
    unsafe {
        let current = get_text(hwnd, id);
        begin(&mut ACTIVE.lock().unwrap(), id, tone, current);
        set_text(hwnd, id, text);
    }
}

/// Change the line's own text without cutting a message short.
pub(crate) unsafe fn write(hwnd: HWND, id: i32, text: &str) {
    unsafe {
        let deferred = defer(&mut ACTIVE.lock().unwrap(), id, text);
        if !deferred {
            set_text(hwnd, id, text);
        }
    }
}

/// End the message on `id` now (the user moved on to something else).
pub(crate) unsafe fn cancel(hwnd: HWND, id: i32) {
    unsafe {
        let restore = {
            let mut list = ACTIVE.lock().unwrap();
            let at = list.iter().position(|e| e.id == id);
            at.map(|i| list.remove(i).restore)
        };
        if let Some(text) = restore {
            set_text(hwnd, id, &text);
        }
    }
}

/// Drop every message (all texts are about to be rewritten).
pub(crate) fn forget_all() {
    ACTIVE.lock().unwrap().clear();
}

pub(crate) unsafe fn tick(hwnd: HWND) {
    unsafe {
        let done = expire(&mut ACTIVE.lock().unwrap());
        for (id, text) in done {
            set_text(hwnd, id, &text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_ends_with_the_latest_own_text_of_the_line() {
        let mut list = Vec::new();
        begin(&mut list, 1, Tone::Done, "hint".into());
        // A second message must not take the first one for the hint.
        begin(&mut list, 1, Tone::Problem, "saved!".into());
        assert_eq!((list.len(), list[0].tone), (1, Tone::Problem));
        // The hint changed meanwhile (timer refresh): shown afterwards.
        assert!(defer(&mut list, 1, "newer hint"));
        assert!(!defer(&mut list, 2, "other line"));
        for _ in 1..VISIBLE_TICKS {
            assert_eq!(expire(&mut list), vec![]);
        }
        assert_eq!(expire(&mut list), vec![(1, "newer hint".to_string())]);
        assert!(list.is_empty());
    }
}
