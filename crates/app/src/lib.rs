//! The parts of the app that do not depend on the interface. The executable (`src/main.rs`) connects the Slint interface to them.
//!
//! - [`controller`]: the interface logic (timer screen, tasks, history, settings, confirmation, undo, notices, keyboard cursor).
//! - [`keymap`]: the standard-key and Vim-key tables and key handling. The keyboard shortcuts screen is built from these tables too.
//! - [`prefs`]: interface settings (theme, Vim keys, close behavior, notification sound, button click sound).
//! - [`float`]: placement of the floating timer window. [`command`]: command palette parsing. [`colors`]: mode colors and custom colors.
//! - [`fade`]: the blended color shown while the mode changes.
//! - [`import`]: carrying over the data saved before the app was renamed.
//! - [`presence`]: the content sent as the Discord Rich Presence activity.
//! - [`update`]: the update notice.
//! - [`text`]: interface text that contains values (D-07). Fixed text is in `ui/strings.slint`.

pub mod colors;
pub mod command;
pub mod controller;
pub mod fade;
pub mod float;
pub mod import;
pub mod keymap;
pub mod prefs;
pub mod presence;
pub mod text;
pub mod update;

pub use controller::{ClickRequest, CloseOutcome, Cmd, Controller, KeyOutcome, Page, SoundRequest, View};
