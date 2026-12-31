use std::{
    cell::RefCell,
    fs::{self, Permissions},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    sync::Arc,
};

use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode, header, request::Builder},
    response::Response,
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

/// What `request` is answered over this media folder.
async fn answer(media: Option<PathBuf>, request: Builder) -> Response {
    let app = api::App {
        library: Arc::new(Library::new(media)),
        log: |line| LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned())),
    };
    api::router(app)
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

/// A request as the application makes it.
fn get(uri: &str) -> Builder {
    Request::get(uri).header(header::HOST, "localhost")
}

async fn bytes(answer: Response) -> Vec<u8> {
    to_bytes(answer.into_body(), 1 << 20)
        .await
        .unwrap()
        .to_vec()
}

/// The status and the body of `GET /videos` over this media folder.
async fn videos(media: Option<PathBuf>) -> (StatusCode, String) {
    let answer = answer(media, get("/videos")).await;
    assert_eq!(answer.headers()[header::CONTENT_TYPE], "application/json");
    let status = answer.status();
    (status, String::from_utf8(bytes(answer).await).unwrap())
}

/// A folder with one film of a hundred bytes, all different, and the address of its file.
fn film() -> (Folder, Vec<u8>, String) {
    let folder = Folder::new();
    let content: Vec<u8> = (0..100).collect();
    fs::write(folder.file("films/a.mkv"), &content).unwrap();
    let address = address(&folder);
    (folder, content, address)
}

/// The address of the file of the one video of this folder.
fn address(folder: &Folder) -> String {
    let listing = Library::new(Some(folder.0.clone())).videos().unwrap();
    format!("/videos/{}/file", listing.videos[0].id)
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

#[tokio::test]
async fn a_file_is_sent_whole_and_byte_for_byte() {
    let (folder, content, address) = film();

    let answer = answer(Some(folder.0.clone()), get(&address)).await;

    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(answer.headers()[header::CONTENT_LENGTH], "100");
    assert_for_this_origin_only(&answer);
    assert_eq!(bytes(answer).await, content);
}

#[tokio::test]
async fn a_part_asked_for_is_the_part_sent() {
    let (folder, content, address) = film();
    let request = get(&address).header(header::RANGE, "bytes=10-19");

    let answer = answer(Some(folder.0.clone()), request).await;

    assert_eq!(answer.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(answer.headers()[header::CONTENT_RANGE], "bytes 10-19/100");
    assert_eq!(answer.headers()[header::CONTENT_LENGTH], "10");
    assert_eq!(bytes(answer).await, content[10..20]);
}

#[tokio::test]
async fn a_part_beyond_the_end_is_a_416() {
    let (folder, _, address) = film();
    let request = get(&address).header(header::RANGE, "bytes=100-");

    let answer = answer(Some(folder.0.clone()), request).await;

    assert_eq!(answer.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(answer.headers()[header::CONTENT_RANGE], "bytes */100");
}

/// The answer to a request for a file that is not to be had.
async fn assert_no_such_video(media: PathBuf, address: &str) {
    let answer = answer(Some(media), get(address)).await;

    assert_eq!(answer.status(), StatusCode::NOT_FOUND, "{address}");
    assert_eq!(bytes(answer).await, br#"{"error":"no such video"}"#);
}

#[tokio::test]
async fn an_identifier_nobody_has_is_a_404() {
    let (folder, ..) = film();

    assert_no_such_video(folder.0.clone(), "/videos/0000000000000000/file").await;
}

#[tokio::test]
async fn a_file_gone_since_the_list_is_a_404() {
    let (folder, _, address) = film();
    folder.file("b.mkv");
    fs::remove_file(folder.0.join("films/a.mkv")).unwrap();

    assert_no_such_video(folder.0.clone(), &address).await;
}

#[tokio::test]
async fn a_path_dressed_as_an_identifier_is_a_404() {
    let (folder, ..) = film();

    assert_no_such_video(folder.0.clone(), "/videos/..%2F..%2Fetc%2Fpasswd/file").await;
}

#[tokio::test]
async fn a_file_of_a_folder_that_cannot_be_read_answers_503() {
    let folder = Folder::new();

    let answer = answer(Some(folder.0.clone()), get("/videos/0/file")).await;

    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(LOGGED.take().len(), 1);
}

/// A browser then gives the answer to no page of another origin, even one it asked without
/// saying so.
fn assert_for_this_origin_only(answer: &Response) {
    assert_eq!(
        answer.headers()["cross-origin-resource-policy"],
        "same-origin"
    );
}

async fn assert_refused(request: Builder) {
    let shown = format!("{:?}", request.headers_ref());

    let answer = answer(None, request).await;

    assert_eq!(answer.status(), StatusCode::FORBIDDEN, "{shown}");
    assert_for_this_origin_only(&answer);
    assert_eq!(
        bytes(answer).await,
        br#"{"error":"this request is refused"}"#
    );
}

async fn assert_answered(request: Builder) {
    let shown = format!("{:?}", request.headers_ref());

    let answer = answer(None, request).await;

    assert_eq!(answer.status(), StatusCode::OK, "{shown}");
    assert_for_this_origin_only(&answer);
}

fn from(host: &str) -> Builder {
    Request::get("/videos").header(header::HOST, host)
}

#[tokio::test]
async fn a_name_that_is_not_an_address_is_refused() {
    for host in [
        "flow",
        "attacker.example",
        "attacker.example:8482",
        "localhost.attacker.example",
        "127.0.0.1.attacker.example",
        "attacker.example@127.0.0.1",
        "127.0.0.1:port",
        "[localhost]",
        "::1",
        "",
    ] {
        assert_refused(from(host)).await;
    }
}

#[tokio::test]
async fn no_host_at_all_is_refused() {
    assert_refused(Request::get("/videos")).await;
}

#[tokio::test]
async fn a_web_page_is_refused() {
    assert_refused(get("/videos").header(header::ORIGIN, "http://localhost")).await;
    for site in ["cross-site", "same-site"] {
        assert_refused(get("/videos").header("sec-fetch-site", site)).await;
    }
    assert_refused(Request::get("/nothing").header(header::HOST, "attacker.example")).await;
}

#[tokio::test]
async fn an_address_typed_in_a_browser_is_answered() {
    for site in ["none", "same-origin"] {
        assert_answered(get("/videos").header("sec-fetch-site", site)).await;
    }
    for host in ["LocalHost:8482", "127.0.0.1", "192.168.1.20:8482"] {
        assert_answered(from(host)).await;
    }
}

#[tokio::test]
async fn an_address_in_brackets_is_answered() {
    for host in ["[::1]:8482", "[::1]"] {
        assert_answered(from(host)).await;
    }
}

#[tokio::test]
async fn a_video_in_a_folder_that_cannot_be_read_is_not_said_to_be_gone() {
    let (folder, _, address) = film();
    folder.file("kept.mkv");
    let films = folder.0.join("films");
    let mode = |mode| fs::set_permissions(&films, Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    // Root, as in a container, reads it all the same: nothing to see there.
    let root = fs::read_dir(&films).is_ok();

    let answer = answer(Some(folder.0.clone()), get(&address)).await;
    mode(0o755);

    if root {
        return;
    }
    assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        bytes(answer).await,
        br#"{"error":"the media folder cannot be read"}"#
    );
    assert_eq!(LOGGED.take(), [r#"could not be looked into: ["films"]"#]);
}
