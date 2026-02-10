//! Communication layer for the PowerFixer server.
//!
//! Provides HTTP client, WebSocket connectivity, and type definitions for
//! agent management, task tracking, and real-time status updates.

pub mod client;
pub mod types;
pub mod websocket;
pub mod ws_types;

pub use client::AgentClient;
pub use types::*;
pub use websocket::{spawn_ws_client, WsEvent};
pub use ws_types::*;
