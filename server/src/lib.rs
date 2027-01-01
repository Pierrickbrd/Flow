//! The Flow server. What `main` decides lives here, where a test can reach it.

pub mod api;
pub mod config;
pub mod library;
pub mod names;
pub mod serve;
pub mod store;
pub mod tmdb;
mod token_rule;

pub const VERSION: &str = env!("FLOW_VERSION");
