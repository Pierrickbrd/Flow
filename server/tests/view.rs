//! What a title page shows of the files of its work, and what its button takes up.

use std::{collections::HashMap, path::PathBuf};

use flow_server::{
    document::{Category, Document, Episode, Season},
    markers::Key,
    store::Progress,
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
        // TMDB does not list it: no episode is made up for it.
        file("Salt Road S01E09.mkv"),
        // Nor for what is no episode.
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
fn a_file_that_claims_countless_episodes_costs_nothing() {
    let files = [file("Salt Road S01E01-E4294967295.mkv")];

    assert_eq!(resumed(&files).unwrap().episode, Some(1));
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
