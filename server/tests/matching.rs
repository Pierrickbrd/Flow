use std::path::Path;

use flow_server::matching::{
    Candidate, Choice, Kind, Match, Name, Step, choose, is_stale, name_of, next_step, oldest_kept,
    parse_work, work_id,
};

const DAY: i64 = 24 * 3600;

fn candidate(id: u64, title: &str, original: &str, year: Option<u32>) -> Candidate {
    Candidate {
        id,
        title: title.into(),
        original_title: original.into(),
        year,
    }
}

#[test]
fn the_title_and_the_year_decide_and_a_doubt_chooses_nothing() {
    let two_years = [
        candidate(1, "The Amber Gate", "The Amber Gate", Some(1990)),
        candidate(2, "The Amber Gate", "The Amber Gate", Some(2010)),
    ];
    let twins = [
        candidate(1, "Twin", "Twin", Some(2000)),
        candidate(2, "Twin", "Twin", Some(2000)),
    ];
    let neighbours = [
        candidate(1, "Near", "Near", Some(2000)),
        candidate(2, "Near", "Near", Some(2001)),
    ];
    let accented = [candidate(3, "Éléonore à l'Été", "Eleonor", Some(2000))];
    let punctuated = [
        candidate(4, "Salt : The Road", "?!", None),
        candidate(5, "L’Or d'Ana", "...", None),
    ];
    let cases: &[(&str, Option<u32>, &[Candidate], Choice)] = &[
        ("The Amber Gate", Some(2010), &two_years, Choice::One(2)),
        ("The Amber Gate", Some(1991), &two_years, Choice::One(1)),
        ("The Amber Gate", Some(2000), &two_years, Choice::Nothing),
        ("The Amber Gate", None, &two_years, Choice::Doubt),
        ("Twin", Some(2000), &twins, Choice::Doubt),
        ("Twin", Some(2001), &twins, Choice::Doubt),
        ("Near", Some(2001), &neighbours, Choice::One(2)),
        ("Near", Some(2002), &neighbours, Choice::One(2)),
        ("Near", Some(2003), &neighbours, Choice::Nothing),
        ("ELEONORE  a L'ete", Some(2000), &accented, Choice::One(3)),
        ("eleonor", Some(1999), &accented, Choice::One(3)),
        ("eleonor", None, &accented, Choice::One(3)),
        ("Eleonora", Some(2000), &accented, Choice::Nothing),
        ("Twin", Some(2000), &[], Choice::Nothing),
        ("Salt - The Road", None, &punctuated, Choice::One(4)),
        ("salt: the road", None, &punctuated, Choice::One(4)),
        ("L'Or d’Ana", None, &punctuated, Choice::One(5)),
        ("***", None, &punctuated, Choice::Nothing),
    ];

    for (title, year, candidates, chosen) in cases {
        assert_eq!(
            choose(title, *year, candidates),
            *chosen,
            "{title} {year:?}"
        );
    }
}

#[test]
fn a_candidate_given_twice_is_one_and_one_without_a_year_is_not_dated() {
    let twice = [
        candidate(1, "Echo", "Echo", Some(2000)),
        candidate(1, "Echo", "Echo", Some(2000)),
    ];
    let undated = [candidate(2, "Echo", "Echo", None)];

    assert_eq!(choose("Echo", Some(2000), &twice), Choice::One(1));
    assert_eq!(choose("Echo", Some(2000), &undated), Choice::Nothing);
    assert_eq!(choose("Echo", None, &undated), Choice::One(2));
}

#[test]
fn the_marks_of_japanese_are_not_accents() {
    // "ga" and "ka" differ by a mark that decomposition separates.
    let found = [candidate(1, "かき", "かき", None)];

    assert_eq!(choose("がき", None, &found), Choice::Nothing);
    assert_eq!(choose("かき", None, &found), Choice::One(1));
}

#[test]
fn a_name_gives_what_is_searched_and_the_identifier_written_in_it() {
    let film = |tmdb| Name {
        kind: Kind::Movie,
        title: "Low Tide".into(),
        year: Some(2001),
        tmdb,
    };
    let show = |tmdb| Name {
        kind: Kind::Show,
        title: "Salt Road".into(),
        year: None,
        tmdb,
    };

    for (path, expected) in [
        ("Low Tide (2001).mkv", Some(film(None))),
        ("Low Tide (2001) [tmdbid-77].mkv", Some(film(Some(77)))),
        (
            "Low Tide (2001) [TMDBID-78]/Low Tide.mkv",
            Some(film(Some(78))),
        ),
        (
            "Salt Road [tmdbid-5]/Season 1/Salt Road S01E01.mkv",
            Some(show(Some(5))),
        ),
        ("Salt Road S01E02 [tmdbid-x].mkv", Some(show(None))),
        ("holiday.mkv", None),
    ] {
        assert_eq!(name_of(Path::new(path)), expected, "{path}");
    }
}

#[test]
fn a_work_is_named_by_its_kind_and_number() {
    for (kind, named) in [(Kind::Movie, "movie-12"), (Kind::Show, "tv-12")] {
        assert_eq!(work_id(kind, 12), named);
        assert_eq!(parse_work(named), Some((kind, 12)));
        assert_eq!(Kind::parse(kind.as_str()), Some(kind));
    }
    for other in ["", "tv", "tv-", "tv-x", "film-1", "tv-1/.."] {
        assert_eq!(parse_work(other), None, "{other}");
    }
}

#[test]
fn a_name_that_gave_nothing_waits_seven_days_and_a_correction_is_never_searched_over() {
    let matched = |work: Option<&str>, manual, tried_at| Match {
        work: work.map(Into::into),
        manual,
        tried_at,
    };
    let now = 100 * DAY;
    let cases = [
        (matched(None, false, now - 7 * DAY + 1), Step::Leave),
        (matched(None, false, now - 7 * DAY), Step::Search),
        (matched(Some("tv-1"), false, 0), Step::Have("tv-1")),
        (matched(Some("tv-1"), false, now - DAY), Step::Leave),
        (matched(Some("tv-1"), true, 0), Step::Have("tv-1")),
        (matched(None, true, 0), Step::Leave),
        // A clock set back: a date from days ahead makes nobody wait.
        (matched(None, false, now + DAY), Step::Leave),
        (matched(None, false, now + DAY + 1), Step::Search),
    ];

    assert_eq!(next_step(None, now), Step::Search);
    for (existing, step) in &cases {
        assert_eq!(next_step(Some(existing), now), *step, "{existing:?}");
    }
}

#[test]
fn a_work_is_refreshed_at_150_days_and_dropped_past_180() {
    assert!(!is_stale(0, 150 * DAY - 1));
    assert!(is_stale(0, 150 * DAY));
    // Dated by a clock since set back.
    assert!(!is_stale(DAY, 0));
    assert!(is_stale(DAY + 1, 0));
    assert_eq!(oldest_kept(180 * DAY + 1), 1);
}
