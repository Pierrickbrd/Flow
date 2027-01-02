//! The works and their images, as the routes give them.

use std::{
    fs::File,
    sync::{
        Arc,
        mpsc::{Receiver, sync_channel},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use flow_server::{
    api,
    document::{Category, Document},
    images::Images,
    library::Library,
    markers::{Progress, key_of},
    matching::{Kind, Name},
    names::recognize,
    store::Store,
};
use serde_json::{Value, json};
use tower::ServiceExt;

mod common;
use common::Folder;

const EPISODE: &str = "Salt Road/Season 1/Salt Road S01E01.mkv";

/// The routes over a media folder of one series, one film TMDB was found to know, and one
/// video that says nothing.
struct Setup {
    data: Folder,
    media: Folder,
    store: Arc<Store>,
    routes: Router,
    wakes: Receiver<()>,
}

impl Setup {
    fn new() -> Self {
        let (data, media) = (Folder::new(), Folder::new());
        for file in [EPISODE, "Low Tide (2001).mkv", "holiday.mkv"] {
            media.file(file);
        }
        let store = Arc::new(Store::open(&data.0).unwrap());
        let (wake, wakes) = sync_channel(1);
        let routes = api::router(api::App {
            library: Arc::new(Library::new(Some(media.0.clone()))),
            store: store.clone(),
            wake: Some(wake),
            images: Images::new(&data.0),
            tmdb: None,
            log: |_| {},
        });
        Self {
            data,
            media,
            store,
            routes,
            wakes,
        }
    }

    /// As a pass of `enrich` would leave it.
    fn matched(&self, kind: Kind, title: &str, year: Option<u32>, work: &str) {
        let name = Name {
            kind,
            title: title.into(),
            year,
            tmdb: None,
        };
        self.store.save_match(&name, Some(work), 0).unwrap();
    }

    fn kept(&self, work: &str, category: Category, details: Value) {
        let document = Document::of(&details).unwrap();
        self.store.save_work(work, category, &document, 0).unwrap();
    }

    async fn get(&self, uri: &str) -> (StatusCode, Option<String>, Vec<u8>) {
        let request = Request::get(uri).header(header::HOST, "localhost");
        let request = request.body(Body::empty()).unwrap();
        let answer = self.routes.clone().oneshot(request).await.unwrap();
        let kind = answer.headers().get(header::CONTENT_TYPE);
        let kind = kind.map(|kind| kind.to_str().unwrap().to_owned());
        let status = answer.status();
        let body = to_bytes(answer.into_body(), 1 << 20).await.unwrap();
        (status, kind, body.to_vec())
    }

    async fn read(&self, uri: &str) -> (StatusCode, Value) {
        let (status, _, body) = self.get(uri).await;
        (status, serde_json::from_slice(&body).unwrap())
    }

    /// The video of this name in the list.
    async fn video(&self, name: &str) -> Value {
        let (status, list) = self.read("/videos").await;
        assert_eq!(status, StatusCode::OK, "{list}");
        let videos = list["videos"].as_array().unwrap();
        videos.iter().find(|v| v["name"] == name).unwrap().clone()
    }
}

/// A series and a film, both matched and kept.
async fn two_works() -> Setup {
    let setup = Setup::new();
    setup.read("/videos").await;
    setup.matched(Kind::Show, "Salt Road", None, "tv-9");
    setup.matched(Kind::Movie, "Low Tide", Some(2001), "movie-7");
    setup.kept(
        "tv-9",
        Category::Animes,
        json!({"name": "Salt Road", "original_name": "塩の道", "original_language": "ja",
               "first_air_date": "2002-01-01", "poster_path": "/salt.jpg"}),
    );
    setup.kept("movie-7", Category::Films, json!({"title": "Low Tide"}));
    // Kept, but no video of the list leads to it.
    setup.matched(Kind::Movie, "Gone", Some(1990), "movie-8");
    setup.kept("movie-8", Category::Films, json!({"title": "Gone"}));
    setup
}

#[tokio::test]
async fn each_video_of_a_kept_work_says_its_category_and_its_work() {
    let setup = two_works().await;

    let episode = setup.video("Salt Road S01E01").await;
    assert_eq!(
        (&episode["category"], &episode["work"]),
        (&json!("animes"), &json!("tv-9"))
    );
    let other = setup.video("holiday").await;
    assert_eq!((other.get("category"), other.get("work")), (None, None));

    // A match that leads to nothing kept says nothing.
    setup.matched(Kind::Movie, "Low Tide", Some(2001), "movie-99");
    let film = setup.video("Low Tide (2001)").await;
    assert_eq!((film.get("category"), film.get("work")), (None, None));
}

#[tokio::test]
async fn the_works_of_the_videos_are_listed_by_title() {
    let setup = two_works().await;
    for (file, date) in [(EPISODE, 2000), ("Low Tide (2001).mkv", 1000)] {
        let file = File::options().write(true).open(setup.media.0.join(file));
        let date = UNIX_EPOCH + Duration::from_secs(date);
        file.unwrap().set_modified(date).unwrap();
    }
    setup.read("/videos").await;

    let (status, body) = setup.read("/works").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"works": [
            {"id": "movie-7", "category": "films", "title": "Low Tide", "originalTitle": "",
             "originalLanguage": "", "year": null, "poster": null, "genres": [],
             "runtime": null, "added": 1000, "seen": false},
            {"id": "tv-9", "category": "animes", "title": "Salt Road", "originalTitle": "塩の道",
             "originalLanguage": "ja", "year": 2002, "poster": "salt.jpg",
             "genres": [], "runtime": null, "added": 2000, "seen": false, "episodes": 1,
             "seenEpisodes": 0},
        ]})
    );
}

#[tokio::test]
async fn titles_are_sorted_without_case_or_accents() {
    let setup = two_works().await;
    // Neither the order of the identifiers nor that of the bytes is this one.
    setup.kept("movie-7", Category::Films, json!({"title": "zoo"}));
    setup.kept("tv-9", Category::Animes, json!({"name": "Éden"}));

    let (_, body) = setup.read("/works").await;

    let works = body["works"].as_array().unwrap();
    let titles: Vec<_> = works.iter().map(|work| &work["title"]).collect();
    assert_eq!(titles, ["Éden", "zoo"]);
}

/// The identifiers of the works this answers.
async fn listed(setup: &Setup, uri: &str) -> Vec<String> {
    let (status, body) = setup.read(uri).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {body}");
    let works = body["works"].as_array().unwrap().iter();
    works
        .map(|work| work["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn the_works_are_chosen_and_sorted_as_asked() {
    let setup = two_works().await;
    setup.kept(
        "movie-7",
        Category::Films,
        json!({"title": "Low Tide", "release_date": "2001-05-01",
               "genres": [{"id": 1, "name": "Science-Fiction & Fantastique"}]}),
    );
    let film = setup.video("Low Tide (2001)").await["id"].clone();
    let seen = Progress {
        position: 3500.0,
        duration: 3600.0,
        age: 0,
    };
    let now = SystemTime::now();
    setup.store.keep(film.as_str().unwrap(), seen, now).unwrap();

    for (query, expected) in [
        ("sort=title", &["movie-7", "tv-9"][..]),
        ("sort=year", &["tv-9", "movie-7"]),
        ("category=films", &["movie-7"]),
        ("category=animes&sort=added", &["tv-9"]),
        ("category=series", &[]),
        ("genre=Science-Fiction%20%26%20Fantastique", &["movie-7"]),
        ("year=2002", &["tv-9"]),
        ("unseen=true", &["tv-9"]),
        ("unseen=false", &["movie-7", "tv-9"]),
        ("category=films&unseen=true", &[]),
    ] {
        assert_eq!(listed(&setup, &format!("/works?{query}")).await, expected);
    }
}

#[tokio::test]
async fn the_filters_are_those_of_the_works_there_are_in_a_category() {
    let setup = two_works().await;
    setup.kept(
        "movie-7",
        Category::Films,
        json!({"title": "Low Tide", "release_date": "2001-05-01",
               "genres": [{"id": 1, "name": "Drame"}]}),
    );
    // No video leads to it.
    setup.kept(
        "movie-8",
        Category::Films,
        json!({"title": "Gone", "genres": [{"id": 2, "name": "Crime"}]}),
    );

    for (uri, genres, years) in [
        ("/works/filters", json!(["Drame"]), json!([2002, 2001])),
        (
            "/works/filters?category=films",
            json!(["Drame"]),
            json!([2001]),
        ),
        ("/works/filters?category=series", json!([]), json!([])),
    ] {
        let (status, body) = setup.read(uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
        assert_eq!(body, json!({"genres": genres, "years": years}), "{uri}");
    }
}

#[tokio::test]
async fn a_query_that_is_not_one_is_refused() {
    let setup = two_works().await;

    for query in [
        "category=movies",
        "category=",
        "year=recent",
        "year=-1",
        "unseen=yes",
        "sort=rating",
        "page=2",
        "sort=title&sort=year",
        "genre=a&genre=b",
        "q=",
        "q=+++",
        "q=a&q=b",
        &format!("q={}", "a".repeat(201)),
    ] {
        let (status, body) = setup.read(&format!("/works?{query}")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{query}");
        assert!(body["error"].is_string(), "{query}");
    }
    for query in [
        "category=movies",
        "sort=title",
        "category=films&category=films",
    ] {
        for path in ["/works/filters", "/home"] {
            let (status, body) = setup.read(&format!("{path}?{query}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{path}?{query}");
            assert!(body["error"].is_string(), "{path}?{query}");
        }
    }
}

#[tokio::test]
async fn a_work_that_cannot_be_read_back_is_not_listed() {
    let setup = two_works().await;
    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    database
        .execute_batch("UPDATE works SET document = 'unreadable' WHERE id = 'movie-7'")
        .unwrap();

    let (_, body) = setup.read("/works").await;

    assert_eq!(body["works"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_work_is_given_whole() {
    let setup = two_works().await;
    let video = setup.video("Salt Road S01E01").await["id"].clone();

    let (status, body) = setup.read("/works/tv-9").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"id": "tv-9", "category": "animes", "title": "Salt Road", "originalTitle": "塩の道",
               "originalLanguage": "ja", "year": 2002, "overview": "", "genres": [], "cast": [],
               "poster": "salt.jpg", "backdrop": null, "logo": null, "imdbId": null,
               "openSeason": 1,
               "seasons": [{"number": 1, "title": "", "onDisk": true, "seenEpisodes": 0, "episodes": [
                   {"number": 1, "title": "", "overview": "", "still": null, "runtime": null,
                    "airDate": null, "video": video, "progress": null, "seen": false}]}],
               "rating": null, "runtime": null, "endYear": null, "creators": [],
               "certification": null,
               "resume": {"video": video, "season": 1, "episode": 1, "position": 0.0}})
    );
    for unknown in ["/works/tv-1", "/works/nonsense"] {
        let (status, body) = setup.read(unknown).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{unknown}");
        assert_eq!(body, json!({"error": "no such work"}));
    }
}

#[tokio::test]
async fn an_image_of_the_folder_is_sent_with_its_type() {
    let setup = Setup::new();
    let images = Images::new(&setup.data.0);
    images.save("a.jpg", b"jpeg", 0).unwrap();
    images.save("b.png", b"png", 0).unwrap();

    for (name, kind, content) in [
        ("a.jpg", "image/jpeg", &b"jpeg"[..]),
        ("b.png", "image/png", b"png"),
    ] {
        let sent = setup.get(&format!("/images/{name}")).await;
        assert_eq!(sent, (StatusCode::OK, Some(kind.into()), content.to_vec()));
    }
    assert!(setup.wakes.try_recv().is_err());
}

#[tokio::test]
async fn a_name_that_is_not_an_image_never_leaves_the_folder() {
    let setup = Setup::new();
    Images::new(&setup.data.0)
        .save("a.jpg", b"jpeg", 0)
        .unwrap();
    std::fs::write(setup.data.0.join("secret.jpg"), "secret").unwrap();

    for name in [
        "..%2Fsecret.jpg",
        "%2e%2e%2Fsecret.jpg",
        "..%2Fflow.db",
        "%2Fetc%2Fpasswd",
        "a.svg",
        "a.jpg%00",
        "..",
    ] {
        let (status, body) = setup.read(&format!("/images/{name}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{name}");
        assert_eq!(body, json!({"error": "no such image"}));
    }
    assert!(setup.wakes.try_recv().is_err());
}

#[tokio::test]
async fn a_missing_image_is_a_404_that_asks_for_a_pass() {
    let setup = Setup::new();

    let (status, body) = setup.read("/images/a.jpg").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, json!({"error": "no such image"}));
    assert_eq!(setup.wakes.try_recv(), Ok(()));
}

#[tokio::test]
async fn a_database_that_fails_is_a_503() {
    let setup = two_works().await;
    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    database.execute_batch("DROP TABLE works").unwrap();

    for uri in [
        "/videos",
        "/works",
        "/works/filters",
        "/works/tv-9",
        "/home",
    ] {
        let (status, _, _) = setup.get(uri).await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
    }
}

#[tokio::test]
async fn a_work_whole_says_what_the_screens_show_and_not_its_version() {
    let setup = two_works().await;
    setup.kept(
        "movie-7",
        Category::Films,
        json!({"title": "Low Tide", "vote_average": 7.8, "vote_count": 3, "runtime": 97,
               "credits": {"crew": [{"job": "Director", "name": "Ana"}]}}),
    );

    let (status, work) = setup.read("/works/movie-7").await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (&work["rating"], &work["runtime"], &work["creators"]),
        (&json!(7.8), &json!(97), &json!(["Ana"]))
    );
    assert_eq!(
        (work.get("endYear"), work.get("certification")),
        (Some(&Value::Null), Some(&Value::Null))
    );
    assert_eq!(work.get("version"), None);
}

#[tokio::test]
async fn a_work_whole_says_what_is_on_the_disk_and_where_it_was_left() {
    let setup = two_works().await;
    let mut document = Document::of(&json!({"name": "Salt Road"})).unwrap();
    let season = json!({"episodes": [{"episode_number": 1}, {"episode_number": 2}]});
    document.add_season(1, String::new(), &season);
    setup
        .store
        .save_work("tv-9", Category::Animes, &document, 0)
        .unwrap();
    let (episode, film) = (
        setup.video("Salt Road S01E01").await["id"].clone(),
        setup.video("Low Tide (2001)").await["id"].clone(),
    );
    let progress = Progress {
        position: 600.0,
        duration: 3600.0,
        age: 0,
    };
    for id in [&episode, &film] {
        let id = id.as_str().unwrap();
        setup.store.keep(id, progress, SystemTime::now()).unwrap();
    }

    let (_, series) = setup.read("/works/tv-9").await;
    let (_, movie) = setup.read("/works/movie-7").await;

    let kept = json!({"position": 600.0, "duration": 3600.0});
    let [first, second] = [0, 1].map(|at| &series["seasons"][0]["episodes"][at]);
    assert_eq!(
        (&first["video"], &first["progress"], &first["seen"]),
        (&episode, &kept, &json!(false))
    );
    assert_eq!(
        (&second["video"], &second["progress"], &second["seen"]),
        (&Value::Null, &Value::Null, &json!(false))
    );
    assert_eq!(
        series["resume"],
        json!({"video": episode, "season": 1, "episode": 1, "position": 600.0})
    );
    assert_eq!((&movie["video"], &movie["progress"]), (&film, &kept));

    // Its end credits are found to start before that.
    let key = key_of(&recognize(EPISODE.as_ref()), "tv-9").unwrap();
    let later = Progress {
        position: 2000.0,
        ..progress
    };
    let id = episode.as_str().unwrap();
    setup.store.keep(id, later, SystemTime::now()).unwrap();
    setup.store.save_marker(&key, Some(1900.0), 0).unwrap();
    let (_, series) = setup.read("/works/tv-9").await;
    assert_eq!(series["seasons"][0]["episodes"][0]["seen"], true);
}

#[tokio::test]
async fn a_video_that_is_gone_is_not_on_the_page_of_its_work() {
    let setup = two_works().await;
    std::fs::remove_file(setup.media.0.join("Low Tide (2001).mkv")).unwrap();
    setup.read("/videos").await;

    let (_, film) = setup.read("/works/movie-7").await;

    assert_eq!(
        (&film["video"], &film["resume"]),
        (&Value::Null, &Value::Null)
    );
}

/// Every video of the folder left ten minutes in, the last of these the last played.
async fn all_started(setup: &Setup) {
    for (name, ago) in [
        ("holiday", 30),
        ("Low Tide (2001)", 20),
        ("Salt Road S01E01", 10),
    ] {
        let id = setup.video(name).await["id"].clone();
        let progress = Progress {
            position: 600.0,
            duration: 3600.0,
            age: ago,
        };
        let id = id.as_str().unwrap();
        setup.store.keep(id, progress, SystemTime::now()).unwrap();
    }
}

fn titles(row: &Value) -> Vec<&str> {
    let items = row.as_array().unwrap().iter();
    items.map(|item| item["title"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn the_home_page_has_its_rows_of_everything_or_of_a_category() {
    let setup = two_works().await;
    setup.kept(
        "movie-7",
        Category::Films,
        json!({"title": "Low Tide", "backdrop_path": "/tide.jpg"}),
    );
    all_started(&setup).await;

    for (uri, featured, resume, recent) in [
        (
            "/home",
            &["Low Tide"][..],
            &["Salt Road", "Low Tide", "holiday"][..],
            &["Low Tide", "Salt Road"][..],
        ),
        (
            "/home?category=films",
            &["Low Tide"],
            &["Low Tide"],
            &["Low Tide"],
        ),
        ("/home?category=animes", &[], &["Salt Road"], &["Salt Road"]),
        ("/home?category=series", &[], &[], &[]),
    ] {
        let (status, body) = setup.read(uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        assert_eq!(titles(&body["featured"]), featured, "{uri}");
        assert_eq!(titles(&body["resume"]), resume, "{uri}");
        assert_eq!(body["next"], json!([]), "{uri}");
        let mut added = titles(&body["recent"]);
        added.sort();
        assert_eq!(added, recent, "{uri}");
    }
}

#[tokio::test]
async fn a_video_whose_work_cannot_be_read_back_is_taken_up_by_its_name() {
    let setup = two_works().await;
    all_started(&setup).await;
    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    database
        .execute_batch("UPDATE works SET document = 'unreadable'")
        .unwrap();

    let (_, all) = setup.read("/home").await;
    let (_, films) = setup.read("/home?category=films").await;

    assert_eq!(
        titles(&all["resume"]),
        ["Salt Road S01E01", "Low Tide (2001)", "holiday"]
    );
    assert_eq!(films["resume"], json!([]));
}

#[tokio::test]
async fn a_search_finds_the_works_and_the_videos_without_one() {
    let setup = two_works().await;
    let holiday = setup.video("holiday").await["id"].clone();
    let file = json!({"video": holiday, "title": "holiday", "folder": "", "recognised": null});

    for (query, works, files) in [
        // "Low Tide" and "holiday" both hold it.
        ("q=l", &["movie-7", "tv-9"][..], json!([file])),
        ("q=+HOLI%20day+", &[], json!([file])),
        ("q=%E5%A1%A9", &["tv-9"], json!([])),
        ("q=l&category=films", &["movie-7"], json!([])),
        // The name of a file whose work is there finds the work, and not the file.
        ("q=low+tide", &["movie-7"], json!([])),
        ("q=low+tide+(2001)", &[], json!([])),
    ] {
        let uri = format!("/works?{query}");
        assert_eq!(listed(&setup, &uri).await, works, "{query}");
        let (_, body) = setup.read(&uri).await;
        assert_eq!(body["files"], files, "{query}");
    }
    let long = "%C3%A9".repeat(200);
    let (status, _) = setup.read(&format!("/works?q={long}")).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_video_whose_work_cannot_be_read_back_is_found_by_its_name() {
    let setup = two_works().await;
    let film = setup.video("Low Tide (2001)").await["id"].clone();
    let database = rusqlite::Connection::open(setup.data.0.join("flow.db")).unwrap();
    database
        .execute_batch("UPDATE works SET document = 'unreadable' WHERE id = 'movie-7'")
        .unwrap();

    let (_, body) = setup.read("/works?q=tide").await;

    assert_eq!(
        body,
        json!({"works": [], "files": [{"video": film, "title": "Low Tide (2001)", "folder": "",
            "recognised": {"type": "movie", "title": "Low Tide"}}]})
    );
}
