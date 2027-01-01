use std::{
    cell::RefCell,
    ffi::OsStr,
    fs::{self, Permissions},
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::PathBuf,
    sync::Arc,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header, request::Builder},
    response::Response,
};
use flow_server::{api, images::Images, library::Library, store::Store};
use rusqlite::Connection;
use serde_json::{Value, json};
use tower::ServiceExt;

mod common;
use common::Folder;

thread_local! {
    /// What the routes asked to have written. The test runtime has one thread: the test's.
    static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The routes over this media folder, keeping their data in `data`.
fn routes(media: Option<PathBuf>, data: &Folder) -> Router {
    api::router(api::App {
        library: Arc::new(Library::new(media)),
        store: Arc::new(Store::open(&data.0).unwrap()),
        wake: None,
        images: Images::new(&data.0),
        tmdb: None,
        log: |line| LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned())),
    })
}

/// What `request` is answered over this media folder, nothing kept before.
async fn answer(media: Option<PathBuf>, request: Builder) -> Response {
    let data = Folder::new();
    routes(media, &data)
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap()
}

/// What `PUT` of this body, said to be of this type, is answered.
async fn put(routes: &Router, uri: &str, kind: &str, body: &str) -> (StatusCode, String) {
    let request = Request::put(uri)
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, kind)
        .body(Body::from(body.to_owned()))
        .unwrap();
    said(routes.clone().oneshot(request).await.unwrap()).await
}

async fn said(answer: Response) -> (StatusCode, String) {
    assert_for_this_origin_only(&answer);
    let status = answer.status();
    (status, String::from_utf8(bytes(answer).await).unwrap())
}

/// The progress the list gives for its one video.
async fn kept(routes: &Router) -> Value {
    let request = get("/videos").body(Body::empty()).unwrap();
    let (status, body) = said(routes.clone().oneshot(request).await.unwrap()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    read(&body)["videos"][0]["progress"].clone()
}

const JSON: &str = "application/json";

fn progress(folder: &Folder) -> String {
    address(folder).replace("/file", "/progress")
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
async fn each_video_says_what_its_name_was_recognised_as() {
    let folder = Folder::new();
    for path in [
        "Nowhere (1999).mkv",
        "Tide/Season 1/Tide - S01E02-E03 - Low water.mkv",
        "Tide/Specials/Tide - S00E02.mkv",
        "Tide (2004)/Season 2/Tide - S02E01.mkv",
        "untold.mkv",
    ] {
        folder.file(path);
    }

    let (_, body) = videos(Some(folder.0.clone())).await;

    let mut told: Vec<Value> = read(&body)["videos"].as_array().unwrap().clone();
    for video in &mut told {
        let video = video.as_object_mut().unwrap();
        for field in ["id", "folder", "size"] {
            video.remove(field);
        }
    }
    assert_eq!(
        told,
        [
            json!({"name": "Nowhere (1999)", "kind": "film", "title": "Nowhere", "year": 1999}),
            json!({"name": "untold"}),
            json!({"name": "Tide - S02E01", "kind": "episode", "series": "Tide", "year": 2004,
                   "season": 2, "episode": 1}),
            json!({"name": "Tide - S01E02-E03 - Low water", "kind": "episode", "series": "Tide",
                   "season": 1, "episode": 2, "lastEpisode": 3, "title": "Low water"}),
            json!({"name": "Tide - S00E02", "kind": "episode", "series": "Tide", "season": 0,
                   "episode": 2}),
        ]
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

#[tokio::test]
async fn where_a_video_was_left_is_kept_and_listed() {
    let (folder, ..) = film();
    let (data, address) = (Folder::new(), progress(&folder));
    let routes = routes(Some(folder.0.clone()), &data);
    // Not in the list at all until there is one.
    assert_eq!(kept(&routes).await, Value::Null);

    let body = r#"{"position":100,"duration":1000.5}"#;
    let answered = put(&routes, &address, JSON, body).await;

    assert_eq!(answered, (StatusCode::NO_CONTENT, String::new()));
    let left = json!({"position": 100.0, "duration": 1000.5});
    assert_eq!(kept(&routes).await, left);
    // A few seconds are taken, and change nothing.
    let body = r#"{"position":0,"duration":1000.5}"#;
    let answered = put(&routes, &address, JSON, body).await;
    assert_eq!(answered.0, StatusCode::NO_CONTENT);
    assert_eq!(kept(&routes).await, left);
}

#[tokio::test]
async fn a_position_that_waited_does_not_replace_a_later_one() {
    let (folder, ..) = film();
    let (data, address) = (Folder::new(), progress(&folder));
    let routes = routes(Some(folder.0.clone()), &data);
    let later = r#"{"position":100,"duration":1000}"#;
    put(&routes, &address, JSON, later).await;

    let waited = r#"{"position":200,"duration":1000,"age":3600}"#;
    let answered = put(&routes, &address, JSON, waited).await;

    assert_eq!(answered.0, StatusCode::NO_CONTENT);
    let left = json!({"position": 100.0, "duration": 1000.0});
    assert_eq!(kept(&routes).await, left);
}

#[tokio::test]
async fn what_is_not_a_progress_is_refused_and_nothing_is_written() {
    let (folder, ..) = film();
    let (data, address) = (Folder::new(), progress(&folder));
    let routes = routes(Some(folder.0.clone()), &data);
    let good = r#"{"position":100,"duration":1000}"#;
    put(&routes, &address, JSON, good).await;
    let long = format!("{good}{}", " ".repeat(1024));

    for (kind, body, status) in [
        (JSON, r#"{"position":-1,"duration":1000}"#, 400),
        (JSON, r#"{"position":1001,"duration":1000}"#, 400),
        (JSON, r#"{"position":0,"duration":0}"#, 400),
        (JSON, r#"{"position":50,"duration":1e999}"#, 400),
        (JSON, r#"{"position":NaN,"duration":1000}"#, 400),
        (JSON, r#"{"position":"50","duration":1000}"#, 400),
        (JSON, r#"{"position":50}"#, 400),
        (JSON, r#"{"position":50,"duration":1000,"age":-1}"#, 400),
        (JSON, r#"{"position":50,"duration":1000,"age":1.5}"#, 400),
        (JSON, r#"{"position":50,"duration":1000,"age":1e999}"#, 400),
        (JSON, "", 400),
        (JSON, "[100,1000]", 400),
        (JSON, long.as_str(), 413),
        // What a page of another origin may send without asking.
        ("text/plain", good, 415),
        ("application/x-www-form-urlencoded", good, 415),
    ] {
        let answered = put(&routes, &address, kind, body).await;

        let refused = r#"{"error":"this is not a progress"}"#.to_owned();
        let status = StatusCode::from_u16(status).unwrap();
        assert_eq!(answered, (status, refused), "{kind} {body}");
    }
    assert_eq!(kept(&routes).await["position"], 100.0);
}

#[tokio::test]
async fn a_progress_for_no_video_is_a_404() {
    let (folder, ..) = film();
    let data = Folder::new();
    let routes = routes(Some(folder.0.clone()), &data);
    let body = r#"{"position":100,"duration":1000}"#;

    let answered = put(&routes, "/videos/0000000000000000/progress", JSON, body).await;

    let gone = r#"{"error":"no such video"}"#.to_owned();
    assert_eq!(answered, (StatusCode::NOT_FOUND, gone));
    assert!(
        Store::open(&data.0)
            .unwrap()
            .all(&Default::default())
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_progress_for_a_folder_that_cannot_be_read_is_a_503_not_a_404() {
    let (folder, data) = (Folder::new(), Folder::new());
    let routes = routes(Some(folder.0.clone()), &data);
    let body = r#"{"position":100,"duration":1000}"#;

    // What cannot be an identifier is turned away before the folder is read.
    for id in ["0", "000000000000000g", "0000000000000000f"] {
        let uri = format!("/videos/{id}/progress");
        let answered = put(&routes, &uri, JSON, body).await;
        assert_eq!(answered.0, StatusCode::NOT_FOUND, "{id}");
    }
    assert!(LOGGED.with_borrow(Vec::is_empty));

    let uri = "/videos/0000000000000000/progress";
    let answered = put(&routes, uri, JSON, body).await;

    assert_eq!(answered.0, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(LOGGED.take().len(), 1);
}

#[tokio::test]
async fn a_database_that_fails_answers_503_and_says_why() {
    let (folder, ..) = film();
    let (data, address) = (Folder::new(), progress(&folder));
    let routes = routes(Some(folder.0.clone()), &data);
    Connection::open(data.0.join("flow.db"))
        .unwrap()
        .execute_batch("DROP TABLE progress")
        .unwrap();

    let body = r#"{"position":100,"duration":1000}"#;
    let written = put(&routes, &address, JSON, body).await;
    let request = get("/videos").body(Body::empty()).unwrap();
    let listed = said(routes.clone().oneshot(request).await.unwrap()).await;

    let failed = r#"{"error":"the progress database, flow.db in the data folder, cannot be read or written"}"#
        .to_owned();
    for answered in [written, listed] {
        assert_eq!(answered, (StatusCode::SERVICE_UNAVAILABLE, failed.clone()));
    }
    let logged = LOGGED.take();
    assert!(
        logged.len() == 4 && logged.iter().all(|line| line.contains("progress")),
        "{logged:?}"
    );
}

#[tokio::test]
async fn a_table_of_videos_that_fails_is_logged_and_the_videos_are_still_sent() {
    let (folder, _, address) = film();
    let data = Folder::new();
    let routes = routes(Some(folder.0.clone()), &data);
    Connection::open(data.0.join("flow.db"))
        .unwrap()
        .execute_batch("DROP TABLE videos")
        .unwrap();

    for uri in [address.as_str(), "/videos"] {
        let request = get(uri).body(Body::empty()).unwrap();
        let answer = routes.clone().oneshot(request).await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK, "{uri}");
    }
    let logged = LOGGED.take();
    assert!(
        logged.len() == 3
            && logged
                .iter()
                .all(|line| line.contains("no such table: videos")),
        "{logged:?}"
    );
}

#[tokio::test]
async fn a_table_that_cannot_be_written_does_not_keep_the_videos_from_being_sent() {
    let (folder, _, address) = film();
    let data = Folder::new();
    let routes = routes(Some(folder.0.clone()), &data);
    Connection::open(data.0.join("flow.db"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refused BEFORE INSERT ON videos
             BEGIN SELECT RAISE(ABORT, 'disk full'); END",
        )
        .unwrap();

    let (status, body) = sent(&routes, "/videos").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(read(&body)["videos"][0]["name"], "a");
    let part = get(&address).header(header::RANGE, "bytes=10-19");
    let answer = routes.clone().oneshot(part.body(Body::empty()).unwrap());
    assert_eq!(answer.await.unwrap().status(), StatusCode::PARTIAL_CONTENT);
    // Positions are another table.
    let body = r#"{"position":100,"duration":1000}"#;
    let address = address.replace("/file", "/progress");
    let (status, _) = put(&routes, &address, JSON, body).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(kept(&routes).await["position"], 100.0);

    let logged = LOGGED.take();
    assert!(
        logged.len() == 4 && logged.iter().all(|line| line.contains("disk full")),
        "{logged:?}"
    );
}

#[tokio::test]
async fn a_skipped_folder_whose_name_is_not_utf8_is_still_said() {
    let folder = Folder::new();
    folder.file("a.mkv");
    let name = OsStr::from_bytes(b"caf\xe9");
    let film = folder.file(PathBuf::from(name).join("b.mkv"));
    let data = Folder::new();
    let routes = routes(Some(folder.0.clone()), &data);
    sent(&routes, "/videos").await;
    fs::remove_file(film).unwrap();

    let (_, list) = sent(&routes, "/videos").await;

    assert_eq!(read(&list)["skipped"], json!(["caf\u{fffd}"]));
}

#[tokio::test]
async fn a_web_page_cannot_write_a_progress() {
    let (folder, ..) = film();
    let (data, address) = (Folder::new(), progress(&folder));
    let request = Request::put(&address)
        .header(header::HOST, "localhost")
        .header(header::ORIGIN, "http://attacker.example")
        .header(header::CONTENT_TYPE, JSON)
        .body(Body::from(r#"{"position":100,"duration":1000}"#))
        .unwrap();

    let answer = routes(Some(folder.0.clone()), &data)
        .oneshot(request)
        .await
        .unwrap();

    assert_eq!(answer.status(), StatusCode::FORBIDDEN);
    assert!(
        Store::open(&data.0)
            .unwrap()
            .all(&Default::default())
            .unwrap()
            .is_empty()
    );
}

/// What is answered for this file, once the videos have been listed.
async fn sent(routes: &Router, address: &str) -> (StatusCode, String) {
    let request = get(address).body(Body::empty()).unwrap();
    said(routes.clone().oneshot(request).await.unwrap()).await
}

#[tokio::test]
async fn a_video_listed_before_is_sent_without_reading_the_folder_again() {
    let folder = Folder::new();
    folder.file("films/a.mkv");
    let (data, address) = (Folder::new(), address(&folder));
    let routes = routes(Some(folder.0.clone()), &data);
    sent(&routes, "/videos").await;
    // A new reading would see this one.
    folder.file("films/b.mkv");

    let answered = sent(&routes, &address).await;

    assert_eq!(answered, (StatusCode::OK, "film".to_owned()));
    let count = "SELECT count(*) FROM videos";
    let database = Connection::open(data.0.join("flow.db")).unwrap();
    let known: i64 = database.query_row(count, [], |row| row.get(0)).unwrap();
    assert_eq!(known, 1);
}

#[tokio::test]
async fn a_video_listed_before_and_gone_is_looked_for_again() {
    let folder = Folder::new();
    let film = folder.file("films/a.mkv");
    folder.file("b.mkv");
    let data = Folder::new();
    let listing = Library::new(Some(folder.0.clone())).videos().unwrap();
    let address = format!("/videos/{}/file", listing.videos[1].id);
    let routes = routes(Some(folder.0.clone()), &data);
    sent(&routes, "/videos").await;

    // Its folder is left empty, as an unmounted disk is.
    fs::remove_file(&film).unwrap();
    let (status, body) = sent(&routes, &address).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(LOGGED.take(), [r#"could not be looked into: ["films"]"#]);
    let (_, list) = sent(&routes, "/videos").await;
    assert_eq!(read(&list)["skipped"], json!(["films"]));

    // A link to a file outside is not the video.
    let outside = Folder::new();
    symlink(outside.file("secret.mkv"), &film).unwrap();
    for address in [&address, &address.replace("/file", "/progress")] {
        let body = r#"{"position":100,"duration":1000}"#;
        let (status, _) = if address.ends_with("/file") {
            sent(&routes, address).await
        } else {
            put(&routes, address, JSON, body).await
        };
        assert_eq!(status, StatusCode::NOT_FOUND, "{address}");
    }
}

#[tokio::test]
async fn a_video_renamed_is_listed_where_it_was_left() {
    let (folder, ..) = film();
    let (data, address) = (Folder::new(), progress(&folder));
    let routes = routes(Some(folder.0.clone()), &data);
    let body = r#"{"position":100,"duration":1000}"#;
    put(&routes, &address, JSON, body).await;

    let films = folder.0.join("films");
    fs::rename(films.join("a.mkv"), films.join("b.mkv")).unwrap();

    assert_eq!(kept(&routes).await["position"], 100.0);
}

#[tokio::test]
async fn each_list_wakes_what_completes_it_without_waiting_for_it() {
    let (media, data) = (Folder::new(), Folder::new());
    media.file("a.mkv");
    let (wake, wakes) = std::sync::mpsc::sync_channel(1);
    let routes = api::router(api::App {
        library: Arc::new(Library::new(Some(media.0.clone()))),
        store: Arc::new(Store::open(&data.0).unwrap()),
        wake: Some(wake),
        images: Images::new(&data.0),
        tmdb: None,
        log: |_| {},
    });

    // Twice: the second finds the wake already there, and answers all the same.
    for _ in 0..2 {
        let request = get("/videos").body(Body::empty()).unwrap();
        let (status, _) = said(routes.clone().oneshot(request).await.unwrap()).await;
        assert_eq!(status, StatusCode::OK);
    }

    assert_eq!(wakes.try_iter().count(), 1);
}
