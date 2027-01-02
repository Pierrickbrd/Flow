//! What a title page shows of the files of its work, what its button takes up, the grids and
//! the home page.

use std::{collections::HashMap, path::PathBuf, sync::Arc};

use flow_server::{
    document::{Category, Document, Episode, Season},
    markers::{Key, Progress},
    names::recognize,
    view::{
        self, File, Left, Resume,
        grid::{self, Asked, Sort, Work},
        home::home,
    },
};
use serde_json::{Value, json};

/// An hour long each.
const HOUR: f64 = 3600.0;
const SEEN: f64 = 3500.0;

/// A file that was never started.
fn file(path: &str) -> File {
    File {
        id: path.to_owned(),
        path: PathBuf::from(path),
        what: recognize(path.as_ref()),
        modified: 0,
        left: None,
    }
}

/// A file left at this position, at this time.
fn left(path: &str, position: f64, updated_at: i64) -> File {
    let progress = Progress {
        position,
        duration: HOUR,
        age: 0,
    };
    File {
        left: Some(Left {
            progress,
            updated_at,
        }),
        ..file(path)
    }
}

/// A series of these seasons, each with this many episodes.
fn series(seasons: &[(u32, u32)]) -> Document {
    let season = |&(number, last)| Season {
        number,
        episodes: (1..=last)
            .map(|number| Episode {
                number,
                ..Episode::default()
            })
            .collect(),
        ..Season::default()
    };
    Document {
        seasons: seasons.iter().map(season).collect(),
        ..Document::default()
    }
}

/// What the button of a series of three specials and two seasons of three episodes takes up.
fn resumed(files: &[File]) -> Option<Resume> {
    let document = series(&[(0, 3), (1, 3), (2, 3)]);
    let cards = view::cards("tv-9", &document, files, &HashMap::new());
    view::to_take_up(&cards).and_then(Resume::of)
}

fn at(video: &str, season: u32, episode: u32, position: f64) -> Option<Resume> {
    Some(Resume {
        video: video.to_owned(),
        season: Some(season),
        episode: Some(episode),
        position,
    })
}

fn page(work: &str, document: Document, files: &[File], credits: &HashMap<Key, f64>) -> Value {
    let page = view::page(work.to_owned(), Category::Series, document, files, credits);
    serde_json::to_value(page).unwrap()
}

/// The video, the position and whether it is seen, of each episode of the first season.
fn episodes(page: &Value) -> Vec<Value> {
    let episodes = page["seasons"][0]["episodes"].as_array().unwrap();
    let state = |e: &Value| json!([e["video"], e["progress"]["position"], e["seen"]]);
    episodes.iter().map(state).collect()
}

#[test]
fn an_episode_says_its_video_where_it_was_left_and_whether_it_is_seen() {
    let files = [
        left("Salt Road S01E01.mkv", SEEN, 1),
        left("Salt Road S01E02.mkv", 600.0, 2),
        file("Salt Road S01E03.mkv"),
        // What is no episode has no card.
        file("holiday.mkv"),
    ];

    let page = page("tv-9", series(&[(1, 4)]), &files, &HashMap::new());

    assert_eq!(
        episodes(&page),
        [
            json!(["Salt Road S01E01.mkv", null, true]),
            json!(["Salt Road S01E02.mkv", 600.0, false]),
            json!(["Salt Road S01E03.mkv", null, false]),
            json!([null, null, false]),
        ]
    );
    assert_eq!(
        page["seasons"][0]["episodes"][1]["progress"],
        json!({"position": 600.0, "duration": HOUR})
    );
}

#[test]
fn an_episode_tmdb_does_not_list_has_its_card_in_its_place() {
    let mut document = series(&[(0, 1), (2, 1)]);
    document.seasons[1].title = "Saison 2".into();
    document.seasons[1].episodes[0].title = "The well".into();
    let files = [
        file("Salt Road S03E07.mkv"),
        left("Salt Road S02E01-E02.mkv", 600.0, 1),
        file("Salt Road S01E04.mkv"),
    ];

    let page = page("tv-9", document, &files, &HashMap::new());

    let seasons = page["seasons"].as_array().unwrap();
    let shown: Vec<Value> = (seasons.iter())
        .flat_map(|season| {
            let episodes = season["episodes"].as_array().unwrap();
            episodes.iter().map(|episode| {
                let (place, video) = ([&season["number"], &episode["number"]], &episode["video"]);
                json!([season["title"], place, episode["title"], video])
            })
        })
        .collect();
    assert_eq!(
        shown,
        [
            json!(["", [0, 1], "", null]),
            json!(["", [1, 4], "", "Salt Road S01E04.mkv"]),
            json!(["Saison 2", [2, 1], "The well", "Salt Road S02E01-E02.mkv"]),
            json!(["Saison 2", [2, 2], "", "Salt Road S02E01-E02.mkv"]),
            json!(["", [3, 7], "", "Salt Road S03E07.mkv"]),
        ]
    );
    assert_eq!(
        seasons[1]["episodes"][0],
        json!({"number": 4, "title": "", "overview": "", "still": null, "runtime": null,
               "airDate": null, "video": "Salt Road S01E04.mkv", "progress": null, "seen": false})
    );
}

#[test]
fn an_episode_tmdb_does_not_list_is_gone_on_with_as_any_other() {
    let seen = left("Salt Road S02E03.mkv", SEEN, 1);
    let next = at("Salt Road S04E01.mkv", 4, 1, 0.0);
    assert_eq!(resumed(&[seen, file("Salt Road S04E01.mkv")]), next);

    let started = left("Salt Road S04E01.mkv", 600.0, 1);
    assert_eq!(
        resumed(&[file("Salt Road S01E01.mkv"), started]),
        at("Salt Road S04E01.mkv", 4, 1, 600.0)
    );
    assert_eq!(resumed(&[file("Salt Road S00E09.mkv")]), None);
}

#[test]
fn each_season_has_the_state_of_its_own_episodes_whatever_their_order() {
    let files = [
        left("Salt Road S01E03.mkv", 100.0, 1),
        left("Salt Road S02E01.mkv", 200.0, 2),
        left("Salt Road S03E02.mkv", 300.0, 3),
    ];
    // Of different lengths, one without episodes, not in order.
    let document = series(&[(3, 2), (1, 3), (4, 0), (2, 1)]);

    let page = page("tv-9", document, &files, &HashMap::new());

    let seasons = page["seasons"].as_array().unwrap();
    let positions = |season: &Value| -> Vec<Value> {
        let episodes = season["episodes"].as_array().unwrap();
        let position = |e: &Value| e["progress"]["position"].clone();
        episodes.iter().map(position).collect()
    };
    let shown: Vec<_> = (seasons.iter())
        .map(|season| json!([season["number"], positions(season)]))
        .collect();
    assert_eq!(
        shown,
        [
            json!([1, [null, null, 100.0]]),
            json!([2, [200.0]]),
            json!([3, [null, 300.0]]),
            json!([4, []]),
        ]
    );
}

#[test]
fn a_season_counts_what_is_seen_and_says_whether_it_is_on_the_disk() {
    let files = [
        left("Salt Road S00E01.mkv", SEEN, 1),
        left("Salt Road S01E01-E02.mkv", SEEN, 2),
        left("Salt Road S01E03.mkv", 600.0, 3),
    ];

    let page = page(
        "tv-9",
        series(&[(0, 2), (1, 4), (2, 1)]),
        &files,
        &HashMap::new(),
    );

    let seasons = page["seasons"].as_array().unwrap();
    let said = |s: &Value| json!([s["number"], s["seenEpisodes"], s["onDisk"]]);
    let said: Vec<Value> = seasons.iter().map(said).collect();
    assert_eq!(
        said,
        [
            json!([0, 1, true]),
            json!([1, 2, true]),
            json!([2, 0, false])
        ]
    );
}

#[test]
fn a_series_opens_on_a_season_with_something_to_play() {
    let opened = |seasons: &[(u32, u32)], files: &[File]| {
        page("tv-9", series(seasons), files, &HashMap::new())["openSeason"].clone()
    };
    let all = [(0, 1), (1, 1), (2, 1)];
    let (special, second) = (file("Salt Road S00E01.mkv"), file("Salt Road S02E01.mkv"));

    // That of the episode to go on with, whatever else is there.
    assert_eq!(opened(&all, &[special.clone(), second]), 2);
    // With nothing to go on with, one that has something; else the first that is not the specials.
    assert_eq!(opened(&all, &[special]), 0);
    assert_eq!(opened(&all, &[]), 1);
    assert_eq!(opened(&[(0, 1)], &[]), 0);
    assert_eq!(opened(&[], &[]), Value::Null);
    let film = page("movie-7", Document::default(), &[], &HashMap::new());
    assert_eq!(film["openSeason"], Value::Null);
}

#[test]
fn the_seasons_are_written_once() {
    for (work, document) in [
        ("tv-9", series(&[(1, 2)])),
        ("tv-9", series(&[])),
        ("movie-7", Document::default()),
    ] {
        let page = view::page(
            work.into(),
            Category::Series,
            document,
            &[],
            &HashMap::new(),
        );
        // On the text: a `Value` would hide the second.
        let text = serde_json::to_string(&page).unwrap();
        assert_eq!(text.matches(r#""seasons":"#).count(), 1, "{text}");
    }
}

#[test]
fn a_film_is_seen_from_its_end_credits() {
    let files = [left("Low Tide (2001).mkv", 3000.0, 1)];
    let key = Key {
        work: "movie-7".into(),
        season: 0,
        episode: 0,
    };
    let film = |credits: &HashMap<Key, f64>| {
        let page = page("movie-7", Document::default(), &files, credits);
        json!([
            page["seen"],
            page["progress"]["position"],
            page["resume"]["position"]
        ])
    };

    assert_eq!(
        film(&HashMap::from([(key, 2900.0)])),
        json!([true, null, 0.0])
    );
    assert_eq!(film(&HashMap::new()), json!([false, 3000.0, 3000.0]));
}

#[test]
fn an_episode_is_seen_from_its_end_credits() {
    let files = [left("Salt Road S01E01.mkv", 3000.0, 1)];
    let credits = HashMap::from([(
        Key {
            work: "tv-9".into(),
            season: 1,
            episode: 1,
        },
        2900.0,
    )]);

    let with = page("tv-9", series(&[(1, 1)]), &files, &credits);
    let without = page("tv-9", series(&[(1, 1)]), &files, &HashMap::new());

    assert_eq!(episodes(&with)[0][2], true);
    assert_eq!(episodes(&without)[0][2], false);
}

#[test]
fn of_two_files_of_an_episode_the_last_played_is_taken_whatever_their_order() {
    let mut files = [
        left("a/Salt Road S01E01.mkv", SEEN, 1),
        left("b/Salt Road S01E01.mkv", 600.0, 2),
        file("c/Salt Road S01E01.mkv"),
    ];
    for _ in 0..2 {
        let page = page("tv-9", series(&[(1, 1)]), &files, &HashMap::new());
        assert_eq!(
            episodes(&page),
            [json!(["b/Salt Road S01E01.mkv", 600.0, false])]
        );
        files.reverse();
    }
}

#[test]
fn the_other_files_of_an_episode_or_a_film_are_listed_by_path() {
    let mut files = [
        file("a/Salt Road S01E01.mkv"),
        left("b/Salt Road S01E01-E02.mkv", 600.0, 1),
        left("c/Salt Road S01E01.mkv", SEEN, 2),
        file("d/Salt Road S01E03.mkv"),
    ];
    let mut film = [
        left("Long (2001)/Long cd2.mkv", 600.0, 1),
        file("Long (2001)/Long cd1.mkv"),
        file("Long (2001)/extra.mkv"),
    ];
    for _ in 0..2 {
        let series = page("tv-9", series(&[(1, 4)]), &files, &HashMap::new());
        let episodes = series["seasons"][0]["episodes"].as_array().unwrap();
        let shown = |e: &Value| json!([e["video"], e.get("otherVideos")]);
        assert_eq!(
            episodes.iter().map(shown).collect::<Vec<_>>(),
            [
                json!([
                    "c/Salt Road S01E01.mkv",
                    ["a/Salt Road S01E01.mkv", "b/Salt Road S01E01-E02.mkv"]
                ]),
                json!(["b/Salt Road S01E01-E02.mkv", null]),
                json!(["d/Salt Road S01E03.mkv", null]),
                json!([null, null]),
            ]
        );
        let movie = page("movie-7", Document::default(), &film, &HashMap::new());
        assert_eq!(
            shown(&movie),
            json!([
                "Long (2001)/Long cd2.mkv",
                ["Long (2001)/Long cd1.mkv", "Long (2001)/extra.mkv"]
            ])
        );
        files.reverse();
        film.reverse();
    }
}

#[test]
fn of_two_files_never_played_the_first_by_path_is_taken_whatever_their_order() {
    let mut files = [
        file("a/Salt Road S01E01.mkv"),
        file("b/Salt Road S01E01.mkv"),
    ];
    for _ in 0..2 {
        assert_eq!(resumed(&files), at("a/Salt Road S01E01.mkv", 1, 1, 0.0));
        files.reverse();
    }
}

#[test]
fn a_file_of_several_episodes_is_that_of_each_and_they_are_seen_together() {
    let files = [
        left("Salt Road S01E01-E02.mkv", SEEN, 1),
        file("Salt Road S01E03.mkv"),
    ];

    let page = page("tv-9", series(&[(1, 3)]), &files, &HashMap::new());

    let both = json!(["Salt Road S01E01-E02.mkv", null, true]);
    assert_eq!(episodes(&page)[..2], [both.clone(), both]);
    // What follows is after the last of them.
    assert_eq!(resumed(&files), at("Salt Road S01E03.mkv", 1, 3, 0.0));
}

#[test]
fn a_file_of_several_episodes_is_taken_up_under_the_first() {
    let files = [left("Salt Road S01E01-E02.mkv", 600.0, 1)];

    assert_eq!(resumed(&files), at("Salt Road S01E01-E02.mkv", 1, 1, 600.0));
}

#[test]
fn a_file_that_claims_countless_episodes_makes_up_a_hundred_at_most() {
    for (name, first, last) in [
        ("Salt Road S05E01-E4294967295.mkv", 1, 100),
        (
            "Salt Road S05E4294967294-E4294967295.mkv",
            u32::MAX - 1,
            u32::MAX,
        ),
    ] {
        let cards = view::cards("tv-9", &series(&[]), &[file(name)], &HashMap::new());
        let places = [cards.first(), cards.last()].map(|card| card.unwrap().place);
        assert_eq!(places, [Some((5, first)), Some((5, last))]);
    }
}

#[test]
fn the_last_position_that_can_be_taken_up_comes_first() {
    let files = [
        left("Salt Road S01E01.mkv", 700.0, 1),
        left("Salt Road S02E02.mkv", 600.0, 3),
        left("Salt Road S02E01.mkv", SEEN, 2),
        file("Salt Road S02E03.mkv"),
    ];

    assert_eq!(resumed(&files), at("Salt Road S02E02.mkv", 2, 2, 600.0));
}

#[test]
fn an_episode_left_before_a_later_one_was_watched_waits() {
    let mut files = vec![
        left("Salt Road S01E03.mkv", 700.0, 1),
        left("Salt Road S03E05.mkv", SEEN, 2),
        file("Salt Road S03E06.mkv"),
    ];
    assert_eq!(resumed(&files), at("Salt Road S03E06.mkv", 3, 6, 0.0));

    // Nothing after the last watched: what was left is all there is to go on with.
    files.pop();
    assert_eq!(resumed(&files), at("Salt Road S01E03.mkv", 1, 3, 700.0));
}

#[test]
fn watching_what_comes_before_an_episode_already_seen_leaves_the_one_left_part_way() {
    // One skipped, watched once the next was seen.
    let files = [
        left("Salt Road S01E04.mkv", SEEN, 1),
        left("Salt Road S01E05.mkv", 600.0, 2),
        left("Salt Road S01E03.mkv", SEEN, 3),
    ];

    assert_eq!(resumed(&files), at("Salt Road S01E05.mkv", 1, 5, 600.0));
}

#[test]
fn a_special_left_part_way_is_taken_up() {
    let files = [
        left("Salt Road S00E02.mkv", 600.0, 1),
        file("Salt Road S01E01.mkv"),
    ];

    assert_eq!(resumed(&files), at("Salt Road S00E02.mkv", 0, 2, 600.0));
}

#[test]
fn else_it_is_the_episode_on_the_disk_after_the_last_watched() {
    let files = [
        file("Salt Road S01E01.mkv"),
        left("Salt Road S01E02.mkv", SEEN, 2),
        // S01E03 is not there. This one was watched before.
        left("Salt Road S02E03.mkv", SEEN, 1),
        file("Salt Road S02E02.mkv"),
        // A special watched since says nothing of what follows.
        left("Salt Road S00E01.mkv", SEEN, 3),
        file("Salt Road S00E02.mkv"),
    ];

    assert_eq!(resumed(&files), at("Salt Road S02E02.mkv", 2, 2, 0.0));
}

#[test]
fn else_it_is_the_first_on_the_disk() {
    let first = at("Salt Road S01E02.mkv", 1, 2, 0.0);
    let special = file("Salt Road S00E01.mkv");
    let never = [
        special.clone(),
        file("Salt Road S02E01.mkv"),
        file("Salt Road S01E02.mkv"),
    ];
    assert_eq!(resumed(&never), first);

    let all_seen = [
        left("Salt Road S01E02.mkv", SEEN, 1),
        left("Salt Road S02E03.mkv", SEEN, 2),
    ];
    assert_eq!(resumed(&all_seen), first);

    assert_eq!(resumed(&[special]), None);
    assert_eq!(resumed(&[]), None);
}

#[test]
fn a_film_says_the_same_of_its_video() {
    let film = |files: &[File]| {
        let page = page("movie-7", Document::default(), files, &HashMap::new());
        let of = |name: &str| page[name].clone();
        [of("video"), of("progress"), of("seen"), of("resume")]
    };
    let resume = |video: &str, position: f64| {
        json!({"video": video, "season": null, "episode": null,
               "position": position})
    };
    let (one, other) = ("Low Tide (2001).mkv", "Low Tide (2001) 4k.mkv");

    assert_eq!(
        film(&[left(one, 600.0, 2), left(other, SEEN, 1)]),
        [
            json!(one),
            json!({"position": 600.0, "duration": HOUR}),
            json!(false),
            resume(one, 600.0)
        ]
    );
    assert_eq!(
        film(&[left(one, SEEN, 1)]),
        [json!(one), Value::Null, json!(true), resume(one, 0.0)]
    );
    assert_eq!(
        film(&[]),
        [Value::Null, Value::Null, json!(false), Value::Null]
    );
}

#[test]
fn a_series_has_no_state_of_its_own() {
    let page = page("tv-9", series(&[]), &[], &HashMap::new());

    for name in ["video", "otherVideos", "progress", "seen"] {
        assert_eq!(page.get(name), None, "{name}");
    }
    assert_eq!(
        (&page["seasons"], &page["resume"]),
        (&json!([]), &Value::Null)
    );
}

fn work(id: &str, title: &str, files: Vec<File>) -> Work {
    Work {
        id: id.to_owned(),
        category: Category::Series,
        document: Arc::new(Document {
            title: title.to_owned(),
            ..Document::default()
        }),
        files,
    }
}

/// What a grid says of one work: when it was added, if it is seen, its episodes and those seen.
fn counted(id: &str, files: Vec<File>) -> Value {
    let works = vec![work(id, "Salt Road", files)];
    let grid = grid::grid(works, &HashMap::new(), &Asked::default());
    let shown = serde_json::to_value(&grid[0]).unwrap();
    let of = |name: &str| shown.get(name).cloned();
    json!([of("seen"), of("episodes"), of("seenEpisodes")])
}

#[test]
fn a_series_is_seen_once_every_episode_on_the_disk_is() {
    let (first, second) = ("Salt Road S01E01.mkv", "Salt Road S01E02.mkv");
    let special = "Salt Road S00E01.mkv";
    for (files, expected) in [
        (
            vec![left(first, SEEN, 1), file(second)],
            json!([false, 2, 1]),
        ),
        (
            vec![left(first, SEEN, 1), left(second, SEEN, 2)],
            json!([true, 2, 2]),
        ),
        // Two files of one episode, and one file of two.
        (
            vec![left(first, SEEN, 1), file("4k/Salt Road S01E01.mkv")],
            json!([true, 1, 1]),
        ),
        (
            vec![left("Salt Road S01E01-E02.mkv", SEEN, 1)],
            json!([true, 2, 2]),
        ),
        // Specials count only when there is nothing else.
        (
            vec![left(first, SEEN, 1), file(special)],
            json!([true, 1, 1]),
        ),
        (vec![file(special)], json!([false, 1, 0])),
        (vec![left(special, SEEN, 1)], json!([true, 1, 1])),
    ] {
        assert_eq!(counted("tv-9", files.clone()), expected, "{files:?}");
    }
}

#[test]
fn an_episode_that_is_not_on_the_disk_keeps_no_series_from_being_seen() {
    let mut work = work(
        "tv-9",
        "Salt Road",
        vec![left("Salt Road S01E01.mkv", SEEN, 1)],
    );
    Arc::make_mut(&mut work.document).seasons = series(&[(1, 3)]).seasons;

    let grid = grid::grid(vec![work], &HashMap::new(), &Asked::default());

    assert!(grid[0].seen);
}

#[test]
fn a_film_is_seen_as_its_video_is_and_has_no_episodes() {
    let film = "Low Tide (2001).mkv";
    assert_eq!(
        counted("movie-7", vec![left(film, SEEN, 1)]),
        json!([true, null, null])
    );
    assert_eq!(
        counted("movie-7", vec![left(film, 600.0, 1)]),
        json!([false, null, null])
    );
}

/// Four works, given in no order: title, year, and the dates of their files.
fn shelf() -> Vec<Work> {
    let dated = |path: &str, modified| File {
        modified,
        ..file(path)
    };
    let mut works = vec![
        work("movie-4", "Éden", vec![dated("a (2001).mkv", 20)]),
        work("movie-3", "zoo", vec![dated("b (2001).mkv", 20)]),
        work(
            "movie-2",
            "Anvil",
            vec![dated("c (2001).mkv", 30), dated("d (2001).mkv", 10)],
        ),
        work("movie-1", "eden", vec![left("e (2001).mkv", SEEN, 1)]),
    ];
    for (work, year) in works
        .iter_mut()
        .zip([Some(1990), None, Some(1980), Some(2002)])
    {
        Arc::make_mut(&mut work.document).year = year;
    }
    Arc::make_mut(&mut works[0].document).genres = vec!["Drame".into(), "Étrange".into()];
    Arc::make_mut(&mut works[1].document).genres = vec!["Zombies".into(), "Drame".into()];
    works
}

fn shown(asked: &Asked) -> Vec<String> {
    let grid = grid::grid(shelf(), &HashMap::new(), asked);
    grid.into_iter().map(|work| work.id).collect()
}

#[test]
fn a_grid_is_sorted_by_title_or_the_newest_first() {
    let sorted = |sort| {
        shown(&Asked {
            sort,
            ..Asked::default()
        })
    };
    assert_eq!(
        sorted(Sort::Title),
        ["movie-2", "movie-1", "movie-4", "movie-3"]
    );
    // By the newest file of each, then by title.
    assert_eq!(
        sorted(Sort::Added),
        ["movie-2", "movie-4", "movie-3", "movie-1"]
    );
    // Without a year, last.
    assert_eq!(
        sorted(Sort::Year),
        ["movie-1", "movie-4", "movie-2", "movie-3"]
    );
}

#[test]
fn a_grid_holds_only_what_is_asked() {
    let genre = |genre: &str| {
        shown(&Asked {
            genre: Some(genre.to_owned()),
            ..Asked::default()
        })
    };
    assert_eq!(genre("Drame"), ["movie-4", "movie-3"]);
    assert_eq!(genre("drame"), [""; 0]);
    let of_1990 = Asked {
        year: Some(1990),
        ..Asked::default()
    };
    assert_eq!(shown(&of_1990), ["movie-4"]);
    let unseen = Asked {
        unseen: true,
        ..Asked::default()
    };
    assert_eq!(shown(&unseen), ["movie-2", "movie-4", "movie-3"]);
}

fn sought(title: &str) -> Asked {
    Asked {
        q: Some(title.to_owned()),
        ..Asked::default()
    }
}

#[test]
fn a_title_is_sought_without_accents_or_case_anywhere_in_it() {
    assert_eq!(shown(&sought("DÉN")), ["movie-1", "movie-4"]);
    assert_eq!(shown(&sought("a nvil")), ["movie-2"]);
    assert_eq!(shown(&sought("salt")), [""; 0]);
    // No letter in it: nothing, and not everything.
    assert_eq!(shown(&sought("?!")), [""; 0]);
    let of_1990 = Asked {
        year: Some(1990),
        ..sought("eden")
    };
    assert_eq!(shown(&of_1990), ["movie-4"]);

    let mut salt = work("tv-9", "Route du sel", vec![file("a.mkv")]);
    Arc::make_mut(&mut salt.document).original_title = "Salt Road".into();
    let found = grid::grid(vec![salt], &HashMap::new(), &sought("salt road"));
    assert_eq!(found.len(), 1);
}

/// The videos without a work that are found, by their identifier and the title they have.
fn found(asked: &Asked) -> Value {
    let alone = [
        file("Trips/Été 2.mkv"),
        left("été 1.mkv", SEEN, 1),
        file("Salt Road/Season 1/02 - The well.mkv"),
        file("Low Tide (2001)/grp-lt.mkv"),
    ];
    serde_json::to_value(grid::files(&alone, asked)).unwrap()
}

#[test]
fn a_video_without_a_work_is_found_by_its_name_or_one_of_its_folders() {
    let (first, second) = (
        json!({"video": "été 1.mkv", "title": "été 1", "folder": "",
               "recognised": null}),
        json!({"video": "Trips/Été 2.mkv", "title": "Été 2", "folder": "Trips",
               "recognised": null}),
    );
    let well = json!({"video": "Salt Road/Season 1/02 - The well.mkv", "title": "02 - The well",
                      "folder": "Salt Road/Season 1",
                      "recognised": {"type": "tv", "title": "Salt Road"}});
    let tide = json!({"video": "Low Tide (2001)/grp-lt.mkv", "title": "grp-lt",
                      "folder": "Low Tide (2001)",
                      "recognised": {"type": "movie", "title": "Low Tide"}});
    assert_eq!(found(&sought("ete")), json!([first, second]));
    assert_eq!(found(&sought("SALT")), json!([well]));
    assert_eq!(found(&sought("season 1")), json!([well]));
    assert_eq!(found(&sought("low tide")), json!([tide]));
    // The extension is no name, and two folders are not one.
    assert_eq!(found(&sought("mkv")), json!([]));
    assert_eq!(found(&sought("road season")), json!([]));
    assert_eq!(found(&sought("?!")), json!([]));
    assert_eq!(found(&Asked::default()), Value::Null);
    let unseen = Asked {
        unseen: true,
        ..sought("ete")
    };
    assert_eq!(found(&unseen), json!([second]));
}

#[test]
fn a_video_without_a_work_has_no_category_genre_or_year() {
    for asked in [
        Asked {
            category: Some(Category::Films),
            ..sought("ete")
        },
        Asked {
            genre: Some("Drame".into()),
            ..sought("ete")
        },
        Asked {
            year: Some(2001),
            ..sought("ete")
        },
    ] {
        assert_eq!(found(&asked), json!([]), "{asked:?}");
    }
}

#[test]
fn the_filters_are_the_genres_by_name_and_the_newest_years_first_each_once() {
    let mut works = shelf();
    Arc::make_mut(&mut works[1].document).year = Some(1990);

    let filters = serde_json::to_value(grid::filters(works)).unwrap();

    assert_eq!(
        filters,
        json!({"genres": ["Drame", "Étrange", "Zombies"], "years": [2002, 1990, 1980]})
    );
}

fn at_home(works: Vec<Work>, alone: &[File]) -> Value {
    serde_json::to_value(home(works, alone, &HashMap::new(), None)).unwrap()
}

/// This field of each item of a row.
fn each(row: &Value, field: &str) -> Vec<Value> {
    let items = row.as_array().unwrap().iter();
    items.map(|item| item[field].clone()).collect()
}

#[test]
fn what_was_started_is_taken_up_from_the_last_played_one_card_for_each_work() {
    let works = vec![
        work("movie-1", "Seen", vec![left("a (2001).mkv", SEEN, 9)]),
        work("movie-2", "Never", vec![file("b (2001).mkv")]),
        work("movie-3", "Older", vec![left("c (2001).mkv", 600.0, 2)]),
        work(
            "tv-9",
            "Salt Road",
            vec![
                left("Salt Road S01E01.mkv", 600.0, 3),
                left("Salt Road S01E02.mkv", 700.0, 5),
            ],
        ),
        // Its next episode is not started: that is for another row.
        work(
            "tv-8",
            "Next",
            vec![left("Next S01E01.mkv", SEEN, 8), file("Next S01E02.mkv")],
        ),
    ];
    let alone = [
        left("trips/holiday.2003.mkv", 60.0, 4),
        left("wedding.mkv", SEEN, 7),
        file("garden.mkv"),
    ];

    let home = at_home(works, &alone);

    assert_eq!(
        each(&home["resume"], "title"),
        ["Salt Road", "holiday.2003", "Older"]
    );
    assert_eq!(
        home["resume"][1],
        json!({"video": "trips/holiday.2003.mkv", "workId": null, "category": null,
               "title": "holiday.2003", "year": null, "folder": "trips", "season": null, "episode": null, "episodeTitle": null,
               "image": null, "position": 60.0, "duration": HOUR})
    );
}

#[test]
fn a_video_that_belongs_to_no_work_is_taken_up_only_when_no_category_is_asked() {
    let resumed = |asked| {
        let works = vec![work(
            "tv-9",
            "Salt Road",
            vec![left("Salt Road S01E01.mkv", 600.0, 1)],
        )];
        let home = home(
            works,
            &[left("holiday.mkv", 60.0, 2)],
            &HashMap::new(),
            asked,
        );
        each(&serde_json::to_value(home).unwrap()["resume"], "title")
    };

    assert_eq!(resumed(None), ["holiday", "Salt Road"]);
    assert_eq!(resumed(Some(Category::Series)), ["Salt Road"]);
}

#[test]
fn a_card_to_take_up_has_the_image_of_its_episode_or_else_of_its_work() {
    let taken_up = |id: &str, path: &str, still: Option<&str>, backdrop: Option<&str>| {
        let mut work = work(id, "Salt Road", vec![left(path, 600.0, 1)]);
        Arc::make_mut(&mut work.document).backdrop = backdrop.map(str::to_owned);
        Arc::make_mut(&mut work.document).poster = Some("poster.jpg".into());
        Arc::make_mut(&mut work.document).seasons = series(&[(1, 2), (2, 2)]).seasons;
        let listed = &mut Arc::make_mut(&mut work.document).seasons[1].episodes[1];
        listed.title = "The well".into();
        listed.still = still.map(str::to_owned);
        at_home(vec![work], &[])["resume"][0].clone()
    };
    let (listed, not_listed) = ("Salt Road S02E02.mkv", "Salt Road S02E07.mkv");

    assert_eq!(
        taken_up("tv-9", listed, Some("still.jpg"), Some("back.jpg")),
        json!({"video": listed, "workId": "tv-9", "category": "series", "title": "Salt Road",
               "year": null, "folder": null, "season": 2, "episode": 2, "episodeTitle": "The well", "image": "still.jpg",
               "position": 600.0, "duration": HOUR})
    );
    for (id, path, backdrop, title, image) in [
        (
            "tv-9",
            listed,
            Some("back.jpg"),
            Some("The well"),
            "back.jpg",
        ),
        ("tv-9", listed, None, Some("The well"), "poster.jpg"),
        ("tv-9", not_listed, Some("back.jpg"), None, "back.jpg"),
        (
            "movie-7",
            "Low Tide (2001).mkv",
            Some("back.jpg"),
            None,
            "back.jpg",
        ),
    ] {
        let card = taken_up(id, path, None, backdrop);
        assert_eq!(
            (&card["episodeTitle"], &card["image"]),
            (&json!(title), &json!(image)),
            "{path}"
        );
    }
}

/// Films numbered from 1, each added after the one before, the first `started` of them played
/// in that order too.
fn films(count: i64, started: i64) -> Vec<Work> {
    let film = |number| {
        let path = format!("{number} (2001).mkv");
        let its = match number <= started {
            true => left(&path, 600.0, number),
            false => file(&path),
        };
        let mut film = work(
            &format!("movie-{number}"),
            &number.to_string(),
            vec![File {
                modified: number,
                ..its
            }],
        );
        Arc::make_mut(&mut film.document).backdrop = Some(format!("{number}.jpg"));
        film
    };
    (1..=count).map(film).collect()
}

#[test]
fn the_rows_hold_twenty_at_most_the_last_first() {
    let home = at_home(films(50, 25), &[]);

    let last = |from: i64| -> Vec<Value> {
        let numbers = (from - 19..=from).rev();
        numbers.map(|number| json!(number.to_string())).collect()
    };
    assert_eq!(each(&home["resume"], "title"), last(25));
    assert_eq!(each(&home["recent"], "title"), last(50));
}

#[test]
fn the_works_added_together_come_by_title() {
    let works = ["zoo", "Éden"].map(|title| work(title, title, vec![file("a (2001).mkv")]));

    let home = at_home(works.into(), &[]);

    assert_eq!(each(&home["recent"], "title"), ["Éden", "zoo"]);
}

#[test]
fn five_works_with_a_backdrop_are_featured_those_to_take_up_first_and_none_twice() {
    let featured = |works| each(&at_home(works, &[])["featured"], "title");

    assert_eq!(featured(films(50, 25)), ["25", "24", "23", "22", "21"]);
    assert_eq!(featured(films(8, 2)), ["2", "1", "8", "7", "6"]);
    assert_eq!(featured(films(3, 2)), ["2", "1", "3"]);
    let mut works = films(4, 2);
    Arc::make_mut(&mut works[1].document).backdrop = None;
    Arc::make_mut(&mut works[3].document).backdrop = None;
    assert_eq!(featured(works), ["1", "3"]);
}

#[test]
fn a_featured_work_says_what_to_play_as_its_page_does() {
    let mut work = work("tv-9", "Salt Road", vec![file("Salt Road S01E02.mkv")]);
    let document = Arc::make_mut(&mut work.document);
    document.year = Some(2002);
    document.overview = "A road.".into();
    document.backdrop = Some("back.jpg".into());
    document.logo = Some("logo.png".into());

    let home = at_home(vec![work], &[]);

    assert_eq!(
        home["featured"],
        json!([{"id": "tv-9", "category": "series", "title": "Salt Road", "year": 2002,
                "rating": null, "genres": [], "certification": null, "seasons": 1,
                "endYear": null,
                "overview": "A road.", "backdrop": "back.jpg", "logo": "logo.png",
                "resume": {"video": "Salt Road S01E02.mkv", "season": 1, "episode": 2,
                           "position": 0.0}}])
    );
}

#[test]
fn a_featured_series_says_how_it_is_rated_and_how_many_seasons_are_there() {
    let files = ["S00E01", "S01E01", "S01E02", "S03E01"];
    let files = files.map(|its| file(&format!("Salt Road {its}.mkv")));
    let mut work = work("tv-9", "Salt Road", files.into());
    let document = Arc::make_mut(&mut work.document);
    // TMDB lists a season of which nothing is there.
    document.seasons = series(&[(1, 2), (2, 2)]).seasons;
    document.backdrop = Some("back.jpg".into());
    document.rating = Some(7.5);
    document.genres = vec!["Drame".into()];
    document.certification = Some("12".into());
    document.end_year = Some(2005);

    let featured = at_home(vec![work], &[])["featured"][0].clone();

    assert_eq!(
        ["rating", "genres", "certification", "seasons", "endYear"].map(|its| &featured[its]),
        [
            &json!(7.5),
            &json!(["Drame"]),
            &json!("12"),
            &json!(2),
            &json!(2005)
        ]
    );
}

#[test]
fn a_featured_film_has_no_seasons() {
    let home = at_home(films(1, 0), &[]);

    assert_eq!(home["featured"][0]["seasons"], Value::Null);
}

#[test]
fn what_follows_the_episode_watched_last_is_proposed_the_last_watched_first() {
    let followed = |id: &str, title: &str, at: i64| {
        let first = left(&format!("{title} S01E01.mkv"), SEEN, at);
        work(id, title, vec![first, file(&format!("{title} S01E02.mkv"))])
    };
    let mut told = followed("tv-1", "Older", 2);
    let document = Arc::make_mut(&mut told.document);
    document.year = Some(2002);
    document.backdrop = Some("back.jpg".into());
    document.seasons = series(&[(1, 2)]).seasons;
    document.seasons[0].episodes[1].runtime = Some(45);
    document.seasons[0].episodes[1].title = "The well".into();

    let home = at_home(vec![told, followed("tv-2", "Newer", 5)], &[]);

    assert_eq!(each(&home["next"], "title"), ["Newer", "Older"]);
    assert_eq!(home["next"][0]["duration"], json!(0.0));
    assert_eq!(
        home["next"][1],
        json!({"video": "Older S01E02.mkv", "workId": "tv-1", "category": "series",
               "title": "Older", "year": 2002, "folder": null, "season": 1, "episode": 2,
               "episodeTitle": "The well", "image": "back.jpg", "position": 0.0,
               "duration": 2700.0})
    );
    assert_eq!(home["resume"], json!([]));
}

#[test]
fn nothing_is_proposed_of_what_does_not_follow_something_watched() {
    let series = |title: &str, files: &[(&str, Option<f64>)]| {
        let files = files.iter().map(|&(place, position)| {
            let path = format!("{title} {place}.mkv");
            position.map_or_else(|| file(&path), |position| left(&path, position, 1))
        });
        work(title, title, files.collect())
    };
    let works = vec![
        work("movie-1", "Seen", vec![left("a (2001).mkv", SEEN, 9)]),
        work("movie-2", "Film", vec![file("b (2001).mkv")]),
        series("Never", &[("S01E01", None)]),
        series("All", &[("S01E01", Some(SEEN))]),
        series("Special", &[("S00E01", Some(SEEN)), ("S01E01", None)]),
        // Nothing follows it: the button goes back to the first.
        series("Before", &[("S01E01", None), ("S01E02", Some(SEEN))]),
        series(
            "Started",
            &[("S01E01", Some(SEEN)), ("S01E02", Some(600.0))],
        ),
    ];

    let home = at_home(works, &[]);

    assert_eq!(home["next"], json!([]));
    assert_eq!(each(&home["resume"], "title"), ["Started"]);
}

#[test]
fn an_episode_left_before_the_last_watched_does_not_hold_back_what_follows() {
    let files = vec![
        left("Salt Road S01E05.mkv", 600.0, 1),
        left("Salt Road S01E02.mkv", SEEN, 2),
        file("Salt Road S01E03.mkv"),
    ];

    let home = at_home(vec![work("tv-9", "Salt Road", files)], &[]);

    assert_eq!(home["resume"], json!([]));
    assert_eq!(each(&home["next"], "video"), ["Salt Road S01E03.mkv"]);
}

#[test]
fn what_follows_holds_twenty_at_most() {
    let works = (1..=25).map(|number| {
        let title = number.to_string();
        let files = vec![
            left(&format!("{title} S01E01.mkv"), SEEN, number),
            file(&format!("{title} S01E02.mkv")),
        ];
        work(&format!("tv-{number}"), &title, files)
    });

    let home = at_home(works.collect(), &[]);

    let last: Vec<Value> = (6..=25).rev().map(|its| json!(its.to_string())).collect();
    assert_eq!(each(&home["next"], "title"), last);
}
