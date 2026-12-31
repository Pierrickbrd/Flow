//! The Flow server. What `main` decides lives here, where a test can reach it.

pub mod api;
pub mod config;
pub mod library;
pub mod serve;

pub const VERSION: &str = env!("FLOW_VERSION");
