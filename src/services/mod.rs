//! External service integrations (GitHub, Slack).
//!
//! Provides wrappers around the GitHub CLI and Slack API for issue management
//! and team communication.

pub mod github;
pub mod slack;

pub use github::*;
pub use slack::*;
