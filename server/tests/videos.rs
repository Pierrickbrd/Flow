use std::{cell::RefCell, path::PathBuf, sync::Arc};

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use flow_server::{api, library::Library};
use serde_json::{Value, json};
use tower::ServiceExt;

mod common;
use common::Folder;

thread_local! {
    /// What the routes asked to have written. The test runtime has one thread: the test's.
    static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The status and the body of `GET /videos` over this media folder.
async fn videos(media: Option<PathBuf>) -> (StatusCode, String) {
    let app = api::App {
        library: Arc::new(Library::new(media)),
        log: |line| LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned())),
    };
    let answer = api::router(app)
        .oneshot(Request::get("/videos").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/json");
    let status = answer.status();
    let body = to_bytes(answer.into_body(), 4096).await.unwrap();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

fn read(body: &str) -> Value {
    serde_json::from_str(body).unwrap()
}

#[tokio::test]
async fn the_videos_are_listed_as_the_contract_says() {
    let folder = Folder::new();
    folder.file("films/a.mkv");

    let (status, body) = videos(Some(folder.0.clone())).await;

    assert_eq!(status, StatusCode::OK);
    let id = Library::new(Some(folder.0.clone()))
        .videos()
        .unwrap()
        .videos
        .remove(0)
        .id;
    assert_eq!(
        read(&body),
        json!({"videos": [{"id": id, "name": "a", "folder": "films", "size": 4}], "skipped": []})
    );
}

#[tokio::test]
async fn without_a_media_folder_the_list_is_empty() {
    let (status, body) = videos(None).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(read(&body), json!({"videos": [], "skipped": []}));
}

#[tokio::test]
async fn a_folder_that_cannot_be_read_answers_503_and_says_why() {
    let folder = Folder::new();

    let (status, body) = videos(Some(folder.0.clone())).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        read(&body),
        json!({"error": "the media folder was not found or is empty"})
    );
    assert_eq!(LOGGED.take(), ["empty folder, or disk not mounted"]);
}

#[tokio::test]
async fn a_missing_folder_answers_503_without_its_path() {
    let folder = Folder::new();

    let (status, body) = videos(Some(folder.0.join("gone"))).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        r#"{"error":"the media folder was not found or is empty"}"#
    );
    assert_eq!(LOGGED.take().len(), 1);
}

#[tokio::test]
async fn the_path_on_disk_is_not_in_the_answer() {
    let folder = Folder::new();
    folder.file("films/a.mkv");

    let (_, body) = videos(Some(folder.0.clone())).await;

    assert!(!body.contains(folder.0.to_str().unwrap()), "{body}");
    assert!(!body.contains("path"), "{body}");
}
