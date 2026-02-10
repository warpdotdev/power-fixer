//! PowerFixer TUI - A terminal interface for GitHub issue triage with AI agent support.
//!
//! This crate provides the client-side TUI application that connects to a PowerFixer server
//! for managing GitHub issues, launching AI agents, and coordinating triage workflows.

pub mod app;
pub mod auth;
pub mod commands;
pub mod config;
pub mod features;
pub mod server;
pub mod services;
pub mod utils;
