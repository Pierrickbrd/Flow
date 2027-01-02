use std::{
    cell::RefCell,
    net::TcpListener,
    sync::{Arc, mpsc::sync_channel},
    thread,
    time::Duration,
};

use flow_server::{
    document::Category,
    enrich::Enricher,
    images::Images,
    library::Library,
    matching::{Kind, Name, name_of},
    store::Store,
    tmdb::{Base, Tmdb, token},
};
use rusqlite::Connection;
use serde_json::json;

mod common;
use common::{Folder, fake::Fake};

const DAY: i64 = 24 * 3600;
const NOW: i64 = 1_800_000_000;
const FIVE_MINUTES: Duration = Duration::from_secs(300);

thread_local! {
    static LOGGED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// A server's store that has listed these files, and what completes it.
struct Setup {
    data: Folder,
    media: Folder,
    fake: Fake,
    enricher: Enricher,
}

impl Setup {
    fn new(files: &[&str]) -> Self {
        let (data, media) = (Folder::new(), Folder::new());
        for file in files {
            media.file(file);
        }
        let store = Arc::new(Store::open(&data.0).unwrap());
        let mut listing = Library::new(Some(media.0.clone())).videos().unwrap();
        store.remember(&mut listing).unwrap();
        let (fake, base) = Fake::start();
        std::fs::write(data.0.join("tmdb-token"), "invented").unwrap();
        let tmdb = Tmdb::new(token(&data.0).unwrap(), base);
        let enricher = Enricher::new(store, Images::new(&data.0), Some(tmdb), |line| {
            LOGGED.with_borrow_mut(|lines| lines.push(line.to_owned()));
        });
        Self {
            data,
            media,
            fake,
            enricher,
        }
    }

    fn matched(&self, kind: Kind, title: &str, year: Option<u32>) -> Option<Option<String>> {
        let name = Name {
            kind,
            title: title.into(),
            year,
            tmdb: None,
        };
        let found = self.enricher.store.matched(&name).unwrap();
        found.map(|found| found.work)
    }

    /// The work of a film named with this identifier.
    fn numbered(&self, title: &str, year: u32, id: u64) -> Option<Option<String>> {
        let name = Name {
            tmdb: Some(id),
            ..movie(title, year)
        };
        let found = self.enricher.store.matched(&name).unwrap();
        found.map(|found| found.work)
    }

    fn film(&self, title: &str, year: u32) -> Option<Option<String>> {
        self.matched(Kind::Movie, title, Some(year))
    }

    fn fetched_at(&self, work: &str) -> Option<i64> {
        let kept = self.enricher.store.work(work).unwrap();
        kept.map(|kept| kept.fetched_at)
    }

    fn sql(&self, sql: &str) {
        let database = Connection::open(self.data.0.join("flow.db")).unwrap();
        database.execute_batch(sql).unwrap();
    }
}

fn movie(title: &str, year: u32) -> Name {
    Name {
        kind: Kind::Movie,
        title: title.into(),
        year: Some(year),
        tmdb: None,
    }
}

fn work(id: &str) -> Option<Option<String>> {
    Some(Some(id.into()))
}

#[test]
fn a_film_and_every_episode_of_a_series_are_recognised_and_kept() {
    let setup = Setup::new(&[
        "Low Tide (2001).mkv",
        "Salt Road/Season 1/Salt Road S01E01.mkv",
        "Salt Road/Season 1/Salt Road S01E02.mkv",
        "holiday.mkv",
    ]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.fake.says(
        "search/tv?query=Salt%20Road",
        json!({"results": [{"id": 9, "name": "Salt Road", "first_air_date": "2002-01-01"}]}),
    );
    setup.fake.says(
        "tv/9",
        json!({"name": "Salt Road", "original_language": "ja", "genres": [{"id": 16, "name": "Animation"}],
               "seasons": [{"season_number": 0}, {"season_number": 1, "name": "Saison 1"}]}),
    );
    setup.fake.says(
        "tv/9/season/1",
        json!({"episodes": [{"episode_number": 1}, {"episode_number": 2}, {"episode_number": 3}]}),
    );

    assert_eq!(setup.enricher.pass(NOW), Ok(()));

    assert_eq!(setup.film("Low Tide", 2001), work("movie-7"));
    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), work("tv-9"));
    let film = setup.enricher.store.work("movie-7").unwrap().unwrap();
    assert_eq!((film.category, film.fetched_at), (Category::Films, NOW));
    let show = setup.enricher.store.work("tv-9").unwrap().unwrap();
    assert_eq!(show.category, Category::Animes);
    // Whether or not the disk has them; a season TMDB does not know is empty.
    assert_eq!(show.document.seasons[0].episodes.len(), 0);
    assert_eq!(show.document.seasons[1].episodes.len(), 3);
    assert_eq!(
        setup.fake.asked(),
        [
            "search/movie?query=Low%20Tide&primary_release_year=2001",
            "movie/7",
            "search/tv?query=Salt%20Road",
            "tv/9",
            "tv/9/season/0",
            "tv/9/season/1",
        ]
    );

    assert_eq!(setup.enricher.pass(NOW + 1), Ok(()));

    assert!(setup.fake.asked().is_empty());
}

#[test]
fn a_year_one_off_is_found_by_a_search_without_the_year() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.says(
        "search/movie?query=Low%20Tide",
        json!({"results": [{"id": 7, "title": "Low Tide", "release_date": "2000-12-30"}]}),
    );
    setup.fake.says("movie/7", json!({"title": "Low Tide"}));

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.film("Low Tide", 2001), work("movie-7"));
}

#[test]
fn two_of_the_same_title_and_year_choose_nothing_and_are_asked_again_in_a_week() {
    let setup = Setup::new(&["Twin (2000).mkv"]);
    let twin = |id| json!({"id": id, "title": "Twin", "release_date": "2000-01-01"});
    setup.fake.says(
        "search/movie?query=Twin&primary_release_year=2000",
        json!({"results": [twin(1), twin(2)]}),
    );

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.film("Twin", 2000), Some(None));
    assert_eq!(setup.fake.asked().len(), 1);
    setup.enricher.pass(NOW + 7 * DAY - 1).unwrap();
    assert!(setup.fake.asked().is_empty());
    setup.fake.film(2, "Twin", 2000);
    setup.enricher.pass(NOW + 7 * DAY).unwrap();
    assert_eq!(setup.film("Twin", 2000), work("movie-2"));
}

#[test]
fn an_identifier_in_the_name_is_taken_without_searching() {
    let setup = Setup::new(&["Low Tide (2001) [tmdbid-7].mkv"]);

    setup.enricher.pass(NOW).unwrap();

    // TMDB has none of that number: nothing is searched in its place, and it waits.
    assert_eq!(setup.numbered("Low Tide", 2001, 7), Some(None));
    assert_eq!(setup.fake.asked(), ["movie/7"]);
    setup.fake.says("movie/7", json!({"title": "Other"}));
    setup.enricher.pass(NOW + 7 * DAY - 1).unwrap();
    assert!(setup.fake.asked().is_empty());
    setup.enricher.pass(NOW + 7 * DAY).unwrap();
    assert_eq!(setup.numbered("Low Tide", 2001, 7), work("movie-7"));
}

#[test]
fn two_homonyms_told_apart_by_their_identifiers_do_not_share_a_match() {
    let setup = Setup::new(&["Twin (2000) [tmdbid-1].mkv", "Twin (2000) [tmdbid-2].mkv"]);
    setup.fake.says("movie/1", json!({"title": "Twin"}));
    setup.fake.says("movie/2", json!({"title": "Twin"}));

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.numbered("Twin", 2000, 1), work("movie-1"));
    assert_eq!(setup.numbered("Twin", 2000, 2), work("movie-2"));
}

#[test]
fn a_name_tmdb_does_not_know_in_french_is_searched_in_english() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.says(
        "search/movie?language=en-US&query=Low%20Tide&primary_release_year=2001",
        json!({"results": [{"id": 7, "title": "Low Tide", "original_title": "引き潮",
                            "release_date": "2001-01-01"}]}),
    );
    setup.fake.says("movie/7", json!({"title": "Marée basse"}));

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.film("Low Tide", 2001), work("movie-7"));
    assert_eq!(
        setup.fake.asked(),
        [
            "search/movie?query=Low%20Tide&primary_release_year=2001",
            "search/movie?query=Low%20Tide",
            "search/movie?language=en-US&query=Low%20Tide&primary_release_year=2001",
            "movie/7",
        ]
    );
    let kept = setup.enricher.store.work("movie-7").unwrap().unwrap();
    assert_eq!(kept.document.title, "Marée basse");
}

#[test]
fn without_a_year_the_next_pages_are_read_and_may_raise_a_doubt() {
    let setup = Setup::new(&["Salt Road S01E01.mkv"]);
    let page = |id, total: u32| json!({"total_pages": total, "results": [{"id": id, "name": "Salt Road"}]});
    setup.fake.says("search/tv?query=Salt%20Road", page(1, 2));
    setup
        .fake
        .says("search/tv?query=Salt%20Road&page=2", page(2, 2));

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), Some(None));
    // Two pages, then the seasons of each of the two.
    assert_eq!(setup.fake.asked().len(), 4);
}

#[test]
fn no_more_than_five_pages_are_read() {
    let setup = Setup::new(&["Salt Road S01E01.mkv"]);
    for page in ["", "&page=2", "&page=3", "&page=4", "&page=5"] {
        setup.fake.says(
            &format!("search/tv?query=Salt%20Road{page}"),
            json!({"total_pages": 40, "results": []}),
        );
    }

    setup.enricher.pass(NOW).unwrap();

    // Five in French; in English there is one page of nothing.
    assert_eq!(setup.fake.asked().len(), 6);
}

#[test]
fn a_correction_by_hand_is_fetched_and_never_rewritten() {
    let setup = Setup::new(&["Low Tide (2001).mkv", "Twin (2000).mkv", "Odd (2000).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.fake.says("movie/8", json!({"title": "Chosen"}));
    setup.sql(
        "INSERT INTO matches VALUES ('movie', 'Low Tide', 2001, 0, 'movie-8', 1, 0, 0);
         INSERT INTO matches VALUES ('movie', 'Twin', 2000, 0, NULL, 1, 0, 0);
         INSERT INTO matches VALUES ('movie', 'Odd', 2000, 0, 'nonsense', 1, 0, 0);",
    );

    setup.enricher.pass(NOW).unwrap();
    // Nor by a save that comes late, decided before the correction.
    let name = movie("Twin", 2000);
    setup
        .enricher
        .store
        .save_match(&name, Some("movie-1"), NOW)
        .unwrap();

    assert_eq!(setup.film("Low Tide", 2001), work("movie-8"));
    assert_eq!(setup.film("Twin", 2000), Some(None));
    assert_eq!(setup.fake.asked(), ["movie/8"]);
}

#[test]
fn an_outage_stops_the_pass_without_losing_anything_and_the_next_resumes() {
    for (status, wait) in [
        ("429 Too Many Requests", FIVE_MINUTES),
        (
            "429 Too Many Requests\r\nRetry-After: 900",
            Duration::from_secs(900),
        ),
        ("500 Internal Server Error", FIVE_MINUTES),
        ("401 Unauthorized", FIVE_MINUTES),
    ] {
        let setup = Setup::new(&["Alpha (2000).mkv", "Beta (2000).mkv", "Gamma (2000).mkv"]);
        setup.fake.film(1, "Alpha", 2000);
        setup.fake.film(2, "Beta", 2000);
        setup.fake.film(3, "Gamma", 2000);
        setup.fake.raw("movie/2", status, "");

        assert_eq!(setup.enricher.pass(NOW), Err(wait), "{status}");

        assert_eq!(setup.film("Alpha", 2000), work("movie-1"));
        assert_eq!(setup.film("Beta", 2000), None);
        assert_eq!(setup.film("Gamma", 2000), None);
        setup.fake.film(2, "Beta", 2000);
        assert_eq!(setup.enricher.pass(NOW + 300), Ok(()));
        assert_eq!(setup.film("Gamma", 2000), work("movie-3"));
    }
}

#[test]
fn an_answer_that_cannot_be_used_leaves_the_others_their_turn() {
    for (status, body) in [
        ("200 OK", "<html>"),
        ("200 OK", "{}"),
        ("400 Bad Request", ""),
    ] {
        let setup = Setup::new(&["Alpha (2000).mkv", "Beta (2000).mkv"]);
        setup.fake.film(1, "Alpha", 2000);
        setup.fake.film(2, "Beta", 2000);
        setup.fake.raw("movie/1", status, body);

        assert_eq!(setup.enricher.pass(NOW), Ok(()), "{body}");

        assert_eq!(setup.film("Alpha", 2000), Some(None));
        assert_eq!(setup.film("Beta", 2000), work("movie-2"));
        assert!(LOGGED.take()[0].contains("\"Alpha\""));
        // It is not asked again at each list.
        setup.fake.asked();
        setup.enricher.pass(NOW + 1).unwrap();
        assert!(setup.fake.asked().is_empty());
    }
}

#[test]
fn a_season_that_cannot_be_had_keeps_the_series_for_later() {
    let setup = Setup::new(&["Salt Road/Season 1/Salt Road S01E01 [tmdbid-9].mkv"]);
    setup.fake.says(
        "tv/9",
        json!({"name": "Salt Road", "seasons": [{"season_number": 1}]}),
    );
    setup
        .fake
        .raw("tv/9/season/1", "503 Service Unavailable", "");

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    assert_eq!(setup.fetched_at("tv-9"), None);
    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), None);
}

#[test]
fn a_work_is_refreshed_at_150_days_and_kept_when_that_fails() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.enricher.pass(NOW).unwrap();
    setup.fake.asked();

    setup.enricher.pass(NOW + 150 * DAY - 1).unwrap();
    assert!(setup.fake.asked().is_empty());

    setup.fake.raw("movie/7", "503 Service Unavailable", "");
    assert!(setup.enricher.pass(NOW + 150 * DAY).is_err());
    assert_eq!(setup.fetched_at("movie-7"), Some(NOW));

    setup.fake.says("movie/7", json!({"title": "Low Tide"}));
    setup.enricher.pass(NOW + 151 * DAY).unwrap();
    assert_eq!(setup.fetched_at("movie-7"), Some(NOW + 151 * DAY));
}

/// As a server from before `version` left it.
const AGED: &str = "UPDATE works SET document = json_remove(document, '$.version')";

#[test]
fn a_work_kept_by_an_older_server_is_asked_again_and_stays_with_its_date_until_then() {
    for sql in [
        AGED,
        "UPDATE matches SET manual = 1; UPDATE works SET document = json_remove(document, '$.version')",
    ] {
        let setup = Setup::new(&["Low Tide (2001).mkv"]);
        setup.fake.film(7, "Low Tide", 2001);
        setup.enricher.pass(NOW).unwrap();
        setup.sql(sql);
        setup.fake.raw("movie/7", "503 Service Unavailable", "");
        setup.fake.asked();

        assert!(setup.enricher.pass(NOW + 1).is_err());
        assert_eq!(setup.fetched_at("movie-7"), Some(NOW), "{sql}");

        setup.fake.says("movie/7", json!({"title": "Low Tide"}));
        setup.enricher.pass(NOW + 2).unwrap();
        assert_eq!(setup.fetched_at("movie-7"), Some(NOW + 2), "{sql}");
        setup.fake.asked();

        setup.enricher.pass(NOW + 3).unwrap();
        assert!(setup.fake.asked().is_empty(), "{sql}");
    }
}

#[test]
fn a_new_film_is_asked_before_those_to_be_asked_again() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.enricher.pass(NOW).unwrap();
    setup.sql(AGED);
    // By name, it comes after.
    setup.media.file("Salt Road (2002).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.fake.film(8, "Salt Road", 2002);
    setup.fake.asked();

    setup.enricher.pass(NOW + 1).unwrap();

    let asked = setup.fake.asked();
    let first = |sought: &str| asked.iter().position(|its| its.contains(sought));
    assert!(first("movie/8") < first("movie/7"), "{asked:?}");
}

#[test]
fn a_new_film_is_asked_first_after_a_failure_too() {
    let setup = Setup::new(&["Low Tide (2001).mkv", "Night Boat (2003).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.fake.film(9, "Night Boat", 2003);
    setup.enricher.pass(NOW).unwrap();
    setup.sql(AGED);
    setup.fake.raw("movie/7", "503 Service Unavailable", "");
    assert!(setup.enricher.pass(NOW + 1).is_err());

    setup.media.file("Salt Road (2002).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.fake.film(8, "Salt Road", 2002);
    setup.fake.asked();

    // The one that failed is still unavailable, and comes last.
    assert!(setup.enricher.pass(NOW + 2).is_err());

    let asked = setup.fake.asked();
    assert!(asked[0].contains("Salt%20Road"), "{asked:?}");
}

#[test]
fn past_180_days_a_work_is_dropped_even_without_a_token_and_the_match_stays() {
    let mut setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.enricher.pass(NOW).unwrap();
    let tmdb = setup.enricher.tmdb.take();

    setup.enricher.pass(NOW + 180 * DAY).unwrap();
    assert_eq!(setup.fetched_at("movie-7"), Some(NOW));
    setup.enricher.pass(NOW + 180 * DAY + 1).unwrap();
    assert_eq!(setup.fetched_at("movie-7"), None);
    assert_eq!(setup.film("Low Tide", 2001), work("movie-7"));

    setup.enricher.tmdb = tmdb;
    setup.fake.asked();
    setup.enricher.pass(NOW + 181 * DAY).unwrap();
    assert_eq!(setup.fake.asked(), ["movie/7"]);
}

#[test]
fn a_work_tmdb_no_longer_has_is_searched_again_later() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.enricher.pass(NOW).unwrap();
    setup.fake.raw("movie/7", "404 Not Found", "");

    setup.enricher.pass(NOW + 150 * DAY).unwrap();

    assert_eq!(setup.film("Low Tide", 2001), Some(None));
    assert_eq!(setup.fetched_at("movie-7"), Some(NOW));
}

#[test]
fn a_work_corrected_by_hand_that_tmdb_does_not_have_waits_too() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.sql("INSERT INTO matches VALUES ('movie', 'Low Tide', 2001, 0, 'movie-8', 1, 0, 0)");

    setup.enricher.pass(NOW).unwrap();
    setup.enricher.pass(NOW + 1).unwrap();

    assert_eq!(setup.film("Low Tide", 2001), work("movie-8"));
    assert_eq!(setup.fake.asked(), ["movie/8"]);
}

#[test]
fn a_work_dated_ahead_of_the_clock_is_refreshed_and_never_erased_for_it() {
    let mut setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.enricher.pass(NOW + 365 * DAY).unwrap();
    let tmdb = setup.enricher.tmdb.take();

    // A clock set back, offline: nothing says how old it is.
    setup.enricher.pass(NOW).unwrap();
    assert_eq!(setup.fetched_at("movie-7"), Some(NOW + 365 * DAY));

    setup.enricher.tmdb = tmdb;
    setup.enricher.pass(NOW).unwrap();
    assert_eq!(setup.fetched_at("movie-7"), Some(NOW));
}

#[test]
fn nobody_answering_stops_the_pass_and_marks_nothing() {
    let mut setup = Setup::new(&["Alpha (2000).mkv"]);
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let base = Base {
        api: format!("http://{closed}"),
        images: String::new(),
    };
    setup.enricher.tmdb = Some(Tmdb::new(token(&setup.data.0).unwrap(), base));

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    assert_eq!(setup.film("Alpha", 2000), None);
}

#[test]
fn a_work_that_always_fails_does_not_keep_the_others_waiting() {
    let setup = Setup::new(&["Alpha (2000).mkv", "Beta (2000).mkv", "Gamma (2000).mkv"]);
    for (id, title) in [(1, "Alpha"), (2, "Beta"), (3, "Gamma")] {
        setup.fake.film(id, title, 2000);
    }
    setup.fake.raw("movie/1", "500 Internal Server Error", "");
    setup.fake.raw("movie/2", "500 Internal Server Error", "");

    // Each pass starts after the one the last stopped at.
    assert!(setup.enricher.pass(NOW).is_err());
    assert!(setup.enricher.pass(NOW).is_err());
    assert!(setup.enricher.pass(NOW).is_err());

    assert_eq!(setup.film("Gamma", 2000), work("movie-3"));
}

#[test]
fn a_panic_does_not_end_the_later_passes() {
    let mut setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.sql("DROP TABLE works");
    let store = setup.enricher.store.clone();
    // The log of the failure panics: nothing else can be made to.
    setup.enricher = Enricher::new(store, Images::new(&setup.data.0), None, |_| {
        panic!("on purpose")
    });
    let (wake, wakes) = sync_channel(1);
    wake.send(()).unwrap();
    drop(wake);
    let pauses = RefCell::new(Vec::new());

    setup
        .enricher
        .run(wakes, |wait| pauses.borrow_mut().push(wait));

    assert_eq!(pauses.into_inner(), [FIVE_MINUTES; 2]);
}

#[test]
fn a_database_that_fails_is_logged_and_tried_again_later() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.sql("DROP TABLE works");

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    assert!(LOGGED.take()[0].contains("works"));
    assert!(setup.enricher.store.work("movie-7").is_err());
    setup.sql("DROP TABLE matches");
    let name = movie("Low Tide", 2001);
    assert!(setup.enricher.store.matched(&name).is_err());
}

#[test]
fn woken_it_passes_and_after_a_failure_it_pauses_first() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.raw(
        "search/movie?query=Low%20Tide&primary_release_year=2001",
        "503 Service Unavailable",
        "",
    );
    let (wake, wakes) = sync_channel(1);
    wake.send(()).unwrap();
    drop(wake);
    let pauses = RefCell::new(Vec::new());

    // Once at the start, once for the wake, then nobody is left to wake it.
    setup
        .enricher
        .run(wakes, |wait| pauses.borrow_mut().push(wait));

    assert_eq!(pauses.into_inner(), [FIVE_MINUTES; 2]);
}

#[test]
fn spawned_it_passes_at_once_and_when_woken() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.film(7, "Low Tide", 2001);
    setup.fake.film(8, "High Tide", 2002);
    let fake = setup.fake.clone();
    let store = setup.enricher.store.clone();
    let until = |last: &str| {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !fake.asked().iter().any(|asked| asked == last) {
            assert!(std::time::Instant::now() < deadline, "{last}");
            thread::sleep(Duration::from_millis(10));
        }
    };

    let wake = setup.enricher.spawn();
    until("movie/7");
    // Listed since: only a wake makes it known before a day.
    setup.media.file("High Tide (2002).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    store.remember(&mut listing).unwrap();
    wake.send(()).unwrap();

    until("movie/8");
}
#[test]
fn a_series_keeps_its_work_when_the_one_tagged_file_leaves() {
    let setup = Setup::new(&["Salt Road S01E01 [tmdbid-9].mkv", "Salt Road S01E02.mkv"]);
    setup.fake.says("tv/9", json!({"name": "Salt Road"}));
    setup.enricher.pass(NOW).unwrap();
    setup.fake.asked();

    std::fs::remove_file(setup.media.0.join("Salt Road S01E01 [tmdbid-9].mkv")).unwrap();
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.enricher.pass(NOW + 1).unwrap();

    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), work("tv-9"));
    assert!(setup.fake.asked().is_empty());
}

#[test]
fn two_series_told_apart_by_their_identifiers_leave_their_title_to_neither() {
    let setup = Setup::new(&[
        "Salt Road S01E01 [tmdbid-8].mkv",
        "Salt Road S01E02 [tmdbid-9].mkv",
    ]);
    setup.fake.says("tv/8", json!({"name": "Salt Road"}));
    setup.fake.says("tv/9", json!({"name": "Salt Road"}));

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), None);
}

/// A series with one image of each kind, each a few bytes long.
fn illustrated() -> Setup {
    let setup = Setup::new(&["Salt Road/Season 1/Salt Road S01E01 [tmdbid-9].mkv"]);
    setup.fake.says(
        "tv/9",
        json!({"name": "Salt Road", "poster_path": "/poster.jpg", "backdrop_path": "/back.jpg",
               "images": {"logos": [{"file_path": "/logo.png"}]},
               "credits": {"cast": [{"name": "Ana", "profile_path": "/ana.jpg"}]},
               "seasons": [{"season_number": 1}]}),
    );
    setup.fake.says(
        "tv/9/season/1",
        json!({"episodes": [{"episode_number": 1, "still_path": "/still.jpg"}]}),
    );
    for asked in IMAGES {
        setup.fake.raw(asked, "200 OK", asked);
    }
    setup
}

const IMAGES: [&str; 5] = [
    "/w1280/back.jpg",
    "/w185/ana.jpg",
    "/w300/still.jpg",
    "/w500/logo.png",
    "/w500/poster.jpg",
];

impl Setup {
    /// The names in the images folder, sorted.
    fn images(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.data.0.join("images")) else {
            return Vec::new();
        };
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// What was asked of the images.
    fn images_asked(&self) -> Vec<String> {
        let mut asked = self.fake.asked();
        asked.retain(|asked| asked.starts_with("/w"));
        asked.sort();
        asked
    }
}

const ALL: [&str; 5] = ["ana.jpg", "back.jpg", "logo.png", "poster.jpg", "still.jpg"];

#[test]
fn the_images_of_a_work_are_kept_each_at_its_size_and_a_missing_one_fetched_again() {
    let setup = illustrated();

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.images(), ALL);
    assert_eq!(setup.images_asked(), IMAGES);
    let poster = std::fs::read_to_string(setup.data.0.join("images/poster.jpg"));
    assert_eq!(poster.unwrap(), "/w500/poster.jpg");
    setup.enricher.pass(NOW).unwrap();
    assert!(setup.images_asked().is_empty());

    std::fs::remove_file(setup.data.0.join("images/back.jpg")).unwrap();
    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.images_asked(), ["/w1280/back.jpg"]);
    assert_eq!(setup.images(), ALL);
}

#[test]
fn what_no_kept_and_matched_work_shows_is_removed_even_without_a_token() {
    for gone in [
        "UPDATE matches SET work = NULL, manual = 1",
        "UPDATE works SET fetched_at = 0",
        "UPDATE works SET document = 'unreadable'",
    ] {
        let mut setup = illustrated();
        setup.enricher.pass(NOW).unwrap();
        std::fs::write(setup.data.0.join("images/.poster.jpg.part"), "half").unwrap();
        std::fs::create_dir(setup.data.0.join("images/other")).unwrap();
        // Nor what this server never writes: the folder may have been there before it.
        std::fs::write(setup.data.0.join("images/notes.txt"), "mine").unwrap();
        setup.enricher.tmdb = None;
        setup.enricher.pass(NOW).unwrap();
        // Half a file is no image; what is not a file is not ours to remove.
        assert_eq!(setup.images().len(), ALL.len() + 2, "{gone}");

        setup.sql(gone);
        setup.enricher.pass(NOW).unwrap();

        assert_eq!(setup.images(), ["notes.txt", "other"], "{gone}");
    }
}

#[test]
fn an_image_tmdb_does_not_give_is_said_once_and_the_others_are_kept() {
    let setup = illustrated();
    setup.fake.raw("/w300/still.jpg", "404 Not Found", "");

    assert_eq!(setup.enricher.pass(NOW), Ok(()));

    assert_eq!(setup.images().len(), 4);
    let logged = LOGGED.take();
    assert!(logged[0].contains("still.jpg"), "{logged:?}");
    setup.fake.asked();
    setup.enricher.pass(NOW).unwrap();
    assert!(setup.images_asked().is_empty());
}

#[test]
fn an_outage_of_the_images_stops_the_pass_and_the_next_takes_them_up() {
    for status in ["503 Service Unavailable", "429 Too Many Requests"] {
        let setup = illustrated();
        setup.fake.raw("/w185/ana.jpg", status, "");

        assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES), "{status}");
        assert_eq!(setup.images_asked(), ["/w185/ana.jpg"]);

        setup.fake.raw("/w185/ana.jpg", "200 OK", "again");
        assert_eq!(setup.enricher.pass(NOW), Ok(()));
        assert_eq!(setup.images(), ALL);
    }
}

#[test]
fn a_work_that_always_fails_does_not_keep_the_images_of_the_others_waiting() {
    let setup = illustrated();
    setup.enricher.pass(NOW).unwrap();
    std::fs::remove_file(setup.data.0.join("images/ana.jpg")).unwrap();
    setup.media.file("Alpha (2000).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.fake.raw(
        "search/movie?query=Alpha&primary_release_year=2000",
        "500 Internal Server Error",
        "",
    );

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    assert_eq!(setup.images(), ALL);
}

#[test]
fn asked_to_wait_nothing_else_is_asked() {
    let setup = illustrated();
    setup.enricher.pass(NOW).unwrap();
    std::fs::remove_file(setup.data.0.join("images/ana.jpg")).unwrap();
    setup.media.file("Alpha (2000).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.fake.raw(
        "search/movie?query=Alpha&primary_release_year=2000",
        "429 Too Many Requests",
        "",
    );
    setup.fake.asked();

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    assert!(setup.images_asked().is_empty());
}

#[test]
fn an_images_folder_that_cannot_be_used_is_logged_and_the_names_still_found() {
    let setup = illustrated();
    std::fs::write(setup.data.0.join("images"), "not a folder").unwrap();

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), work("tv-9"));
    let logged = LOGGED.take();
    assert!(logged[0].contains("could not be removed"), "{logged:?}");
    assert!(logged[1].contains("could not be completed"), "{logged:?}");
}

#[test]
fn when_names_and_images_both_fail_both_are_said() {
    let setup = illustrated();
    setup.enricher.pass(NOW).unwrap();
    setup.media.file("Alpha (2000).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.fake.raw(
        "search/movie?query=Alpha&primary_release_year=2000",
        "500 Internal Server Error",
        "",
    );
    std::fs::remove_file(setup.data.0.join("images/ana.jpg")).unwrap();
    setup
        .fake
        .raw("/w185/ana.jpg", "503 Service Unavailable", "");

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    let logged = LOGGED.take();
    assert!(
        logged[0].contains("images could not be fetched"),
        "{logged:?}"
    );
    assert!(logged[1].contains("500"), "{logged:?}");
}

#[test]
fn an_image_that_always_fails_does_not_keep_the_others_waiting() {
    let setup = illustrated();
    // The first by name.
    setup
        .fake
        .raw("/w185/ana.jpg", "500 Internal Server Error", "");

    assert!(setup.enricher.pass(NOW).is_err());
    assert!(setup.enricher.pass(NOW).is_err());

    assert_eq!(setup.images().len(), ALL.len() - 1);
}

#[test]
fn an_empty_image_is_not_kept() {
    let setup = illustrated();
    setup.fake.raw("/w300/still.jpg", "200 OK", "");

    assert_eq!(setup.enricher.pass(NOW), Ok(()));

    assert_eq!(setup.images().len(), ALL.len() - 1);
    assert!(LOGGED.take()[0].contains("still.jpg"));
    setup.fake.asked();
    setup.enricher.pass(NOW).unwrap();
    assert!(setup.images_asked().is_empty());
}

#[test]
fn a_document_that_cannot_be_read_back_is_fetched_again_at_once() {
    let setup = illustrated();
    setup.enricher.pass(NOW).unwrap();
    setup.sql("UPDATE works SET document = 'unreadable'");

    setup.enricher.pass(NOW + 1).unwrap();

    assert_eq!(setup.fetched_at("tv-9"), Some(NOW + 1));
    assert_eq!(setup.images(), ALL);
}

#[test]
fn an_image_is_fetched_again_at_150_days_and_erased_past_180() {
    let mut setup = illustrated();
    setup.enricher.pass(NOW).unwrap();
    setup.fake.asked();
    setup.enricher.pass(NOW + 150 * DAY - 1).unwrap();
    assert!(setup.images_asked().is_empty());

    setup
        .fake
        .raw("/w185/ana.jpg", "503 Service Unavailable", "");
    assert!(setup.enricher.pass(NOW + 150 * DAY).is_err());
    assert_eq!(setup.images(), ALL);
    setup.fake.raw("/w185/ana.jpg", "200 OK", "again");
    setup.fake.asked();
    setup.enricher.pass(NOW + 151 * DAY).unwrap();
    assert_eq!(setup.images_asked(), IMAGES);

    // The work is fresh and the images old: they go all the same.
    let tmdb = setup.enricher.tmdb.take();
    setup.sql(&format!(
        "UPDATE works SET fetched_at = {}",
        NOW + 340 * DAY
    ));
    setup.enricher.pass(NOW + 331 * DAY).unwrap();
    assert_eq!(setup.images(), ALL);
    setup.enricher.pass(NOW + 331 * DAY + 1).unwrap();
    assert!(setup.images().is_empty());
    setup.enricher.tmdb = tmdb;
}

#[test]
fn an_image_dated_ahead_of_the_clock_is_fetched_again_and_never_erased_for_it() {
    let mut setup = illustrated();
    setup.enricher.pass(NOW + 365 * DAY).unwrap();
    let tmdb = setup.enricher.tmdb.take();
    setup.enricher.pass(NOW).unwrap();
    assert_eq!(setup.images(), ALL);

    setup.enricher.tmdb = tmdb;
    setup.fake.asked();
    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.images_asked(), IMAGES);
}

#[test]
fn the_wait_the_images_are_told_is_kept_when_a_name_failed_too() {
    let setup = illustrated();
    setup.enricher.pass(NOW).unwrap();
    setup.media.file("Alpha (2000).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.fake.raw(
        "search/movie?query=Alpha&primary_release_year=2000",
        "500 Internal Server Error",
        "",
    );
    std::fs::remove_file(setup.data.0.join("images/ana.jpg")).unwrap();
    setup.fake.raw(
        "/w185/ana.jpg",
        "429 Too Many Requests\r\nRetry-After: 3600",
        "",
    );

    let hour = Duration::from_secs(3600);
    assert_eq!(setup.enricher.pass(NOW), Err(hour));

    let logged = LOGGED.take();
    assert!(logged.iter().any(|line| line.contains("500")), "{logged:?}");
}

#[test]
fn a_second_identifier_takes_back_what_the_title_was_given_by_the_first() {
    let setup = Setup::new(&["Salt Road S01E01 [tmdbid-9].mkv", "Salt Road S01E02.mkv"]);
    setup.fake.says("tv/9", json!({"name": "Salt Road"}));
    setup.fake.says("tv/8", json!({"name": "Salt Road"}));
    setup.enricher.pass(NOW).unwrap();
    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), work("tv-9"));
    setup.fake.asked();

    setup.media.file("Salt Road S01E03 [tmdbid-8].mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    setup.enricher.store.remember(&mut listing).unwrap();
    setup.enricher.pass(NOW + 1).unwrap();

    // The untagged episode is searched on its own, and TMDB knows none: nothing.
    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), Some(None));
    assert!(
        setup
            .fake
            .asked()
            .contains(&"search/tv?query=Salt%20Road".to_owned())
    );
}

#[test]
fn after_a_failure_it_starts_over_once_the_pause_has_passed() {
    let setup = Setup::new(&["Low Tide (2001).mkv"]);
    setup.fake.raw(
        "search/movie?query=Low%20Tide&primary_release_year=2001",
        "503 Service Unavailable",
        "",
    );
    let (wake, wakes) = sync_channel(1);
    let wake = RefCell::new(Some(wake));
    let pauses = RefCell::new(Vec::new());

    // Nothing wakes it: it is the second pause that lets go of the sender.
    setup.enricher.run(wakes, |wait| {
        pauses.borrow_mut().push(wait);
        if pauses.borrow().len() == 2 {
            wake.borrow_mut().take();
        }
    });

    assert_eq!(pauses.into_inner(), [FIVE_MINUTES; 2]);
}

/// Lists "High Tide (2002)" and wakes the pass while it waits for `slow`, then gives all that
/// was asked once `last` is.
fn listed_meanwhile(setup: Setup, slow: &str, last: &str) -> Vec<String> {
    setup.fake.film(8, "High Tide", 2002);
    let fake = setup.fake.clone();
    let store = setup.enricher.store.clone();
    let mut asked = Vec::new();
    let mut until = |sought: &str| {
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !asked.iter().any(|one| one == sought) {
            assert!(std::time::Instant::now() < deadline, "{sought}");
            thread::sleep(Duration::from_millis(10));
            asked.extend(fake.asked());
        }
        asked.clone()
    };
    let wake = setup.enricher.spawn();
    until(slow);
    setup.media.file("High Tide (2002).mkv");
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    store.remember(&mut listing).unwrap();
    wake.send(()).unwrap();
    until(last)
}

#[test]
fn woken_between_two_images_it_starts_over() {
    let setup = illustrated();
    // The first of the names, in the order they are asked in.
    let first = *IMAGES
        .iter()
        .min_by_key(|asked| asked.rsplit('/').next())
        .unwrap();
    let last = *IMAGES
        .iter()
        .max_by_key(|asked| asked.rsplit('/').next())
        .unwrap();
    setup.fake.raw(first, "late 200 OK", first);

    let asked = listed_meanwhile(setup, first, last);

    let at = |sought: &str| asked.iter().position(|one| one == sought).unwrap();
    assert!(at("movie/8") < at(last), "{asked:?}");
}

#[test]
fn a_title_once_shared_leaves_the_identifier_in_a_name_to_win_over_its_correction() {
    let tagged = "Twin (2000) [tmdbid-2].mkv";
    let setup = Setup::new(&["Twin (2000).mkv", tagged]);
    setup.fake.says("movie/2", json!({"title": "Twin"}));
    setup.fake.says("movie/8", json!({"title": "Chosen"}));
    let name = movie("Twin", 2000);
    let store = &setup.enricher.store;
    store
        .correct(&name, Some("movie-8"), &[Some(name.clone())])
        .unwrap();
    setup.enricher.pass(NOW).unwrap();

    std::fs::remove_file(setup.media.0.join("Twin (2000).mkv")).unwrap();
    let mut listing = Library::new(Some(setup.media.0.clone())).videos().unwrap();
    store.remember(&mut listing).unwrap();
    setup.enricher.pass(NOW + 1).unwrap();

    let works = store.works_of([name_of(tagged.as_ref())]).unwrap();
    assert_eq!(works[0].as_ref().unwrap().0, "movie-2");
    // The correction itself is kept, for a file under the title alone.
    assert_eq!(setup.film("Twin", 2000), work("movie-8"));
    // Corrected again, it is extended again until the title is shared again.
    store
        .correct(&name, Some("movie-8"), &[Some(name.clone())])
        .unwrap();
    assert!(store.corrected().unwrap().contains(&name));
}

#[test]
fn a_correction_made_during_a_pass_does_not_wait_for_the_other_names() {
    let setup = Setup::new(&["Alpha (2000).mkv", "Beta (2000).mkv", "Gamma (2000).mkv"]);
    setup.fake.film(1, "Alpha", 2000);
    setup.fake.film(2, "Beta", 2000);
    setup.fake.says("movie/8", json!({"title": "Chosen"}));
    setup
        .fake
        .raw("movie/1", "late 200 OK", r#"{"title":"Alpha"}"#);
    let fake = setup.fake.clone();
    let store = setup.enricher.store.clone();

    let pass = thread::spawn(move || setup.enricher.pass(NOW));
    let mut asked = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !asked.iter().any(|one| one == "movie/1") {
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(10));
        asked.extend(fake.asked());
    }
    let name = movie("Gamma", 2000);
    store
        .correct(&name, Some("movie-8"), &[Some(name.clone())])
        .unwrap();
    pass.join().unwrap().unwrap();
    asked.extend(fake.asked());

    let at = |sought: &str| {
        asked
            .iter()
            .position(|one| one.starts_with(sought))
            .unwrap()
    };
    assert!(at("movie/8") < at("search/movie?query=Beta"), "{asked:?}");
}

#[test]
fn a_corrected_work_that_cannot_be_had_does_not_keep_the_others_waiting() {
    for status in ["500 Internal Server Error", "429 Too Many Requests"] {
        let setup = Setup::new(&["Alpha (2000).mkv", "Beta (2000).mkv"]);
        setup.fake.film(1, "Alpha", 2000);
        setup.fake.raw("movie/8", status, "");
        let name = movie("Beta", 2000);
        setup
            .enricher
            .store
            .correct(&name, Some("movie-8"), &[Some(name.clone())])
            .unwrap();

        assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES), "{status}");

        // Asked to wait, nothing else is asked; else the names before it are still completed.
        let told_to_wait = status.starts_with("429");
        assert_eq!(
            setup.film("Alpha", 2000).is_none(),
            told_to_wait,
            "{status}"
        );
    }
}

#[test]
fn a_correction_made_while_the_title_is_shared_is_not_extended_and_replaces_its_own_copy() {
    let setup = Setup::new(&["holiday.mkv"]);
    let store = &setup.enricher.store;
    let untagged = movie("Twin", 2000);
    let two = Name {
        tmdb: Some(2),
        ..untagged.clone()
    };
    let both = [Some(untagged.clone()), Some(two.clone())];

    // On the file under the title alone, with no pass in between.
    store.correct(&untagged, Some("movie-8"), &both).unwrap();
    assert!(store.corrected().unwrap().is_empty());

    // Alone, a tagged one is kept under the title too. Redone among homonyms, that copy of
    // the replaced choice goes, and would not come back.
    let alone = [Some(two.clone())];
    store.correct(&two, Some("movie-8"), &alone).unwrap();
    let homonyms = [
        Some(two.clone()),
        Some(Name {
            tmdb: Some(3),
            ..two.clone()
        }),
    ];
    store.correct(&two, Some("movie-9"), &homonyms).unwrap();
    assert_eq!(setup.film("Twin", 2000), None);

    // Another work under the title is not a copy: it stays.
    store.correct(&untagged, Some("movie-5"), &both).unwrap();
    store.correct(&two, Some("movie-7"), &both[1..]).unwrap();
    store
        .correct(&untagged, Some("movie-5"), &[Some(untagged.clone())])
        .unwrap();
    store.correct(&two, Some("movie-6"), &homonyms).unwrap();
    assert_eq!(setup.film("Twin", 2000), work("movie-5"));
    assert!(!store.corrected().unwrap().contains(&untagged));
}

#[test]
fn a_waiting_correction_stops_at_an_outage_and_the_pass_resumes_where_it_was() {
    let setup = Setup::new(&["Alpha (2000).mkv", "Beta (2000).mkv"]);
    setup.fake.raw("movie/8", "401 Unauthorized", "");
    let name = movie("Beta", 2000);
    setup
        .enricher
        .store
        .correct(&name, Some("movie-8"), &[Some(name.clone())])
        .unwrap();

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    // Once, and nothing else: the token is refused for all.
    assert_eq!(setup.fake.asked(), ["movie/8"]);
    setup.fake.film(1, "Alpha", 2000);
    setup.fake.says("movie/8", json!({"title": "Chosen"}));
    assert_eq!(setup.enricher.pass(NOW + 300), Ok(()));
    assert_eq!(setup.film("Alpha", 2000), work("movie-1"));
}

#[test]
fn a_file_still_there_under_the_title_alone_keeps_its_own_correction() {
    let setup = Setup::new(&["holiday.mkv"]);
    let store = &setup.enricher.store;
    let untagged = movie("Twin", 2000);
    let two = Name {
        tmdb: Some(2),
        ..untagged.clone()
    };
    let both = [Some(untagged.clone()), Some(two.clone())];
    store.correct(&untagged, Some("movie-8"), &both).unwrap();
    store.correct(&two, Some("movie-8"), &both).unwrap();

    store.correct(&two, Some("movie-9"), &both).unwrap();

    assert_eq!(setup.film("Twin", 2000), work("movie-8"));
    // Nor is the title's copy dropped when the same choice is made again.
    store.correct(&two, Some("movie-8"), &both).unwrap();
    let homonyms = [
        Some(two.clone()),
        Some(Name {
            tmdb: Some(3),
            ..two.clone()
        }),
    ];
    store.correct(&two, Some("movie-8"), &homonyms).unwrap();
    assert_eq!(setup.film("Twin", 2000), work("movie-8"));
}

#[test]
fn a_correction_that_always_fails_does_not_keep_every_name_waiting() {
    let setup = Setup::new(&["Alpha (2000).mkv", "Beta (2000).mkv"]);
    setup.fake.film(1, "Alpha", 2000);
    // An answer that cannot be read, as one cut off is: said as TMDB not reached.
    setup
        .fake
        .raw("movie/8", "200 OK\r\nContent-Length: 99", "{}");
    let name = movie("Beta", 2000);
    setup
        .enricher
        .store
        .correct(&name, Some("movie-8"), &[Some(name.clone())])
        .unwrap();

    assert_eq!(setup.enricher.pass(NOW), Err(FIVE_MINUTES));

    assert_eq!(setup.film("Alpha", 2000), work("movie-1"));
}

/// Two series of one title: the first has one season of 25, the second two seasons of 10 and 8.
fn namesakes(files: &[&str]) -> Setup {
    let setup = Setup::new(files);
    let namesake = |id| json!({"id": id, "name": "Salt Road", "first_air_date": "2000-01-01"});
    setup.fake.says(
        "search/tv?query=Salt%20Road",
        json!({"results": [namesake(8), namesake(9)]}),
    );
    let season = |number, count| json!({"season_number": number, "episode_count": count});
    setup.fake.says(
        "tv/8",
        json!({"name": "Salt Road", "seasons": [season(1, 25)]}),
    );
    setup.fake.says(
        "tv/9",
        json!({"name": "Salt Road", "seasons": [season(0, 3), season(1, 10), season(2, 8)]}),
    );
    setup
}

#[test]
fn of_two_series_of_one_title_the_one_that_has_the_seasons_and_episodes_held_is_taken() {
    for (files, taken) in [
        // Only one has a second season.
        (
            &["Salt Road S01E01.mkv", "Salt Road S02E08.mkv"][..],
            work("tv-9"),
        ),
        // Only one goes as far as this episode, the last of a double one.
        (&["Salt Road S01E10-E11.mkv"][..], work("tv-8")),
        // Both could be it, and neither could.
        (&["Salt Road S01E02.mkv"][..], Some(None)),
        (&["Salt Road S03E01.mkv"][..], Some(None)),
        // Specials are numbered every which way.
        (&["Salt Road S00E01.mkv"][..], Some(None)),
    ] {
        let setup = namesakes(files);

        setup.enricher.pass(NOW).unwrap();

        assert_eq!(
            setup.matched(Kind::Show, "Salt Road", None),
            taken,
            "{files:?}"
        );
    }
}

#[test]
fn more_than_five_series_of_one_title_are_not_told_apart() {
    let setup = Setup::new(&["Salt Road S01E01.mkv"]);
    let namesake = |id| json!({"id": id, "name": "Salt Road"});
    setup.fake.says(
        "search/tv?query=Salt%20Road",
        json!({"results": (1..=6).map(namesake).collect::<Vec<_>>()}),
    );

    setup.enricher.pass(NOW).unwrap();

    assert_eq!(setup.matched(Kind::Show, "Salt Road", None), Some(None));
    assert_eq!(setup.fake.asked(), ["search/tv?query=Salt%20Road"]);
}
