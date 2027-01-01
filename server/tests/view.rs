//! What a title page shows of the files of its work, and what its button takes up.

use std::{collections::HashMap, path::PathBuf};

use flow_server::{
    document::{Category, Document, Episode, Season},
    markers::{Key, Progress},
    view::{self, File, Left, Resume},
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
        left("Salt Road S02E02.mkv", 600.0, 2),
        left("Salt Road S02E01.mkv", SEEN, 3),
        file("Salt Road S02E03.mkv"),
    ];

    assert_eq!(resumed(&files), at("Salt Road S02E02.mkv", 2, 2, 600.0));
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

    for name in ["video", "progress", "seen"] {
        assert_eq!(page.get(name), None, "{name}");
    }
    assert_eq!(
        (&page["seasons"], &page["resume"]),
        (&json!([]), &Value::Null)
    );
}
