//! Controls painted by us: toggle switches, push buttons, tabs, the status
//! pill, and multi-line text.
//!
//! Native themed checkboxes ignore `WM_CTLCOLORSTATIC` text colors, so in
//! dark mode their labels turn black on gray. Drawing these few controls
//! ourselves keeps both themes consistent and lets the toggles look like
//! Windows 11 switches.
//!
//! Only the looks are ours. Toggles are real check boxes and tabs real
//! radio buttons whose `WM_PAINT` is handled in a subclass, so assistive
//! tools read their state and arrow keys step through the tabs; push buttons
//! are `BS_OWNERDRAW` and wrapped text is `SS_OWNERDRAW` (`WM_DRAWITEM`).
//!
//! SOLID split (Single Responsibility):
//!
//! - [`state`] — toggle/tab state and protection/notice flags, with tests.
//! - [`subclass`] — button subclassing for hover tracking and paint routing.
//! - [`draw`] — the owner-draw painters (`WM_DRAWITEM` entry [`draw::draw_item`]).

pub(crate) mod draw;
pub(crate) mod state;
pub(crate) mod subclass;

pub(crate) use draw::{draw_item, wrap_flags};
pub(crate) use state::{
    flip_toggle, get_toggle, repaint, set_home_notice, set_protection_on, set_toggle, sync_tabs,
};
pub(crate) use subclass::install_buttons;
