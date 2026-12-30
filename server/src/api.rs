//! The routes of `contract/openapi.yaml`.

use axum::{Router, http::header, response::IntoResponse, routing::get};

pub fn router() -> Router {
    Router::new().route("/health", get(health))
}

async fn health() -> impl IntoResponse {
    // The version comes from VERSION, checked by build.rs: nothing in it needs escaping.
    (
        [(header::CONTENT_TYPE, "application/json")],
        format!(r#"{{"status":"ok","version":"{}"}}"#, crate::VERSION),
    )
}
