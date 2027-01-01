//! Where the end credits of a video start, and what that changes to its being seen.

use std::{
    cell::RefCell,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};

use axum::{
    body::{Body, to_bytes},
    http::{Request, header},
};
use flow_server::{
    api,
    credits::{self, Credits},
    enrich::Enricher,
    images::Images,
    library::Library,
    markers::{self, Progress},
    store::Store,
    tmdb::{Tmdb, token},
};
use rusqlite::Connection;
use serde_json::{Value, json};
use tower::ServiceExt;

mod common;
use common::{Folder, fake::Fake};

const DAY: i64 = 24 * 3600;
const WEEK: i64 = 7 * DAY;
const NOW: i64 = 1_800_000_000;
const FILM: &str = "Low Tide (2001).mkv";
const EPISODE: &str = "Salt Road/Season 1/Salt Road S01E02.mkv";

thread_local! {
    static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn log(line: &str) {
    LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned()));
}

struct Setup {
    data: Folder,
    media: Folder,
    tmdb: Fake,
    /// Where `tmdb` answers.
    address: String,
    first: Fake,
    second: Fake,
    enricher: Enricher,
}

impl Setup {
    /// A store that has listed these files; TMDB knows the film "Low Tide" (movie-7,
    /// tt0000007) and the series "Salt Road" (tv-9, tt0000009).
    fn new(files: &[&str]) -> Self {
        let (data, media) = (Folder::new(), Folder::new());
        for file in files {
            media.file(file);
        }
        let store = Arc::new(Store::open(&data.0).unwrap());
        let mut listing = Library::new(Some(media.0.clone())).videos().unwrap();
        store.remember(&mut listing).unwrap();
        let (tmdb, base) = Fake::start();
        tmdb.film(7, "Low Tide", 2001);
        tmdb.says(
            "movie/7",
            json!({"title": "Low Tide", "external_ids": {"imdb_id": "tt0000007"}}),
        );
        tmdb.says(
            "search/tv?query=Salt%20Road",
            json!({"results": [{"id": 9, "name": "Salt Road"}]}),
        );
        tmdb.says(
            "tv/9",
            json!({"name": "Salt Road", "external_ids": {"imdb_id": "tt0000009"}}),
        );
        std::fs::write(data.0.join("tmdb-token"), "invented").unwrap();
        let address = base.api.clone();
        let client = Tmdb::new(token(&data.0).unwrap(), base);
        let mut enricher = Enricher::new(store, Images::new(&data.0), Some(client), log);
        let (first, one) = Fake::start();
        let (second, other) = Fake::start();
        enricher.credits = Some(Credits::new(credits::Base {
            theintrodb: one.api,
            introdb: other.api,
            gap: Duration::ZERO,
            timeout: Duration::from_secs(10),
        }));
        Self {
            data,
            media,
            tmdb,
            address,
            first,
            second,
            enricher,
        }
    }

    fn pass(&self, now: i64) {
        let _ = self.enricher.pass(now);
    }

    /// The markers kept, by work, season and episode.
    fn kept(&self) -> Vec<(String, u32, u32, Option<f64>)> {
        let database = Connection::open(self.data.0.join("flow.db")).unwrap();
        let mut query = database
            .prepare("SELECT work, season, episode, credits FROM markers ORDER BY 1, 2, 3")
            .unwrap();
        let rows = query.query_map((), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        });
        rows.unwrap().map(Result::unwrap).collect()
    }

    async fn videos(&self) -> Vec<Value> {
        let routes = api::router(api::App {
            library: Arc::new(Library::new(Some(self.media.0.clone()))),
            store: self.enricher.store.clone(),
            wake: None,
            images: Images::new(&self.data.0),
            tmdb: None,
            log,
        });
        let request = Request::get("/videos").header(header::HOST, "localhost");
        let answer = routes.oneshot(request.body(Body::empty()).unwrap());
        let body = to_bytes(answer.await.unwrap().into_body(), 1 << 20);
        let body: Value = serde_json::from_slice(&body.await.unwrap()).unwrap();
        body["videos"].as_array().unwrap().clone()
    }

    fn left_at(&self, id: &str, position: f64) {
        let progress = Progress {
            position,
            duration: 1000.0,
            age: 0,
        };
        let store = &self.enricher.store;
        store.keep(id, progress, SystemTime::now()).unwrap();
    }
}

fn credits_at(seconds: u64) -> Value {
    json!({"credits": [{"start_ms": seconds * 1000, "end_ms": null}]})
}

fn outro_at(seconds: u64) -> Value {
    json!({"intro": null, "outro": {"start_ms": seconds * 1000}})
}

const OF_FILM: &str = "/v3/media?tmdb_id=7";
const OF_EPISODE: &str = "/v3/media?tmdb_id=9&season=1&episode=2";
const THEN_FILM: &str = "/segments?imdb_id=tt0000007&is_movie=true";
const THEN_EPISODE: &str = "/segments?imdb_id=tt0000009&season=1&episode=2";

fn film(credits: Option<f64>) -> (String, u32, u32, Option<f64>) {
    ("movie-7".into(), 0, 0, credits)
}

#[test]
fn a_video_is_seen_past_its_credits_or_else_past_nine_tenths() {
    let seen = |credits| markers::seen_past(1000.0, credits);
    assert_eq!(seen(None), 900.0);
    assert_eq!(seen(Some(950.0)), 950.0);
    assert_eq!(seen(Some(500.0)), 500.0);
    assert_eq!(seen(Some(1000.0)), 1000.0);
    // The markers of another cut.
    assert_eq!(seen(Some(499.0)), 900.0);
    assert_eq!(seen(Some(1001.0)), 900.0);
    assert_eq!(seen(Some(f64::NAN)), 900.0);
}

#[test]
fn an_incomplete_or_odd_answer_gives_no_marker() {
    let odd = [
        json!(null),
        json!([]),
        json!({"credits": [], "outro": null}),
        json!({"credits": [{"start_ms": null}], "outro": {"start_ms": null}}),
        json!({"credits": {"start_ms": 1}, "outro": 5}),
        json!({"credits": [{"start_ms": "12"}], "outro": {"start_ms": -4}}),
        json!({"credits": [{"start_ms": 0}], "outro": {}}),
    ];
    for answer in odd {
        assert_eq!(markers::theintrodb(&answer), None, "{answer}");
        assert_eq!(markers::introdb(&answer), None, "{answer}");
    }
    assert_eq!(markers::theintrodb(&credits_at(12)), Some(12.0));
    assert_eq!(markers::introdb(&outro_at(12)), Some(12.0));
}

#[test]
fn theintrodb_is_asked_first_and_introdb_when_it_knows_nothing() {
    let setup = Setup::new(&[FILM, EPISODE]);
    setup.first.says(OF_EPISODE, credits_at(800));
    setup.second.says(THEN_FILM, outro_at(700));

    setup.pass(NOW);

    let episode = ("tv-9".into(), 1, 2, Some(800.0));
    assert_eq!(setup.kept(), [film(Some(700.0)), episode]);
    assert_eq!(setup.first.asked(), [OF_FILM, OF_EPISODE]);
    assert_eq!(setup.second.asked(), [THEN_FILM]);
    // Neither is ever given the token of TMDB.
    let heads = [setup.first.heads(), setup.second.heads()].concat();
    assert_eq!(heads.len(), 3);
    for head in heads {
        let head = head.to_lowercase();
        assert!(
            !head.contains("authorization") && !head.contains("invented"),
            "{head}"
        );
    }
}

#[test]
fn what_neither_knows_is_kept_as_such_and_asked_again_after_thirty_days() {
    let setup = Setup::new(&[EPISODE]);

    setup.pass(NOW);

    assert_eq!(setup.kept(), [("tv-9".into(), 1, 2, None)]);
    assert_eq!(setup.second.asked(), [THEN_EPISODE]);
    setup.first.asked();
    setup.pass(NOW + 30 * DAY - 1);
    assert!(setup.first.asked().is_empty());
    setup.first.says(OF_EPISODE, credits_at(800));
    setup.pass(NOW + 30 * DAY);
    assert_eq!(setup.kept(), [("tv-9".into(), 1, 2, Some(800.0))]);
}

#[test]
fn a_file_of_several_episodes_and_a_video_without_a_work_are_not_asked() {
    let setup = Setup::new(&[
        "Salt Road/Season 1/Salt Road S01E01-E02.mkv",
        "Unheard Of (1999).mkv",
    ]);

    setup.pass(NOW);

    assert!(setup.first.asked().is_empty() && setup.second.asked().is_empty());
}

#[test]
fn introdb_is_not_asked_of_a_work_without_an_identifier_of_its_own() {
    let setup = Setup::new(&[FILM]);
    setup.tmdb.says("movie/7", json!({"title": "Low Tide"}));

    setup.pass(NOW);

    assert_eq!(setup.kept(), [film(None)]);
    assert!(setup.second.asked().is_empty());
}

#[test]
fn a_service_that_asks_to_wait_is_left_alone_and_the_other_still_asked() {
    let setup = Setup::new(&[FILM, EPISODE]);
    let busy = "429 Too Many Requests\r\nRetry-After: 900";
    setup.first.raw(OF_FILM, busy, "");
    setup.second.says(THEN_FILM, outro_at(700));

    setup.pass(NOW);

    // The second said nothing of the episode, the first could not: asked again a week later.
    let episode = ("tv-9".into(), 1, 2, None);
    assert_eq!(setup.kept(), [film(Some(700.0)), episode]);
    assert_eq!(setup.first.asked(), [OF_FILM]);
    assert_eq!(setup.second.asked(), [THEN_FILM, THEN_EPISODE]);
    assert!(LOGGED.with_borrow(|lines| lines.contains(&"TheIntroDB asks to wait".into())));

    setup.first.says(OF_EPISODE, credits_at(800));
    setup.pass(NOW + WEEK - 1);
    assert!(setup.first.asked().is_empty() && setup.second.asked().is_empty());
    setup.pass(NOW + WEEK);
    assert_eq!(setup.first.asked(), [OF_EPISODE]);
}

#[test]
fn it_is_not_asked_again_before_the_time_it_gave() {
    let setup = Setup::new(&[FILM]);
    let busy = "429 Too Many Requests\r\nRetry-After: 900";
    setup.first.raw(OF_FILM, busy, "");
    setup.second.raw(THEN_FILM, "403 Forbidden", "");

    setup.pass(NOW);

    // Neither could say: nothing is kept.
    assert!(setup.kept().is_empty());
    setup.first.asked();
    setup.second.asked();
    setup.pass(NOW + 299);
    assert!(setup.first.asked().is_empty() && setup.second.asked().is_empty());
    setup.second.says(THEN_FILM, outro_at(700));
    setup.pass(NOW + 899);
    assert!(setup.first.asked().is_empty());
    assert_eq!(setup.second.asked(), [THEN_FILM]);
    assert_eq!(setup.kept(), [film(Some(700.0))]);
}

#[test]
fn a_marker_is_not_lost_when_it_cannot_be_asked_again() {
    let setup = Setup::new(&[FILM]);
    setup.first.says(OF_FILM, credits_at(800));
    setup.pass(NOW);
    setup.first.raw(OF_FILM, "500 Internal Server Error", "");

    setup.pass(NOW + 30 * DAY);

    assert_eq!(setup.kept(), [film(Some(800.0))]);
    // Nor by a page that says nothing of the video, nor by a refusal of this request.
    for (day, status) in [
        (37, "200 OK"),
        (44, "400 Bad Request"),
        (51, "422 Unprocessable"),
    ] {
        setup.first.raw(OF_FILM, status, "<html>");
        setup.first.asked();
        setup.pass(NOW + day * DAY);
        assert_eq!(setup.first.asked(), [OF_FILM], "{status}");
        assert_eq!(setup.kept(), [film(Some(800.0))], "{status}");
    }
}

#[test]
fn an_answer_that_cannot_be_read_is_asked_again_a_week_later() {
    let setup = Setup::new(&[FILM]);
    setup.first.raw(OF_FILM, "200 OK", "<html>");
    setup
        .second
        .raw(THEN_FILM, "200 OK", &" ".repeat(8 * 1024 * 1024 + 1));

    setup.pass(NOW);

    assert_eq!(setup.kept(), [film(None)]);
    setup.first.asked();
    setup.pass(NOW + WEEK - 1);
    assert!(setup.first.asked().is_empty());
    setup.first.says(OF_FILM, credits_at(800));
    setup.pass(NOW + WEEK);
    assert_eq!(setup.kept(), [film(Some(800.0))]);
}

#[test]
fn a_video_a_service_always_fails_on_does_not_keep_the_others_waiting() {
    let setup = Setup::new(&[FILM, EPISODE]);
    setup.tmdb.says("movie/7", json!({"title": "Low Tide"}));
    setup.first.raw(OF_FILM, "500 Internal Server Error", "");
    setup.first.says(OF_EPISODE, credits_at(800));

    setup.pass(NOW);

    let episode = ("tv-9".into(), 1, 2, Some(800.0));
    assert_eq!(setup.kept(), [film(None), episode]);
    setup.first.asked();
    setup.pass(NOW + WEEK);
    assert_eq!(setup.first.asked(), [OF_FILM]);
}

#[test]
fn a_clock_set_back_by_more_than_a_day_asks_again() {
    assert!(!markers::is_due(NOW, NOW - DAY));
    assert!(markers::is_due(NOW, NOW - DAY - 1));
    assert!(!markers::is_due(NOW, NOW + 30 * DAY - 1));
    assert!(markers::is_due(NOW, NOW + 30 * DAY));
}

#[test]
fn a_wait_counts_from_when_it_was_asked_however_long_the_pass_had_run() {
    let setup = Setup::new(&[FILM]);
    let (_, slow) = setup.tmdb.answer("movie/7");
    setup.tmdb.raw("movie/7", "late 200 OK", &slow);
    let busy = "429 Too Many Requests\r\nRetry-After: 900";
    setup.first.raw(OF_FILM, busy, "");
    setup.second.raw(THEN_FILM, "403 Forbidden", "");

    setup.pass(NOW);

    setup.first.asked();
    setup.pass(NOW + 900);
    assert!(setup.first.asked().is_empty());
    setup.pass(NOW + 960);
    assert_eq!(setup.first.asked(), [OF_FILM]);
}

#[test]
fn each_request_waits_for_the_gap_before_it() {
    let mut setup = Setup::new(&[FILM]);
    let (first, one) = Fake::start();
    let (second, other) = Fake::start();
    setup.enricher.credits = Some(Credits::new(credits::Base {
        theintrodb: one.api,
        introdb: other.api,
        gap: Duration::from_millis(300),
        timeout: Duration::from_secs(10),
    }));

    let before = Instant::now();
    setup.pass(NOW);

    assert!(before.elapsed() >= Duration::from_millis(600));
    assert_eq!((first.asked().len(), second.asked().len()), (1, 1));
}

#[test]
fn markers_are_asked_when_tmdb_fails_and_without_a_token() {
    let mut setup = Setup::new(&[FILM]);
    setup.pass(NOW);
    setup.media.file(EPISODE);
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup
        .tmdb
        .raw("search/tv?query=Salt%20Road", "503 Service Unavailable", "");
    setup.first.says(OF_FILM, credits_at(800));

    assert!(setup.enricher.pass(NOW + 30 * DAY).is_err());

    assert_eq!(setup.kept(), [film(Some(800.0))]);
    setup.first.says(OF_FILM, credits_at(801));
    setup.enricher.tmdb = None;
    setup.pass(NOW + 60 * DAY);
    assert_eq!(setup.kept(), [film(Some(801.0))]);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_gives_the_marker_and_takes_up_again_only_what_is_before_it() {
    let setup = Setup::new(&[FILM, EPISODE, "Unheard Of (1999).mkv"]);
    setup.first.says(OF_FILM, credits_at(950));
    setup.first.says(OF_EPISODE, credits_at(400));
    // A thread of its own, as in the server: the clients block.
    let setup = tokio::task::spawn_blocking(move || {
        setup.pass(NOW);
        setup
    });
    let setup = setup.await.unwrap();
    let videos = setup.videos().await;
    let of = |videos: &[Value], name: &str| -> Value {
        videos.iter().find(|v| v["name"] == name).unwrap().clone()
    };
    let (tide, salt, unheard) = ("Low Tide (2001)", "Salt Road S01E02", "Unheard Of (1999)");
    assert_eq!(of(&videos, tide)["seenFrom"], json!(950.0));
    // Before half the duration, which only the one who knows it can say: given as it is.
    assert_eq!(of(&videos, salt)["seenFrom"], json!(400.0));
    assert!(of(&videos, unheard).get("seenFrom").is_none());

    for name in [tide, salt, unheard] {
        let id = of(&videos, name)["id"].as_str().unwrap().to_owned();
        setup.left_at(&id, 920.0);
    }

    let videos = setup.videos().await;
    assert_eq!(of(&videos, tide)["progress"]["position"], json!(920.0));
    assert!(of(&videos, salt).get("progress").is_none());
    assert!(of(&videos, unheard).get("progress").is_none());
    let id = of(&videos, tide)["id"].as_str().unwrap().to_owned();
    setup.left_at(&id, 951.0);
    assert!(of(&setup.videos().await, tide).get("progress").is_none());
}

/// Five episodes, TheIntroDB failing on each but those given.
fn failing_but(known: &[u32]) -> Setup {
    let files: Vec<String> = (1..=5)
        .map(|n| format!("Salt Road/Season 1/Salt Road S01E0{n}.mkv"))
        .collect();
    let setup = Setup::new(&files.iter().map(String::as_str).collect::<Vec<_>>());
    for n in 1..=5 {
        let asked = format!("/v3/media?tmdb_id=9&season=1&episode={n}");
        if known.contains(&n) {
            setup.first.says(&asked, credits_at(800));
        } else {
            setup.first.raw(&asked, "500 Internal Server Error", "");
        }
    }
    setup
}

#[test]
fn a_service_failing_for_everyone_is_left_alone_after_three_in_a_row() {
    let setup = failing_but(&[]);

    setup.pass(NOW);

    assert_eq!(setup.first.asked().len(), 3);
    assert_eq!(setup.second.asked().len(), 5);
    // Once the pause has passed, one request says whether it is back.
    setup.pass(NOW + WEEK);
    assert_eq!(setup.first.asked().len(), 1);
}

#[test]
fn an_answer_ends_the_row_of_failures() {
    let setup = failing_but(&[3]);

    setup.pass(NOW);

    assert_eq!(setup.first.asked().len(), 5);
}

#[test]
fn a_request_that_times_out_is_of_its_video_alone() {
    let mut setup = Setup::new(&[FILM, EPISODE]);
    let (first, one) = Fake::start();
    let (_second, other) = Fake::start();
    first.raw(OF_FILM, "late 200 OK", "{}");
    setup.enricher.credits = Some(Credits::new(credits::Base {
        theintrodb: one.api,
        introdb: other.api,
        gap: Duration::ZERO,
        timeout: Duration::from_millis(600),
    }));

    setup.pass(NOW);

    assert_eq!(first.asked(), [OF_FILM, OF_EPISODE]);
    assert!(
        LOGGED.with_borrow(|lines| lines.contains(&"TheIntroDB did not answer in time".into()))
    );
}

#[test]
fn woken_between_two_markers_it_starts_over() {
    let mut setup = Setup::new(&[FILM, EPISODE]);
    // One stand-in for all, to see in which order they are asked.
    let fake = setup.tmdb.clone();
    let (_, other) = Fake::start();
    fake.film(8, "High Tide", 2002);
    fake.raw(OF_FILM, "late 200 OK", "{}");
    setup.enricher.credits = Some(Credits::new(credits::Base {
        theintrodb: setup.address.clone(),
        introdb: other.api,
        gap: Duration::ZERO,
        timeout: Duration::from_secs(10),
    }));
    let store = setup.enricher.store.clone();
    let media = setup.media;
    let mut asked = Vec::new();
    let mut until = |sought: &str| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !asked.iter().any(|one| one == sought) {
            assert!(Instant::now() < deadline, "{sought}");
            std::thread::sleep(Duration::from_millis(10));
            asked.extend(fake.asked());
        }
        asked.clone()
    };

    let wake = setup.enricher.spawn();
    until(OF_FILM);
    media.file("High Tide (2002).mkv");
    let mut listing = Library::new(Some(media.0.clone())).videos().unwrap();
    store.remember(&mut listing).unwrap();
    wake.send(()).unwrap();
    let asked = until(OF_EPISODE);

    let at = |sought: &str| asked.iter().position(|one| one == sought).unwrap();
    assert!(at("movie/8") < at(OF_EPISODE), "{asked:?}");
}

#[test]
fn a_wake_does_not_cut_the_markers_of_a_pass_that_failed() {
    let setup = Setup::new(&[FILM, EPISODE]);
    setup.pass(NOW);
    setup.tmdb.raw(
        "search/movie?query=High%20Tide&primary_release_year=2002",
        "503 Service Unavailable",
        "",
    );
    setup.media.file("High Tide (2002).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    let database = Connection::open(setup.data.0.join("flow.db")).unwrap();
    database.execute_batch("DELETE FROM markers").unwrap();

    // Already waiting when the pass reaches the markers.
    let (wake, wakes) = std::sync::mpsc::sync_channel(1);
    wake.send(()).unwrap();
    let wake = RefCell::new(Some(wake));
    let kept = RefCell::new(Vec::new());
    setup.enricher.run(wakes, |_| {
        if kept.borrow().is_empty() {
            *kept.borrow_mut() = setup.kept();
        }
        wake.borrow_mut().take();
    });

    assert_eq!(kept.into_inner().len(), 2);
}
