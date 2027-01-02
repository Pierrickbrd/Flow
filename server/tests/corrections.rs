//! A wrong match put right by hand: the search relayed to TMDB, and the correction kept.

use std::{
    cell::RefCell,
    path::Path,
    sync::{
        Arc,
        mpsc::{Receiver, sync_channel},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, Response, StatusCode, header},
};
use flow_server::{
    api,
    enrich::Enricher,
    images::Images,
    library::Library,
    matching::{Kind, Name},
    store::Store,
    tmdb::{Base, Tmdb, token},
};
use serde_json::{Value, json};
use tokio::{net::TcpListener, sync::Mutex};
use tower::ServiceExt;

mod common;
use common::{Folder, fake::Fake};

const NOW: i64 = 1_800_000_000;
const TOKEN: &str = "invented-token";
const FIRST: &str = "Salt Road/Season 1/Salt Road S01E01.mkv";
const SECOND: &str = "Salt Road/Season 1/Salt Road S01E02.mkv";
const FILM: &str = "Low Tide (2001).mkv";

/// The places of the searches are the server's, and so shared by the tests: one that takes some
/// would have another refused.
static SEARCHING: Mutex<()> = Mutex::const_new(());

thread_local! {
    static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Setup {
    data: Folder,
    media: Folder,
    fake: Fake,
    routes: Router,
    enricher: Enricher,
    wakes: Receiver<()>,
}

fn log(line: &str) {
    LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned()));
}

impl Setup {
    fn new(files: &[&str]) -> Self {
        let (fake, base) = Fake::start();
        Self::with(files, fake, Some(base))
    }

    /// Without a `base` the server has no token.
    fn with(files: &[&str], fake: Fake, base: Option<Base>) -> Self {
        let (data, media) = (Folder::new(), Folder::new());
        for file in files {
            media.file(file);
        }
        std::fs::write(data.0.join("tmdb-token"), TOKEN).unwrap();
        let store = Arc::new(Store::open(&data.0).unwrap());
        let client = |base: &Base| {
            let base = Base {
                api: base.api.clone(),
                images: base.images.clone(),
            };
            Tmdb::new(token(&data.0).unwrap(), base)
        };
        let enricher = Enricher::new(
            store.clone(),
            Images::new(&data.0),
            base.as_ref().map(client),
            log,
        );
        let (wake, wakes) = sync_channel(1);
        let routes = api::router(api::App {
            library: Arc::new(Library::new(Some(media.0.clone()))),
            store,
            wake: Some(wake),
            images: Images::new(&data.0),
            tmdb: base.as_ref().map(client).map(Arc::new),
            log,
        });
        Self {
            data,
            media,
            fake,
            routes,
            enricher,
            wakes,
        }
    }

    async fn ask(&self, request: Request<Body>) -> (StatusCode, Value) {
        let answer = self.routes.clone().oneshot(request).await.unwrap();
        let status = answer.status();
        let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        assert!(!body.contains(TOKEN), "{body}");
        let body = serde_json::from_str(&body).unwrap_or(Value::String(body));
        (status, body)
    }

    async fn get(&self, uri: &str) -> (StatusCode, Value) {
        let request = Request::get(uri).header(header::HOST, "localhost");
        self.ask(request.body(Body::empty()).unwrap()).await
    }

    async fn put(&self, id: &str, kind: &str, body: &str) -> (StatusCode, Value) {
        let request = Request::put(format!("/videos/{id}/work"))
            .header(header::HOST, "localhost")
            .header(header::CONTENT_TYPE, kind)
            .body(Body::from(body.to_owned()))
            .unwrap();
        self.ask(request).await
    }

    async fn video(&self, file: &str) -> Value {
        let (status, list) = self.get("/videos").await;
        assert_eq!(status, StatusCode::OK, "{list}");
        let name = Path::new(file).file_stem().unwrap().to_str().unwrap();
        let videos = list["videos"].as_array().unwrap();
        videos.iter().find(|v| v["name"] == name).unwrap().clone()
    }

    async fn correct(&self, file: &str, work: Value) {
        let id = self.video(file).await["id"].as_str().unwrap().to_owned();
        let body = json!({"work": work}).to_string();
        let (status, body) = self.put(&id, "application/json", &body).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }

    async fn work_of(&self, file: &str) -> Value {
        self.video(file).await["work"].clone()
    }

    /// A list, then the pass it wakes.
    async fn passed(&self) {
        self.get("/videos").await;
        self.enricher.pass(NOW).unwrap();
        self.fake.asked();
    }

    fn rename(&self, from: &str, to: &str) {
        std::fs::rename(self.media.0.join(from), self.media.0.join(to)).unwrap();
    }

    /// TMDB knows these two series, the first found by its title, and these two films.
    fn knowing(self) -> Self {
        self.fake.says(
            "search/tv?query=Salt%20Road",
            json!({"results": [{"id": 9, "name": "Salt Road"}]}),
        );
        for id in [8, 9, 5] {
            self.fake
                .says(&format!("tv/{id}"), json!({"name": format!("Show {id}")}));
        }
        self.fake.film(7, "Low Tide", 2001);
        self.fake.says("movie/3", json!({"title": "Chosen"}));
        self
    }
}

#[tokio::test]
async fn a_search_is_relayed_to_tmdb() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[]);
    setup.fake.says(
        "search/tv?query=Salt%20%26%20Road",
        json!({"results": [
            {"id": 9, "name": "Route du sel", "original_name": "Salt Road",
             "first_air_date": "2002-01-01", "poster_path": "/salt.jpg",
             "overview": "The caravans."},
            {"id": 8, "name": "Salt", "poster_path": "/../flow.db"},
            {"name": "no identifier"},
        ]}),
    );

    let (status, body) = setup.get("/search?type=tv&q=+Salt+%26+Road+").await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        body,
        json!({"results": [
            {"work": "tv-9", "title": "Route du sel", "originalTitle": "Salt Road", "year": 2002,
             "overview": "The caravans.", "poster": "salt.jpg"},
            {"work": "tv-8", "title": "Salt", "originalTitle": "", "year": null, "overview": "",
             "poster": null},
        ]})
    );
    let (status, body) = setup.get("/search?type=movie&q=Salt").await;
    assert_eq!((status, body), (StatusCode::OK, json!({"results": []})));
}

#[tokio::test]
async fn a_search_that_is_not_one_is_refused_without_asking_tmdb() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[]);
    let long = format!("type=tv&q={}", "a".repeat(201));

    for query in [
        "",
        "type=tv",
        "q=Salt",
        "type=person&q=Salt",
        "type=tv&q=",
        "type=tv&q=+++",
        &long,
    ] {
        let (status, body) = setup.get(&format!("/search?{query}")).await;

        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert!(body["error"].is_string(), "{query}: {body}");
    }
    assert!(setup.fake.asked().is_empty());
    let (status, _) = setup
        .get(&format!(
            "/search?type=tv&q={}",
            "é".repeat(200).replace('é', "%C3%A9")
        ))
        .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn without_a_token_nothing_can_be_searched() {
    let setup = Setup::with(&[], Fake::default(), None);

    let (status, body) = setup.get("/search?type=tv&q=Salt").await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        body,
        json!({"error": "the server has no TMDB token: nothing can be searched"})
    );
}

#[tokio::test]
async fn a_search_tmdb_fails_is_a_503_that_says_no_token() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[]);
    for status in ["429 Too Many Requests", "401 Unauthorized", "200 OK"] {
        setup.fake.raw("search/tv?query=Salt", status, "<html>");

        let (answered, body) = setup.get("/search?type=tv&q=Salt").await;

        assert_eq!(answered, StatusCode::SERVICE_UNAVAILABLE, "{status}");
        assert_eq!(body, json!({"error": "TMDB cannot be searched now"}));
    }
    let logged = LOGGED.take();
    assert_eq!(logged.len(), 3, "{logged:?}");
    assert!(!logged.concat().contains(TOKEN), "{logged:?}");
}

#[tokio::test]
async fn two_searches_at_once_and_no_more() {
    let _searching = SEARCHING.lock().await;
    // Takes the calls and never answers them.
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = Base {
        api: format!("http://{}", silent.local_addr().unwrap()),
        images: String::new(),
    };
    let setup = Setup::with(&[], Fake::default(), Some(base));
    let held = [
        tokio::spawn(search_of(setup.routes.clone())),
        tokio::spawn(search_of(setup.routes.clone())),
    ];
    let calls = async {
        [
            silent.accept().await.unwrap(),
            silent.accept().await.unwrap(),
        ]
    };
    let calls = tokio::time::timeout(Duration::from_secs(20), calls);
    let calls = calls.await.expect("both are asked");

    let (status, body) = setup.get("/search?type=tv&q=Salt").await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body, json!({"error": "too many searches at once"}));
    drop(calls);
    for held in held {
        assert_eq!(held.await.unwrap(), StatusCode::SERVICE_UNAVAILABLE);
    }
}

async fn search_of(routes: Router) -> StatusCode {
    let request = Request::get("/search?type=tv&q=Salt").header(header::HOST, "localhost");
    let request = request.body(Body::empty()).unwrap();
    routes.oneshot(request).await.unwrap().status()
}

const JPEG: &[u8] = b"\xff\xd8\xff a poster";
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n a poster";

impl Setup {
    /// A search that gives these posters.
    async fn offered(&self, posters: &[String]) {
        let results: Vec<_> = (posters.iter())
            .map(|name| json!({"id": 1, "poster_path": format!("/{name}")}))
            .collect();
        let found = json!({"results": results});
        self.fake.says("search/tv?query=Salt", found);
        let (status, body) = self.get("/search?type=tv&q=Salt").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        self.fake.asked();
    }

    async fn image(&self, name: &str) -> Response<Body> {
        let request = Request::get(format!("/images/{name}")).header(header::HOST, "localhost");
        let request = request.body(Body::empty()).unwrap();
        self.routes.clone().oneshot(request).await.unwrap()
    }
}

#[tokio::test]
async fn the_poster_of_a_search_is_relayed_and_not_kept() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[]);
    // The type is that of the content, whatever the name says.
    setup.offered(&["a.jpg".into(), "b.jpg".into()]).await;
    setup.fake.heads();
    for (name, content, kind) in [("a.jpg", JPEG, "image/jpeg"), ("b.jpg", PNG, "image/png")] {
        setup.fake.raw(&format!("/w185/{name}"), "200 OK", content);

        let answer = setup.image(name).await;

        assert_eq!(answer.status(), StatusCode::OK);
        assert_eq!(answer.headers()[header::CONTENT_TYPE], kind);
        // The same name is a larger image once its work is kept.
        assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");
        assert_eq!(to_bytes(answer.into_body(), 1024).await.unwrap(), content);
    }
    let heads = setup.fake.heads();
    assert_eq!(heads.len(), 2);
    assert!(!heads.concat().contains(TOKEN), "{heads:?}");
    assert!(!setup.data.0.join("images").exists());
    assert!(setup.wakes.try_recv().is_err());

    // That of a work, once kept, is read from the disk.
    Images::new(&setup.data.0)
        .save("a.jpg", b"kept", 0)
        .unwrap();
    let answer = setup.image("a.jpg").await;
    assert_eq!(to_bytes(answer.into_body(), 1024).await.unwrap(), "kept");
    assert_eq!(setup.fake.asked(), ["/w185/a.jpg", "/w185/b.jpg"]);
}

#[tokio::test]
async fn the_poster_of_a_work_of_the_library_is_not_relayed_before_it_is_kept() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[FILM]).knowing();
    for (id, poster) in [(7, "/tide.jpg"), (3, "/chosen.jpg")] {
        let film = json!({"title": "Low Tide", "release_date": "2001-01-01",
            "poster_path": poster, "backdrop_path": "/wide.jpg"});
        setup.fake.says(&format!("movie/{id}"), film);
    }
    setup.passed().await;
    let posters = ["tide.jpg", "chosen.jpg", "wide.jpg"];
    for name in posters {
        setup.fake.raw(&format!("/w185/{name}"), "200 OK", JPEG);
    }
    setup.offered(&posters.map(String::from)).await;
    let _ = setup.wakes.try_recv();

    // The smaller image would stay on a screen in the place of the one to come.
    assert_eq!(
        setup.image("tide.jpg").await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(setup.wakes.try_recv(), Ok(()));
    assert_eq!(setup.image("chosen.jpg").await.status(), StatusCode::OK);
    // What a work shows elsewhere than as its poster does not count.
    assert_eq!(setup.image("wide.jpg").await.status(), StatusCode::OK);

    // No longer that of a work with videos, it is relayed as any other.
    setup.correct(FILM, json!("movie-3")).await;
    setup.passed().await;
    assert_eq!(setup.image("tide.jpg").await.status(), StatusCode::OK);
    assert_eq!(
        setup.image("chosen.jpg").await.status(),
        StatusCode::NOT_FOUND
    );

    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    database.execute_batch("DROP TABLE works").unwrap();
    let unknown = setup.image("tide.jpg").await.status();
    assert_eq!(unknown, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn an_image_no_search_gave_is_never_asked_for() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[]);
    setup.offered(&["a.jpg".into()]).await;

    for name in ["b.jpg", "a.png", "..%2Fa.jpg", "%2Fa.jpg", "a.jpg%3Fx"] {
        let answer = setup.image(name).await;
        assert_eq!(answer.status(), StatusCode::NOT_FOUND, "{name}");
    }

    assert!(setup.fake.asked().is_empty());
}

#[tokio::test]
async fn only_the_posters_of_the_last_searches_are_remembered() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[]);
    let names: Vec<String> = (0..201).map(|number| format!("{number}.jpg")).collect();
    for name in &names {
        setup.fake.raw(&format!("/w185/{name}"), "200 OK", JPEG);
    }
    let relayed = async |name: &str| setup.image(name).await.status() == StatusCode::OK;

    setup.offered(&names[..200]).await;
    // Given again, it is no longer the oldest, and takes the place of no other.
    setup.offered(&names[..1]).await;
    setup.offered(&names[..1]).await;
    setup.offered(&names[200..]).await;

    assert!(!relayed("1.jpg").await);
    for name in ["0.jpg", "2.jpg", "200.jpg"] {
        assert!(relayed(name).await, "{name}");
    }
}

#[tokio::test]
async fn a_poster_tmdb_does_not_give_is_a_503() {
    let _searching = SEARCHING.lock().await;
    let setup = Setup::new(&[]);
    setup.offered(&["a.jpg".into()]).await;
    let mut large = JPEG.to_vec();
    large.resize(1024 * 1024 + 1, 0);
    for (status, content) in [
        ("404 Not Found", JPEG),
        ("302 Found\r\nLocation: /w185/b.jpg", JPEG),
        ("200 OK", b"<html>"),
        ("200 OK", b""),
        ("200 OK", &large),
    ] {
        setup.fake.raw("/w185/a.jpg", status, content);

        let answer = setup.image("a.jpg").await;

        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE, "{status}");
        let body = to_bytes(answer.into_body(), 1024).await.unwrap();
        assert_eq!(body, r#"{"error":"TMDB cannot give this image now"}"#);
    }
    assert_eq!(setup.fake.asked(), ["/w185/a.jpg"; 5]);
    assert_eq!(LOGGED.take().len(), 5);
}

#[tokio::test]
async fn four_posters_are_relayed_at_once_and_the_others_wait() {
    let _searching = SEARCHING.lock().await;
    let (fake, base) = Fake::start();
    let silent = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = Base {
        images: format!("http://{}", silent.local_addr().unwrap()),
        ..base
    };
    let setup = Setup::with(&[], fake, Some(base));
    setup.offered(&["a.jpg".into()]).await;
    let asked = async || setup.image("a.jpg").await.status();
    let calls = async {
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(silent.accept().await.unwrap());
        }
        let fifth = tokio::time::timeout(Duration::from_millis(200), silent.accept()).await;
        assert!(fifth.is_err(), "a fifth is asked");
        // Hung up on, the four end and the fifth goes.
        drop(held);
        drop(silent.accept().await.unwrap());
    };

    let all = async { tokio::join!(asked(), asked(), asked(), asked(), asked(), calls) };
    let all = tokio::time::timeout(Duration::from_secs(20), all).await;

    let (first, .., fifth, ()) = all.expect("none waits for ever");
    assert_eq!([first, fifth], [StatusCode::SERVICE_UNAVAILABLE; 2]);
}

#[tokio::test]
async fn a_correction_holds_for_every_episode_and_survives_the_next_passes() {
    let setup = Setup::new(&[FIRST, SECOND, FILM]).knowing();
    setup.passed().await;
    assert_eq!(setup.work_of(FIRST).await, "tv-9");
    let _ = setup.wakes.try_recv();

    setup.correct(SECOND, json!("tv-5")).await;

    assert_eq!(setup.wakes.try_recv(), Ok(()));
    setup.enricher.pass(NOW + 1).unwrap();
    // Fetched at once, and nothing searched.
    assert_eq!(setup.fake.asked(), ["tv/5"]);
    for episode in [FIRST, SECOND] {
        assert_eq!(setup.work_of(episode).await, "tv-5");
    }
    assert_eq!(setup.work_of(FILM).await, "movie-7");
    // Refreshed, it is still the one chosen.
    setup.enricher.pass(NOW + 200 * 24 * 3600).unwrap();
    assert_eq!(setup.work_of(FIRST).await, "tv-5");
    let (_, works) = setup.get("/works").await;
    assert_eq!(works["works"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn none_at_all_is_remembered_too() {
    let setup = Setup::new(&[FILM]).knowing();
    setup.passed().await;

    setup.correct(FILM, Value::Null).await;

    setup.enricher.pass(NOW + 30 * 24 * 3600).unwrap();
    assert!(setup.fake.asked().is_empty());
    let film = setup.video(FILM).await;
    assert_eq!((film.get("work"), film.get("category")), (None, None));
    // And can be put right again.
    setup.correct(FILM, json!("movie-3")).await;
    setup.enricher.pass(NOW).unwrap();
    assert_eq!(setup.work_of(FILM).await, "movie-3");
}

#[tokio::test]
async fn what_is_not_a_work_of_this_video_is_refused_and_changes_nothing() {
    let setup = Setup::new(&[FIRST, FILM, "holiday.mkv"]).knowing();
    setup.passed().await;
    let id = |video: Value| video["id"].as_str().unwrap().to_owned();
    let (episode, film) = (id(setup.video(FIRST).await), id(setup.video(FILM).await));
    let json = "application/json";

    for (video, body) in [
        (&episode, r#"{"work": "movie-3"}"#),
        (&film, r#"{"work": "tv-5"}"#),
        (&film, r#"{"work": "movie-"}"#),
        (&film, r#"{"work": "movie-007"}"#),
        (&film, r#"{"work": "movie-+7"}"#),
        (&film, r#"{"work": "movie-18446744073709551616"}"#),
        (&film, r#"{"work": 3}"#),
        (&film, r#"{}"#),
        (&film, r#"{"wrok": null}"#),
        (&film, r#"[null]"#),
        (&film, "nonsense"),
    ] {
        let (status, answer) = setup.put(video, json, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {answer}");
    }
    let (status, _) = setup.put(&film, "text/plain", r#"{"work": null}"#).await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let long = format!(r#"{{"work": "{}"}}"#, "a".repeat(2000));
    let (status, _) = setup.put(&film, json, &long).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    for unknown in ["0123456789abcdef", "nonsense"] {
        let (status, body) = setup.put(unknown, json, r#"{"work": null}"#).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{unknown}");
        assert_eq!(body, json!({"error": "no such video"}));
    }
    let holiday = id(setup.video("holiday.mkv").await);
    let (status, body) = setup.put(&holiday, json, r#"{"work": null}"#).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body,
        json!({"error": "the name of this video was not recognised: rename the file first"})
    );

    assert_eq!(setup.work_of(FIRST).await, "tv-9");
    assert_eq!(setup.work_of(FILM).await, "movie-7");
}

#[tokio::test]
async fn a_correction_stays_with_a_file_renamed_within_the_same_name() {
    let setup = Setup::new(&[FILM, FIRST]).knowing();
    setup.passed().await;
    setup.correct(FILM, json!("movie-3")).await;
    setup.correct(FIRST, json!("tv-5")).await;
    setup.passed().await;
    let tagged = "Low Tide (2001) [tmdbid-7].mkv";
    let numbered = "Salt Road/Season 1/Salt Road S01E01 [tmdbid-9].mkv";

    // Tags appear, as a manager renaming the files writes them.
    setup.rename(FILM, tagged);
    setup.rename(FIRST, numbered);
    setup.passed().await;

    assert_eq!(setup.work_of(tagged).await, "movie-3");
    assert_eq!(setup.work_of(numbered).await, "tv-5");

    // Corrected again under a tag, then the tags go.
    setup.correct(tagged, json!(null)).await;
    setup.correct(numbered, json!("tv-8")).await;
    setup.rename(tagged, FILM);
    setup.rename(numbered, FIRST);
    setup.passed().await;

    assert_eq!(setup.video(FILM).await.get("work"), None);
    assert_eq!(setup.work_of(FIRST).await, "tv-8");
}

#[tokio::test]
async fn an_untagged_episode_keeps_the_correction_made_on_a_tagged_one() {
    let numbered = "Salt Road/Season 1/Salt Road S01E01 [tmdbid-9].mkv";
    let setup = Setup::new(&[numbered, SECOND]).knowing();
    setup.passed().await;
    setup.correct(numbered, json!("tv-5")).await;
    setup.passed().await;

    std::fs::remove_file(setup.media.0.join(numbered)).unwrap();
    setup.passed().await;

    assert_eq!(setup.work_of(SECOND).await, "tv-5");
}

#[tokio::test]
async fn a_homonym_keeps_its_own_work_when_the_other_is_corrected() {
    let (eight, nine) = (
        "Salt Road/Season 1/Salt Road S01E01 [tmdbid-8].mkv",
        "Salt Road/Season 1/Salt Road S01E02 [tmdbid-9].mkv",
    );
    let setup = Setup::new(&[eight, nine]).knowing();
    setup.passed().await;

    setup.correct(eight, json!("tv-5")).await;
    setup.passed().await;

    assert_eq!(setup.work_of(eight).await, "tv-5");
    assert_eq!(setup.work_of(nine).await, "tv-9");
    // The other gone, it is still its own.
    std::fs::remove_file(setup.media.0.join(nine)).unwrap();
    setup.passed().await;
    assert_eq!(setup.work_of(eight).await, "tv-5");
    // Nor does the pass hand it to the title.
    let title = Name {
        kind: Kind::Show,
        title: "Salt Road".into(),
        year: None,
        tmdb: None,
    };
    assert_eq!(setup.enricher.store.matched(&title).unwrap(), None);
}

#[tokio::test]
async fn an_older_correction_does_not_undo_a_newer_one_once_a_homonym_has_left() {
    let (eight, nine) = (
        "Salt Road/Season 1/Salt Road S01E01 [tmdbid-8].mkv",
        "Salt Road/Season 1/Salt Road S01E02 [tmdbid-9].mkv",
    );
    let setup = Setup::new(&[eight]).knowing();
    setup.passed().await;
    setup.correct(eight, json!("tv-5")).await;
    setup.media.file(nine);
    setup.passed().await;

    setup.correct(eight, json!("tv-9")).await;
    std::fs::remove_file(setup.media.0.join(nine)).unwrap();
    setup.passed().await;

    assert_eq!(setup.work_of(eight).await, "tv-9");
}

#[tokio::test]
async fn a_pass_that_failed_on_the_old_work_does_not_make_the_new_one_wait() {
    let setup = Setup::new(&[FILM]);
    let store = &setup.enricher.store;
    let name = Name {
        kind: Kind::Movie,
        title: "Low Tide".into(),
        year: Some(2001),
        tmdb: None,
    };
    let present = [Some(name.clone())];
    store.correct(&name, Some("movie-3"), &present).unwrap();

    store.note_failure(&name, Some("movie-7"), NOW).unwrap();

    assert_eq!(store.matched(&name).unwrap().unwrap().tried_at, 0);
    store.note_failure(&name, Some("movie-3"), NOW).unwrap();
    assert_eq!(store.matched(&name).unwrap().unwrap().tried_at, NOW);
}

#[tokio::test]
async fn a_correction_that_cannot_be_kept_is_a_503() {
    let setup = Setup::new(&[FILM]);
    let id = setup.video(FILM).await["id"].as_str().unwrap().to_owned();
    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    database.execute_batch("DROP TABLE matches").unwrap();

    let body = r#"{"work": null}"#;
    let (status, _) = setup.put(&id, "application/json", body).await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_video_that_cannot_be_looked_for_or_was_not_noted_gets_no_correction() {
    let setup = Setup::new(&[FILM]);
    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    // What a list sees cannot be written down: the file is there, its path is not kept.
    database
        .execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON videos BEGIN SELECT RAISE(ABORT, 'full'); END",
        )
        .unwrap();
    let id = setup.video(FILM).await["id"].as_str().unwrap().to_owned();
    let (json, body) = ("application/json", r#"{"work": null}"#);

    let (status, _) = setup.put(&id, json, body).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    std::fs::remove_dir_all(&setup.media.0).unwrap();
    let (status, _) = setup.put(&id, json, body).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_row_of_an_unknown_kind_is_passed_over() {
    let setup = Setup::new(&[FILM]).knowing();
    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    database
        .execute_batch("INSERT INTO matches VALUES ('book', 'Low Tide', 2001, 0, NULL, 1, 0, 0)")
        .unwrap();

    setup.passed().await;

    assert_eq!(setup.work_of(FILM).await, "movie-7");
}
