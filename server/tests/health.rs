use std::sync::Arc;

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use flow_server::{VERSION, api, library::Library};
use tower::ServiceExt;

fn router() -> axum::Router {
    api::router(api::App {
        library: Arc::new(Library::new(None)),
        log: |_| {},
    })
}

#[tokio::test]
async fn health_says_the_server_is_up_and_which_version() {
    let answer = router()
        .oneshot(
            Request::get("/health")
                .header(header::HOST, "localhost")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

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
    let answer = router()
        .oneshot(
            Request::get("/nothing")
                .header(header::HOST, "localhost")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
}
