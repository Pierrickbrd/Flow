use std::sync::Arc;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use flow_server::{VERSION, api, images::Images, library::Library, store::Store};
use tower::ServiceExt;

mod common;
use common::Folder;

async fn get(uri: &str) -> Response {
    let data = Folder::new();
    let app = api::App {
        library: Arc::new(Library::new(None)),
        store: Arc::new(Store::open(&data.0).unwrap()),
        wake: None,
        images: Images::new(std::path::Path::new("")),
        tmdb: None,
        log: |_| {},
    };
    let request = Request::get(uri).header(header::HOST, "localhost");
    api::router(app)
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

#[tokio::test]
async fn health_says_the_server_is_up_and_which_version() {
    let answer = get("/health").await;

    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/json");
    let body = to_bytes(answer.into_body(), 1024).await.unwrap();
    assert_eq!(
        body,
        format!(r#"{{"status":"ok","version":"{VERSION}"}}"#).as_bytes()
    );
}

#[tokio::test]
async fn a_route_the_contract_does_not_have_is_a_404() {
    let answer = get("/nothing").await;

    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
}
