//! Core TUI application layer.
//!
//! Contains application state, keyboard handlers, background task management,
//! and UI rendering logic.

pub mod background;
pub mod handlers;
pub mod state;
pub mod theme;
pub mod ui;

pub use background::*;
pub use handlers::{handle_key_event, HandleResult};
pub use state::*;
pub use theme::{Palette, ThemeMode};
pub use ui::*;
