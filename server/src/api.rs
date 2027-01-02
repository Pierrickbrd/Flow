//! The routes of `contract/openapi.yaml`.

mod correct;
mod home;
mod search;
mod works;

use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
    sync::{Arc, mpsc::SyncSender},
    time::{Duration, SystemTime},
};

use axum::{
    Json, Router,
    extract::{self, DefaultBodyLimit, FromRequest, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;
use tower_http::services::ServeFile;

use crate::{
    images::Images,
    library::{Library, Listing, is_gone, is_identifier},
    markers::{Progress, key_of},
    matching::name_as,
    store::{Store, StoreError},
    tmdb::Tmdb,
};

#[derive(Clone)]
pub struct App {
    pub library: Arc<Library>,
    pub store: Arc<Store>,
    /// Asks for what was listed to be completed, by `enrich`.
    pub wake: Option<SyncSender<()>>,
    pub images: Images,
    /// None without a token: nothing can then be searched.
    pub tmdb: Option<Arc<Tmdb>>,
    /// Writes what the caller is not told. Given by `main`, the only one that prints.
    pub log: fn(&str),
}

impl App {
    /// Asks for a pass, without waiting: when full, one is already asked for.
    fn wake(&self) {
        if let Some(wake) = &self.wake {
            let _ = wake.try_send(());
        }
    }
}

/// A reading of the folder holds every name of it in memory: however many ask, only so many
/// go on at once, the others wait.
const WALKS_AT_ONCE: usize = 2;
static WALKS: Semaphore = Semaphore::const_new(WALKS_AT_ONCE);
/// To look at one file does not wait for the readings of the whole folder.
static LOOKS: Semaphore = Semaphore::const_new(8);
/// For a free place and the reading together: a dead disk holds both for ever.
const WAIT: Duration = Duration::from_secs(30);
/// The short uses of the database go one at a time: the others wait without holding a thread.
static STORE: Semaphore = Semaphore::const_new(1);
/// The readings of the whole library, one at a time too, apart: a position to keep and a video
/// to open do not wait for one.
static LIBRARY: Semaphore = Semaphore::const_new(1);
/// Positions are kept in tasks of their own, which the limit on connections does not count: so
/// many at once, the others are refused and told again later.
static KEEPS: Semaphore = Semaphore::const_new(8);
/// A progress or a correction is a few words: more is something else, and so is one slow to
/// arrive.
const BODY_BYTES: usize = 1024;
const BODY_WAIT: Duration = Duration::from_secs(10);
/// A title is far shorter.
const QUERY_CHARS: usize = 200;

/// What is read, as the answers and the log name it.
struct About {
    name: &'static str,
    failed: fn(io::ErrorKind) -> &'static str,
}
const MEDIA: About = About {
    name: "the media folder",
    failed: unreadable,
};
const PROGRESS: About = About {
    name: "the progress database",
    // Names the file: the client and install.sh tell it from the media folder by that.
    failed: |_| "the progress database, flow.db in the data folder, cannot be read or written",
};

pub fn router(app: App) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/videos", get(videos))
        .route("/videos/{id}/file", get(file))
        .route(
            "/videos/{id}/progress",
            put(keep).layer(DefaultBodyLimit::max(BODY_BYTES)),
        )
        .route(
            "/videos/{id}/work",
            put(correct::work).layer(DefaultBodyLimit::max(BODY_BYTES)),
        )
        .route("/search", get(search::search))
        .route("/home", get(home::page))
        .route("/works", get(works::list))
        .route("/works/filters", get(works::filters))
        .route("/works/{id}", get(works::one))
        .route("/images/{name}", get(works::image))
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

/// The videos on the disk now, which the store takes note of. That it could not is only logged:
/// the next reading finds the same again.
async fn listed(app: &App) -> Result<Listing, Response> {
    let library = app.library.clone();
    let mut listing = blocking(&WALKS, &MEDIA, WAIT, app.log, move || library.videos()).await?;
    let (listing, noted) = stored(&STORE, app, move |store| {
        let noted = store.remember(&mut listing);
        Ok((listing, noted))
    })
    .await?;
    if let Err(error) = noted {
        (app.log)(&format!("the videos seen could not be noted: {error}"));
    }
    app.wake();
    Ok(listing)
}

/// The file of a video, where it was last seen or, when it is not there, where a new reading of
/// the media folder finds it.
async fn find(app: &App, id: String) -> Result<Option<PathBuf>, Response> {
    let sought = id.clone();
    // A table that cannot be read is logged, and a reading of the folder does without it.
    if let Ok(Some(path)) = stored(&STORE, app, move |store| store.path(&sought)).await {
        let found = at(app, path).await?;
        if found.is_some() {
            return Ok(found);
        }
    }
    match listed(app).await?.find(&id) {
        Ok(Some(video)) => at(app, video.path).await,
        Ok(None) => Ok(None),
        Err(error) => {
            (app.log)(&error.to_string());
            let sentence = (MEDIA.failed)(error.kind());
            Err(failure(StatusCode::SERVICE_UNAVAILABLE, sentence))
        }
    }
}

/// What there is to open at this path of the media folder.
async fn at(app: &App, path: PathBuf) -> Result<Option<PathBuf>, Response> {
    let library = app.library.clone();
    blocking(&LOOKS, &MEDIA, WAIT, app.log, move || library.file(&path)).await
}

async fn videos(State(app): State<App>) -> Response {
    let mut listing = match listed(&app).await {
        Ok(listing) => listing,
        Err(answer) => return answer,
    };
    // Without what was kept there is no list: a video would start over, and be written over.
    let complete = move |store: &Store| {
        let credits = store.credits()?;
        let names = (listing.videos.iter()).map(|video| name_as(&video.path, &video.what));
        let works = store.works_of(names)?;
        let mut seen_from = HashMap::new();
        for (video, work) in listing.videos.iter_mut().zip(works) {
            if let Some((work, category)) = work {
                video.category = Some(category.as_str());
                let key = key_of(&video.what, &work);
                video.work = Some(work);
                video.seen_from = key.and_then(|key| credits.get(&key).copied());
                if let Some(from) = video.seen_from {
                    seen_from.insert(video.id.clone(), from);
                }
            }
        }
        let kept = store.all(&seen_from)?;
        for video in &mut listing.videos {
            video.progress = kept.get(&video.id).copied();
        }
        Ok(listing)
    };
    match stored(&LIBRARY, &app, complete).await {
        Ok(listing) => Json(listing).into_response(),
        Err(answer) => answer,
    }
}

async fn file(
    State(app): State<App>,
    extract::Path(id): extract::Path<String>,
    request: Request,
) -> Response {
    match find(&app, id).await {
        Ok(Some(path)) => send(app.log, WAIT, "video", &path, request).await,
        Ok(None) => no_such_video(),
        Err(answer) => answer,
    }
}

/// Where a video was left. Only for one that is listed: nothing else gets a row.
async fn keep(
    State(app): State<App>,
    extract::Path(id): extract::Path<String>,
    request: Request,
) -> Response {
    let arrived = SystemTime::now();
    let progress = match progress_in(BODY_WAIT, request).await {
        Ok(progress) => progress,
        Err(answer) => return answer,
    };
    if !is_identifier(&id) {
        return no_such_video();
    }
    apart(&KEEPS, find_and_keep(app, id, progress, arrived)).await
}

/// Runs `work` in a task of its own: a client that closes stops waiting after a second, and
/// the request dropped with its connection would otherwise take what it tells with it.
async fn apart(
    places: &'static Semaphore,
    work: impl Future<Output = Response> + Send + 'static,
) -> Response {
    let Ok(place) = places.try_acquire() else {
        return failure(StatusCode::SERVICE_UNAVAILABLE, "too many writes at once");
    };
    let done = tokio::spawn(async move {
        let _place = place;
        work.await
    });
    done.await
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn find_and_keep(app: App, id: String, progress: Progress, arrived: SystemTime) -> Response {
    match find(&app, id.clone()).await {
        Ok(Some(_)) => {}
        Ok(None) => return no_such_video(),
        Err(answer) => return answer,
    }
    let kept = move |store: &Store| store.keep(&id, progress, arrived);
    match stored(&STORE, &app, kept).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(answer) => answer,
    }
}

/// The body, which must be JSON and say so: a web page cannot send that to another origin
/// without asking first. It has `wait` to arrive.
async fn progress_in(wait: Duration, request: Request) -> Result<Progress, Response> {
    let sentence = "this is not a progress";
    let object = object_in(wait, request, sentence).await?;
    match serde_json::from_value::<Progress>(Value::Object(object)) {
        Ok(progress) if progress.is_possible() => Ok(progress),
        _ => Err(failure(StatusCode::BAD_REQUEST, sentence)),
    }
}

/// A body that is a JSON object and says so: `sentence` is what any other is answered.
async fn object_in(
    wait: Duration,
    request: Request,
    sentence: &str,
) -> Result<Map<String, Value>, Response> {
    let read = tokio::time::timeout(wait, Json::<Map<String, Value>>::from_request(request, &()));
    let status = match read.await {
        // An object first: a struct would be read from an array as well.
        Ok(Ok(Json(object))) => return Ok(object),
        // JSON of another shape is as wrong as what is not JSON.
        Ok(Err(refused)) if refused.status() == StatusCode::UNPROCESSABLE_ENTITY => {
            StatusCode::BAD_REQUEST
        }
        Ok(Err(refused)) => refused.status(),
        Err(_) => StatusCode::REQUEST_TIMEOUT,
    };
    Err(failure(status, sentence))
}

/// The title sought, unless there is none or it is too long.
fn title_in(q: &str) -> Option<&str> {
    Some(q.trim()).filter(|title| (1..=QUERY_CHARS).contains(&title.chars().count()))
}

/// The database writes to the disk and waits for it: off the asynchronous threads too.
/// `places` is [`STORE`] or [`LIBRARY`].
async fn stored<T: Send + 'static>(
    places: &'static Semaphore,
    app: &App,
    work: impl FnOnce(&Store) -> Result<T, StoreError> + Send + 'static,
) -> Result<T, Response> {
    let store = app.store.clone();
    let work = move || work(&store).map_err(io::Error::other);
    blocking(places, &PROGRESS, WAIT, app.log, work).await
}

/// The file of a `what`, whole or the part asked for. Its length is that of the file opened
/// here, not of the one listed. A disk may die in between: it has `wait` to open it.
async fn send(
    log: fn(&str),
    wait: Duration,
    what: &str,
    path: &Path,
    request: Request,
) -> Response {
    // shortcut: a file or a folder swapped for a link between the check and this opening is
    // followed; it takes write access to the media folder. To close before that folder is
    // shared with anyone less trusted than the server, by opening beneath it (`openat2`).
    let opening = tokio::time::timeout(wait, ServeFile::new(path).try_call(request));
    match opening.await.unwrap_or_else(|late| Err(late.into())) {
        Ok(answer) => answer.into_response(),
        // Removed or renamed since it was found.
        Err(error) if is_gone(&error) => no_such(what),
        Err(error) => {
            // Quoted: a name may hold a newline, and would write a line of its own.
            log(&format!("{path:?}: {error}"));
            let sentence = format!("the {what} cannot be read");
            failure(StatusCode::SERVICE_UNAVAILABLE, &sentence)
        }
    }
}

fn no_such_video() -> Response {
    no_such("video")
}

fn no_such(what: &str) -> Response {
    failure(StatusCode::NOT_FOUND, &format!("no such {what}"))
}

/// Runs a reading of the disk off the asynchronous threads. The error is the answer to give:
/// 503 when the disk cannot be read or does not answer within `wait`, 500 when the reading
/// itself broke down.
async fn blocking<T: Send + 'static>(
    places: &'static Semaphore,
    about: &'static About,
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
            (about.failed)(error.kind()).to_owned(),
            error.to_string(),
        ),
        Ok(Err(error)) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            "the server failed while reading".to_owned(),
            error.to_string(),
        ),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            format!("{} does not answer", about.name),
            format!("{} did not answer within {wait:?}", about.name),
        ),
    };
    log(&cause);
    Err(failure(status, &sentence))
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
        pin::Pin,
        process::Command,
        sync::{
            Barrier,
            atomic::{AtomicUsize, Ordering},
            mpsc,
        },
        task::{Context, Poll},
        thread,
    };

    use axum::body::{Body, Bytes, HttpBody, to_bytes};
    use hyper::body::Frame;
    use tokio::sync::oneshot;

    use super::*;

    fn unheard(_: &str) {}

    const LONG: Duration = Duration::from_secs(60);

    // Here and not in tests/: no request can make the library panic, nor be sure of being
    // denied, as root reads everything.
    #[tokio::test]
    async fn a_reading_that_panics_answers_500() {
        let answer = blocking(&WALKS, &MEDIA, LONG, unheard, || -> io::Result<()> {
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
            .map(|_| tokio::spawn(blocking(&TWO, &MEDIA, LONG, unheard, read)))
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
        let caller = tokio::spawn(blocking(&ONE, &MEDIA, LONG, unheard, move || {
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
        let reading = tokio::time::timeout(LONG / 6, blocking(&ONE, &MEDIA, short, log, stuck));
        let reading = reading.await.expect("the wait is bounded").unwrap_err();
        // The place stays with the stuck reading: the next one waits for it, not for ever.
        assert_eq!(ONE.available_permits(), 0);
        let waiting = tokio::time::timeout(LONG / 6, blocking(&ONE, &MEDIA, short, log, || Ok(())));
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

    #[tokio::test]
    async fn past_the_places_there_are_a_position_is_refused_until_one_is_free() {
        static ONE: Semaphore = Semaphore::const_new(1);
        let (end, ended) = oneshot::channel::<()>();
        let held = apart(&ONE, async {
            ended.await.unwrap();
            StatusCode::NO_CONTENT.into_response()
        });
        // Its caller leaves: the place stays taken until the work is done.
        let gone = tokio::time::timeout(Duration::from_millis(50), held).await;
        assert!(gone.is_err());

        let refused = apart(&ONE, async { unreachable!() }).await;
        assert_eq!(refused.status(), StatusCode::SERVICE_UNAVAILABLE);

        end.send(()).unwrap();
        let _free_again = ONE.acquire().await.unwrap();
    }

    #[tokio::test]
    async fn work_that_panics_apart_answers_500() {
        static ONE: Semaphore = Semaphore::const_new(1);

        let answer = apart(&ONE, async { panic!("on purpose") }).await;

        assert_eq!(answer.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }

    /// A server of one video, this file in a folder of this name, and its identifier.
    fn one_video(name: &str, file: &str) -> (PathBuf, App, String) {
        let folder = std::env::temp_dir().join(format!("flow-test-{name}-{}", std::process::id()));
        fs::create_dir_all(folder.join("media")).unwrap();
        fs::write(folder.join("media").join(file), "film").unwrap();
        let library = Arc::new(Library::new(Some(folder.join("media"))));
        let id = library.videos().unwrap().videos.remove(0).id;
        let app = App {
            library,
            store: Arc::new(Store::open(&folder.join("data")).unwrap()),
            wake: None,
            images: Images::new(&folder.join("data")),
            tmdb: None,
            log: unheard,
        };
        (folder, app, id)
    }

    /// The places of the corrections are those of all the tests: one at a time takes them.
    static CORRECTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn a_progress() -> Request {
        Request::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"position":100,"duration":1000}"#))
            .unwrap()
    }

    // Here and not in tests/: only from inside can the walk be held back.
    #[tokio::test]
    async fn a_caller_gone_during_the_walk_still_has_its_progress_kept() {
        let (folder, app, id) = one_video("left", "a.mkv");
        let places = WALKS.acquire_many(WALKS_AT_ONCE as u32).await.unwrap();

        let asked = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let keeping = keep(State(app.clone()), extract::Path(id.clone()), a_progress());
        // Held two seconds: a write dated from then could not pass for one dated from the
        // arrival, which is within a second of `asked`.
        let gone = tokio::time::timeout(Duration::from_millis(2100), keeping).await;
        assert!(gone.is_err(), "the walk was not held back");
        drop(places);

        let kept = tokio::time::timeout(LONG / 6, async {
            while !app
                .store
                .all(&Default::default())
                .unwrap()
                .contains_key(&id)
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        kept.await.expect("the position is kept");
        let dated: u64 = rusqlite::Connection::open(folder.join("data/flow.db"))
            .unwrap()
            .query_row("SELECT updated_at FROM progress", [], |row| row.get(0))
            .unwrap();
        assert!(dated <= asked + 1, "{dated} > {asked} + 1");
        fs::remove_dir_all(folder).unwrap();
    }

    // Here and not in tests/: only from inside can the walk be held back.
    #[tokio::test]
    async fn a_caller_gone_during_the_walk_still_has_its_correction_kept() {
        let _correcting = CORRECTING.lock().await;
        let (folder, app, id) = one_video("corrected", "Low Tide (2001).mkv");
        let places = WALKS.acquire_many(WALKS_AT_ONCE as u32).await.unwrap();
        let told = Request::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"work":"movie-3"}"#))
            .unwrap();

        let correcting = correct::work(State(app.clone()), extract::Path(id), told);
        let gone = tokio::time::timeout(Duration::from_millis(100), correcting).await;
        assert!(gone.is_err(), "the walk was not held back");
        drop(places);

        let kept = tokio::time::timeout(LONG / 6, async {
            while app.store.corrected().unwrap().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        kept.await.expect("the correction is kept");
        fs::remove_dir_all(folder).unwrap();
    }

    // Here and not in tests/: only from inside can the walk be held back.
    #[tokio::test]
    async fn corrections_that_wait_their_turn_do_not_refuse_a_position() {
        let _correcting = CORRECTING.lock().await;
        let (folder, app, id) = one_video("waiting", "Low Tide (2001).mkv");
        let mut listing = app.library.videos().unwrap();
        // The store does not know the video yet: the first has to read the folder.
        let places = WALKS.acquire_many(WALKS_AT_ONCE as u32).await.unwrap();
        let corrections: Vec<_> = (0..8)
            .map(|_| {
                let told = Request::builder()
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"work":"movie-3"}"#))
                    .unwrap();
                let id = extract::Path(id.clone());
                tokio::spawn(correct::work(State(app.clone()), id, told))
            })
            .collect();
        tokio::time::sleep(Duration::from_millis(100)).await;
        app.store.remember(&mut listing).unwrap();

        let kept = keep(State(app.clone()), extract::Path(id), a_progress()).await;

        assert_eq!(kept.status(), StatusCode::NO_CONTENT);
        drop(places);
        for correction in corrections {
            assert_eq!(correction.await.unwrap().status(), StatusCode::NO_CONTENT);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    // Here and not in tests/: only from inside can the walk be held back.
    #[tokio::test]
    async fn the_correction_made_last_is_the_one_kept() {
        let _correcting = CORRECTING.lock().await;
        let (folder, app, id) = one_video("in-turn", "Low Tide (2001).mkv");
        let mut listing = app.library.videos().unwrap();
        let name = name_as(&listing.videos[0].path, &listing.videos[0].what).unwrap();
        let correct = |work: &str| {
            let told = Request::builder()
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(json!({"work": work}).to_string()))
                .unwrap();
            let id = extract::Path(id.clone());
            tokio::spawn(correct::work(State(app.clone()), id, told))
        };

        // The store does not know the video yet: the first has to read the folder.
        let places = WALKS.acquire_many(WALKS_AT_ONCE as u32).await.unwrap();
        let first = correct("movie-1");
        tokio::time::sleep(Duration::from_millis(100)).await;
        app.store.remember(&mut listing).unwrap();
        let last = correct("movie-2");
        tokio::time::sleep(Duration::from_millis(200)).await;
        drop(places);

        for correction in [first, last] {
            assert_eq!(correction.await.unwrap().status(), StatusCode::NO_CONTENT);
        }
        let kept = app.store.matched(&name).unwrap().unwrap();
        assert_eq!(kept.work.as_deref(), Some("movie-2"));
        fs::remove_dir_all(folder).unwrap();
    }

    // Here and not in tests/: only from inside can a reading be held back.
    #[tokio::test]
    async fn neither_a_position_nor_a_file_waits_for_a_reading_of_the_library() {
        let (folder, app, id) = one_video("library", "a.mkv");
        let mut listing = app.library.videos().unwrap();
        app.store.remember(&mut listing).unwrap();
        let routes = router(app.clone());
        let get = |uri: &str| {
            let request = Request::get(uri).header(header::HOST, "localhost");
            let request = request.body(Body::empty()).unwrap();
            tower::ServiceExt::oneshot(routes.clone(), request)
        };
        let _reading = LIBRARY.acquire().await.unwrap();

        for uri in [
            "/videos",
            "/works",
            "/works/filters",
            "/works/tv-9",
            "/home",
        ] {
            let held = tokio::time::timeout(Duration::from_millis(50), get(uri)).await;
            assert!(held.is_err(), "{uri} was not held back");
        }
        let kept = keep(State(app), extract::Path(id.clone()), a_progress());
        let kept = tokio::time::timeout(LONG / 6, kept).await.unwrap();
        assert_eq!(kept.status(), StatusCode::NO_CONTENT);
        let sent = get(&format!("/videos/{id}/file"));
        let sent = tokio::time::timeout(LONG / 6, sent).await.unwrap().unwrap();
        assert_eq!(sent.status(), StatusCode::OK);
        fs::remove_dir_all(folder).unwrap();
    }

    // Here and not in tests/: only from inside is the wait short enough to be waited for.
    #[tokio::test]
    async fn a_body_that_never_arrives_is_a_408() {
        let request = Request::builder()
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::new(Never))
            .unwrap();

        let read = progress_in(Duration::from_millis(50), request);
        let read = tokio::time::timeout(LONG / 6, read).await;

        let answer = read.expect("the wait is bounded").unwrap_err();
        assert_eq!(answer.status(), StatusCode::REQUEST_TIMEOUT);
    }

    struct Never;

    impl HttpBody for Never {
        type Data = Bytes;
        type Error = io::Error;

        fn poll_frame(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, io::Error>>> {
            Poll::Pending
        }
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
        let answer = send(log, wait, "video", path, Request::new(Body::empty())).await;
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
