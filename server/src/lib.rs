//! The Flow server. What `main` decides lives here, where a test can reach it.

pub mod api;
pub mod config;
pub mod credits;
pub mod document;
pub mod enrich;
pub mod images;
pub mod library;
pub mod markers;
pub mod matching;
pub mod names;
pub mod serve;
pub mod store;
pub mod tmdb;
mod token_rule;
pub mod view;

pub const VERSION: &str = env!("FLOW_VERSION");
