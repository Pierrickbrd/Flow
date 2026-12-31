//! The routes of `contract/openapi.yaml`.

use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr},
    path::Path,
    sync::Arc,
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{self, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use serde_json::json;
use tokio::sync::Semaphore;
use tower_http::services::ServeFile;

use crate::library::Library;

#[derive(Clone)]
pub struct App {
    pub library: Arc<Library>,
    /// Writes what the caller is not told. Given by `main`, the only one that prints.
    pub log: fn(&str),
}

/// A reading of the folder holds every name of it in memory: however many ask, only so many
/// go on at once, the others wait.
const WALKS_AT_ONCE: usize = 2;
static WALKS: Semaphore = Semaphore::const_new(WALKS_AT_ONCE);
/// For a free place and the reading together: a dead disk holds both for ever.
const WAIT: Duration = Duration::from_secs(30);

pub fn router(app: App) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/videos", get(videos))
        .route("/videos/{id}/file", get(file))
        // Last, so that it stands before every route and the 404 of those there are not.
        .layer(middleware::from_fn(guard))
        .with_state(app)
}

/// The server has no access control yet. What keeps a stranger's web page from reading it: a
/// browser says which name it used to get here and, over loopback or https only, where the
/// request comes from. Over plain http on the network a tag of that page (`<video>`, `<img>`)
/// sends neither: the header put on every answer is what makes the browser withhold it.
async fn guard(request: Request, next: Next) -> Response {
    let mut answer = if from_the_application_or_the_address_bar(request.headers()) {
        next.run(request).await
    } else {
        failure(StatusCode::FORBIDDEN, "this request is refused")
    };
    answer.headers_mut().insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    answer
}

fn from_the_application_or_the_address_bar(headers: &HeaderMap) -> bool {
    let host = headers
        .get(header::HOST)
        .and_then(|host| host.to_str().ok());
    let site = headers.get("sec-fetch-site").map(|site| site.as_bytes());
    host.is_some_and(names_an_address)
        && !headers.contains_key(header::ORIGIN)
        && matches!(site, None | Some(b"none" | b"same-origin"))
}

/// `localhost` or an IP address, with or without a port. Any other name may be one a stranger
/// has pointed at this machine.
fn names_an_address(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.parse::<u16>().is_ok() => name,
        _ => host,
    };
    name.eq_ignore_ascii_case("localhost")
        || name.parse::<Ipv4Addr>().is_ok()
        || name
            .strip_prefix('[')
            .and_then(|name| name.strip_suffix(']'))
            .is_some_and(|name| name.parse::<Ipv6Addr>().is_ok())
}

async fn health() -> impl IntoResponse {
    Json(json!({"status": "ok", "version": crate::VERSION}))
}

async fn videos(State(app): State<App>) -> Response {
    match blocking(&WALKS, WAIT, app.log, move || app.library.videos()).await {
        Ok(listing) => Json(listing).into_response(),
        Err(answer) => answer,
    }
}

async fn file(
    State(app): State<App>,
    extract::Path(id): extract::Path<String>,
    request: Request,
) -> Response {
    match blocking(&WALKS, WAIT, app.log, move || app.library.find(&id)).await {
        Ok(Some(video)) => send(app.log, WAIT, &video.path, request).await,
        Ok(None) => no_such_video(),
        Err(answer) => answer,
    }
}

/// The file, whole or the part asked for. Its length is that of the file opened here, not of
/// the one listed. A disk may die in between: it has `wait` to open it.
async fn send(log: fn(&str), wait: Duration, path: &Path, request: Request) -> Response {
    // shortcut: a file or a folder swapped for a link between the listing and this opening is
    // followed; it takes write access to the media folder. To close before that folder is
    // shared with anyone less trusted than the server, by opening beneath it (`openat2`).
    let opening = tokio::time::timeout(wait, ServeFile::new(path).try_call(request));
    match opening.await.unwrap_or_else(|late| Err(late.into())) {
        Ok(answer) => answer.into_response(),
        Err(error) => match error.kind() {
            // Removed or renamed since it was listed.
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => no_such_video(),
            _ => {
                // Quoted: a name may hold a newline, and would write a line of its own.
                log(&format!("{path:?}: {error}"));
                failure(StatusCode::SERVICE_UNAVAILABLE, "the video cannot be read")
            }
        },
    }
}

fn no_such_video() -> Response {
    failure(StatusCode::NOT_FOUND, "no such video")
}

/// Runs a reading of the disk off the asynchronous threads. The error is the answer to give:
/// 503 when the disk cannot be read or does not answer within `wait`, 500 when the reading
/// itself broke down.
async fn blocking<T: Send + 'static>(
    places: &'static Semaphore,
    wait: Duration,
    log: fn(&str),
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, Response> {
    let reading = async {
        let place = places.acquire().await.expect("never closed");
        // The place goes with the reading: neither a caller that leaves nor the end of the
        // wait stops it.
        tokio::task::spawn_blocking(move || {
            let _place = place;
            work()
        })
        .await
    };
    let (status, sentence, cause) = match tokio::time::timeout(wait, reading).await {
        Ok(Ok(Ok(value))) => return Ok(value),
        Ok(Ok(Err(error))) => (
            StatusCode::SERVICE_UNAVAILABLE,
            unreadable(error.kind()),
            error.to_string(),
        ),
        Ok(Err(error)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "the server failed while reading",
            error.to_string(),
        ),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "the media folder does not answer",
            format!("the media folder did not answer within {wait:?}"),
        ),
    };
    log(&cause);
    Err(failure(status, sentence))
}

/// What the caller is told: a sentence of ours, never the system's.
fn unreadable(kind: io::ErrorKind) -> &'static str {
    match kind {
        io::ErrorKind::NotFound => "the media folder was not found or is empty",
        io::ErrorKind::PermissionDenied => "permission to read the media folder was denied",
        _ => "the media folder cannot be read",
    }
}

fn failure(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({"error": error}))).into_response()
}

#[cfg(test)]
mod tests {
    use std::{
        cell::RefCell,
        fs::{self, File},
        process::Command,
        sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        thread,
    };

    use axum::body::{Body, to_bytes};
    use tokio::sync::oneshot;

    use super::*;

    fn unheard(_: &str) {}

    const LONG: Duration = Duration::from_secs(60);

    // Here and not in tests/: no request can make the library panic, nor be sure of being
    // denied, as root reads everything.
    #[tokio::test]
    async fn a_reading_that_panics_answers_500() {
        let answer = blocking(&WALKS, LONG, unheard, || -> io::Result<()> {
            panic!("on purpose")
        })
        .await
        .unwrap_err();

        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let body = to_bytes(answer.into_body(), 1024).await.unwrap();
        assert_eq!(
            body,
            r#"{"error":"the server failed while reading"}"#.as_bytes()
        );
    }

    #[tokio::test]
    async fn no_more_than_two_readings_go_on_at_once() {
        static TWO: Semaphore = Semaphore::const_new(WALKS_AT_ONCE);
        static NOW: AtomicUsize = AtomicUsize::new(0);
        static MOST: AtomicUsize = AtomicUsize::new(0);
        // Each reading waits for a second one: two are under way however slow the machine.
        static PAIR: Barrier = Barrier::new(WALKS_AT_ONCE);
        let read = || {
            MOST.fetch_max(NOW.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            PAIR.wait();
            // Time for a third to come in, were it let.
            thread::sleep(Duration::from_millis(50));
            NOW.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        };

        let readings: Vec<_> = (0..6)
            .map(|_| tokio::spawn(blocking(&TWO, LONG, unheard, read)))
            .collect();
        for reading in readings {
            reading.await.unwrap().unwrap();
        }

        assert_eq!(MOST.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_caller_gone_leaves_its_place_taken_until_the_reading_ends() {
        static ONE: Semaphore = Semaphore::const_new(1);
        let (started, has_started) = oneshot::channel();
        let (end, ended) = mpsc::channel::<()>();
        let caller = tokio::spawn(blocking(&ONE, LONG, unheard, move || {
            started.send(()).unwrap();
            ended.recv().unwrap();
            Ok(())
        }));
        has_started.await.unwrap();

        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());

        assert_eq!(ONE.available_permits(), 0);
        end.send(()).unwrap();
        let _free_again = ONE.acquire().await.unwrap();
    }

    #[tokio::test]
    async fn a_folder_that_does_not_answer_is_a_503_for_those_reading_and_those_waiting() {
        static ONE: Semaphore = Semaphore::const_new(1);
        let (end, ended) = mpsc::channel::<()>();
        let stuck = move || {
            ended.recv().unwrap();
            Ok(())
        };
        let short = Duration::from_millis(50);
        let log = |line: &str| LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned()));
        let reading = tokio::time::timeout(LONG / 6, blocking(&ONE, short, log, stuck));
        let reading = reading.await.expect("the wait is bounded").unwrap_err();
        // The place stays with the stuck reading: the next one waits for it, not for ever.
        assert_eq!(ONE.available_permits(), 0);
        let waiting = tokio::time::timeout(LONG / 6, blocking(&ONE, short, log, || Ok(())));
        let waiting = waiting.await.expect("the wait is bounded").unwrap_err();

        for answer in [reading, waiting] {
            assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
            let body = to_bytes(answer.into_body(), 1024).await.unwrap();
            assert_eq!(
                body,
                r#"{"error":"the media folder does not answer"}"#.as_bytes()
            );
        }
        assert_eq!(
            LOGGED.take(),
            ["the media folder did not answer within 50ms"; 2]
        );
        end.send(()).unwrap();
        let _free_again = ONE.acquire().await.unwrap();
    }

    thread_local! {
        static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    // Here and not in tests/: only from inside can a file change between the list and its
    // opening.
    async fn sent(path: &str) -> (StatusCode, String) {
        sent_within(LONG, &Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).await
    }

    async fn sent_within(wait: Duration, path: &Path) -> (StatusCode, String) {
        let log = |line: &str| LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned()));
        let answer = send(log, wait, path, Request::new(Body::empty())).await;
        let status = answer.status();
        let body = to_bytes(answer.into_body(), 1024).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn a_file_removed_between_the_list_and_the_opening_is_a_404() {
        for path in ["gone.mkv", "Cargo.toml/gone.mkv"] {
            assert_eq!(
                sent(path).await,
                (StatusCode::NOT_FOUND, r#"{"error":"no such video"}"#.into())
            );
        }
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_opened_answers_503_without_the_systems_words() {
        // Longer than any file system allows: an error that is not an absence, even to root.
        let (status, body) = sent(&"a".repeat(300)).await;

        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, r#"{"error":"the video cannot be read"}"#);
        let logged = LOGGED.take();
        assert!(logged[0].contains(&"a".repeat(300)), "{logged:?}");
        assert!(
            logged[0].starts_with(&format!("\"{}", env!("CARGO_MANIFEST_DIR"))),
            "{logged:?}"
        );
    }

    #[tokio::test]
    async fn a_file_that_never_opens_answers_503() {
        let pipe = std::env::temp_dir().join(format!("flow-test-pipe-{}", std::process::id()));
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());

        let sent = sent_within(Duration::from_millis(50), &pipe);
        let sent = tokio::time::timeout(LONG / 6, sent).await;
        // The opening waits for a writer: one comes, or the test would never end.
        File::options().write(true).open(&pipe).unwrap();
        fs::remove_file(&pipe).unwrap();

        let (status, body) = sent.expect("the wait is bounded");
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body, r#"{"error":"the video cannot be read"}"#);
        assert_eq!(LOGGED.take().len(), 1);
    }

    #[tokio::test]
    async fn a_name_cannot_write_a_line_of_its_own_in_the_log() {
        sent(&format!("x\nflow-server: forged{}", "a".repeat(300))).await;

        let logged = LOGGED.take();
        assert!(logged[0].contains(r"x\nflow-server: forged"), "{logged:?}");
        assert!(!logged[0].contains('\n'), "{logged:?}");
    }

    #[test]
    fn each_reason_has_its_sentence() {
        assert_eq!(
            unreadable(io::ErrorKind::PermissionDenied),
            "permission to read the media folder was denied"
        );
        assert_eq!(
            unreadable(io::ErrorKind::NotADirectory),
            "the media folder cannot be read"
        );
    }
}
