use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

use flow_server::names::{Recognized, recognize, tmdb_id};

fn film(title: &str, year: u32) -> Recognized {
    Recognized::Film {
        title: title.into(),
        year,
    }
}

fn episode(
    series: &str,
    year: Option<u32>,
    season: u32,
    (first, last): (u32, u32),
    title: Option<&str>,
) -> Recognized {
    Recognized::Episode {
        series: series.into(),
        year,
        season,
        first,
        last,
        title: title.map(Into::into),
    }
}

fn check<const N: usize>(cases: [(&str, Recognized); N]) {
    for (path, expected) in cases {
        assert_eq!(recognize(Path::new(path)), expected, "{path}");
    }
}

#[test]
fn a_film_is_a_title_and_a_year() {
    check([
        (
            "movies/Blue Kettle (2002)/whatever.mkv",
            film("Blue Kettle", 2002),
        ),
        // The folder comes before the file.
        (
            "Blue Kettle (2002)/Kettle.2003.mkv",
            film("Blue Kettle", 2002),
        ),
        (
            "movies/A Kettle - Part Two (2024).mkv",
            film("A Kettle - Part Two", 2024),
        ),
        (
            "The Baker's Kettle (2011)/a.mkv",
            film("The Baker's Kettle", 2011),
        ),
        (
            "movies/The.Kettle.2024.2160p.UHD.BRRip.x265.DV.DD+5.1.mkv",
            film("The Kettle", 2024),
        ),
        ("The_Kettle_2024_x265-GRP.mkv", film("The Kettle", 2024)),
        ("[Group] Kettle - 2024 [1080p].mkv", film("Kettle", 2024)),
        (
            "Kettle (Long Cut) (2012) (1080p).mkv",
            film("Kettle (Long Cut)", 2012),
        ),
    ]);
}

#[test]
fn a_title_may_hold_a_year_or_a_number() {
    check([
        ("1931 (2018)/1931.mkv", film("1931", 2018)),
        ("1931.2018.1080p.mkv", film("1931", 2018)),
        ("Kettle 2051 (2017).mkv", film("Kettle 2051", 2017)),
        ("Kettle.2051.2017.10bit.mkv", film("Kettle 2051", 2017)),
        // The parenthesised one first, even followed by another.
        ("Kettle (2017) 2051.mkv", film("Kettle", 2017)),
        (
            "tv/1931/Season 1/1931 - 03.mkv",
            episode("1931", None, 1, (3, 3), None),
        ),
        ("1931.S01E02.mkv", episode("1931", None, 1, (2, 2), None)),
    ]);
}

#[test]
fn an_identifier_is_not_part_of_a_title() {
    check([
        ("Kettle (2002) [tmdbid-123]/a.mkv", film("Kettle", 2002)),
        ("Kettle [tmdbid-123] (2002).mkv", film("Kettle", 2002)),
        ("Kettle {tmdb-123} (2002).mkv", film("Kettle", 2002)),
        (
            "Kettle [tmdbid-2019]/Season 1/Kettle S01E01.mkv",
            episode("Kettle", None, 1, (1, 1), None),
        ),
    ]);
}

#[test]
fn an_identifier_too_large_for_the_database_is_none() {
    for (path, id) in [
        (
            "A (2000) [tmdbid-9223372036854775807].mkv",
            Some(i64::MAX as u64),
        ),
        ("A (2000) [tmdbid-9223372036854775808].mkv", None),
        (
            "A [tmdbid-7]/A (2000) [tmdbid-18446744073709551615].mkv",
            Some(7),
        ),
    ] {
        assert_eq!(tmdb_id(Path::new(path)), id, "{path}");
    }
}

#[test]
fn an_episode_is_marked_by_its_season_and_number() {
    check([
        (
            "tv/Kettle (2019)/Season 2/Kettle (2019) - S02E01 - COLD WATER [Bluray-1080p][Opus 2.0][AV1]-GRP.mkv",
            episode("Kettle", Some(2019), 2, (1, 1), Some("COLD WATER")),
        ),
        (
            "tv/[Group] Kettle - Long Boil - S03E01 v3 [1080p BD AV1][Dual Audio].mkv",
            episode("Kettle - Long Boil", None, 3, (1, 1), None),
        ),
        (
            "tv/Kettle.and.the.Cup.S01E01.First.Water.2160p.WEB-DL.mkv",
            episode("Kettle and the Cup", None, 1, (1, 1), Some("First Water")),
        ),
        (
            "tv/Kettle S01E01 Pilot  [1080p x265 10bit GRP].mkv",
            episode("Kettle", None, 1, (1, 1), Some("Pilot")),
        ),
        (
            "tv/Kettle S03E03 1080p 10bit WEBRip 6CH x265 HEVC-GRP.mkv",
            episode("Kettle", None, 3, (3, 3), None),
        ),
        (
            "Kettle (2019) s1e2.mkv",
            episode("Kettle", Some(2019), 1, (2, 2), None),
        ),
        (
            "Kettle.2019.S01E02.mkv",
            episode("Kettle", Some(2019), 1, (2, 2), None),
        ),
    ]);
}

#[test]
fn a_file_may_hold_several_episodes() {
    check([
        (
            "Kettle S01E02 S02E03.mkv",
            episode("Kettle", None, 1, (2, 2), Some("S02E03")),
        ),
        (
            "Kettle S01E02-E03.mkv",
            episode("Kettle", None, 1, (2, 3), None),
        ),
        (
            "Kettle S01E02-03 - Tea.mkv",
            episode("Kettle", None, 1, (2, 3), Some("Tea")),
        ),
        (
            "Kettle S01E02E03E04v2.mkv",
            episode("Kettle", None, 1, (2, 4), None),
        ),
        (
            "Kettle S01E02-1080p.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle S01E01-S01E02.mkv",
            episode("Kettle", None, 1, (1, 2), None),
        ),
        (
            "Kettle.S01E01.S01E02.mkv",
            episode("Kettle", None, 1, (1, 2), None),
        ),
        (
            "Kettle S01E01.S01E02.S01E03 - Tea.mkv",
            episode("Kettle", None, 1, (1, 3), Some("Tea")),
        ),
        // Backwards is not a range.
        (
            "Kettle S01E05-E03.mkv",
            episode("Kettle", None, 1, (5, 5), None),
        ),
    ]);
}

#[test]
fn a_number_is_an_episode_in_the_folder_of_a_season() {
    check([
        (
            "tv/Kettle/Season 1/Kettle - 01.mkv",
            episode("Kettle", None, 1, (1, 1), None),
        ),
        (
            "Kettle/Saison 02/[Group] Kettle - 05v2 - Tea [1080p].mkv",
            episode("Kettle", None, 2, (5, 5), Some("Tea")),
        ),
        (
            "Kettle/Season 1/Kettle - 2019 - 03.mkv",
            episode("Kettle", None, 1, (3, 3), None),
        ),
        (
            "Season 1/Kettle - 04.mkv",
            episode("Kettle", None, 1, (4, 4), None),
        ),
        ("tv/Kettle - 04.mkv", Recognized::Unknown),
        ("Kettle/Season 1/Kettle - 1080p.mkv", Recognized::Unknown),
        ("Kettle/Season 1/Kettle - 10bit.mkv", Recognized::Unknown),
        ("Kettle/Season 1/Kettle - 5.1.mkv", Recognized::Unknown),
        ("Kettle/Season One/Kettle - 04.mkv", Recognized::Unknown),
        ("Kettle/Season/Kettle - 04.mkv", Recognized::Unknown),
    ]);
}

#[test]
fn the_specials_are_season_zero() {
    check([
        (
            "tv/Baker's Kettle/Specials/Baker's Kettle (2019) - S00E02 - Steam [1080p].mkv",
            episode("Baker's Kettle", None, 0, (2, 2), Some("Steam")),
        ),
        (
            "Kettle/Specials/Kettle - 02.mkv",
            episode("Kettle", None, 0, (2, 2), None),
        ),
        (
            "Kettle/Season 0/Kettle - 02.mkv",
            episode("Kettle", None, 0, (2, 2), None),
        ),
    ]);
}

#[test]
fn the_folder_of_a_series_names_it_whatever_its_files_say() {
    check([
        (
            "Kettle (2019)/Season 1/Ktl.S01E01.mkv",
            episode("Kettle", Some(2019), 1, (1, 1), None),
        ),
        // Not above a season, a folder says nothing.
        (
            "tv/Kettle S01E01.mkv",
            episode("Kettle", None, 1, (1, 1), None),
        ),
    ]);
}

#[test]
fn a_name_that_says_too_little_is_unknown() {
    check([
        ("", Recognized::Unknown),
        ("movies/Kettle.mkv", Recognized::Unknown),
        ("movies/1931.mkv", Recognized::Unknown),
        ("movies/1931 1080p.mkv", Recognized::Unknown),
        ("movies/(2002).mkv", Recognized::Unknown),
        ("movies/Kettle (2002.mkv", Recognized::Unknown),
        (
            "movies/Kettle 1080p x265 5.1 10bit.mkv",
            Recognized::Unknown,
        ),
        ("tv/S01E01.mkv", Recognized::Unknown),
        ("tv/KettleS01E01.mkv", Recognized::Unknown),
        ("tv/Kettle S01.mkv", Recognized::Unknown),
        // More than a number can hold.
        ("tv/Kettle S01E99999999999.mkv", Recognized::Unknown),
    ]);
}

#[test]
fn a_number_after_the_marker_is_not_always_another_episode() {
    check([
        (
            "Kettle S01E02-5.1.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle.S01E02-5.1.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle S01E01-24 Hours.mkv",
            episode("Kettle", None, 1, (1, 1), Some("24 Hours")),
        ),
        (
            "Kettle S01E02-264.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        // Marked, it may be as far as it likes.
        (
            "Kettle S01E01-E24.mkv",
            episode("Kettle", None, 1, (1, 24), None),
        ),
    ]);
}

#[test]
fn a_release_word_in_a_folder_is_part_of_its_title() {
    check([
        (
            "The Multi-Kettle (2024)/a.mkv",
            film("The Multi-Kettle", 2024),
        ),
        (
            "The Multi Kettle/Season 1/a S01E01.mkv",
            episode("The Multi Kettle", None, 1, (1, 1), None),
        ),
    ]);
}

#[test]
fn what_a_release_says_after_the_marker_is_not_a_title() {
    check([
        (
            "Kettle.S01E02.FRENCH.1080p.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle.S01E02.TRUEFRENCH.WEB.H264-GRP.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle.S01E02.VFF.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle.S01E02.PROPER-GRP.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle.S01E02-GRP.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle S01E02 5.1.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle.S01E02.5.1.mkv",
            episode("Kettle", None, 1, (2, 2), None),
        ),
        (
            "Kettle.S01E02.FRENCH.Tea.Time.5.1.mkv",
            episode("Kettle", None, 1, (2, 2), Some("Tea Time")),
        ),
        (
            "Kettle S01E02.Tea.Time.1080p.WEB.H264-GRP.mkv",
            episode("Kettle", None, 1, (2, 2), Some("Tea Time")),
        ),
        // In a title, the same words stay.
        (
            "The French Kettle S01E02 - The French Cup.mkv",
            episode("The French Kettle", None, 1, (2, 2), Some("The French Cup")),
        ),
        (
            "Kettle S01E02 - FRENCH CUP.mkv",
            episode("Kettle", None, 1, (2, 2), Some("FRENCH CUP")),
        ),
        (
            "Kettle S01E02 French Cup.mkv",
            episode("Kettle", None, 1, (2, 2), Some("French Cup")),
        ),
        (
            "Kettle S01E02 - Tea 2.0.mkv",
            episode("Kettle", None, 1, (2, 2), Some("Tea 2.0")),
        ),
    ]);
}

#[test]
fn of_several_numbers_the_episode_is_the_one_that_stands_alone() {
    check([
        (
            "Kettle/Season 1/01 - 24 Hours.mkv",
            episode("Kettle", None, 1, (1, 1), Some("24 Hours")),
        ),
        (
            "Kettle/Season 1/Kettle - 2 Cups - 03.mkv",
            episode("Kettle", None, 1, (3, 3), None),
        ),
        (
            "Kettle/Season 1/Kettle - 02 - 24 Hours.mkv",
            episode("Kettle", None, 1, (2, 2), Some("24 Hours")),
        ),
        (
            "Kettle/Season 1/Kettle - 02 Tea.mkv",
            episode("Kettle", None, 1, (2, 2), Some("Tea")),
        ),
        // A series may be named by a number.
        (
            "52 (2001)/Season 1/52 - 03.mkv",
            episode("52", Some(2001), 1, (3, 3), None),
        ),
        ("Season 1/52 - 03.mkv", episode("52", None, 1, (3, 3), None)),
        (
            "52 Cups/Season 1/52 - 05.mkv",
            episode("52 Cups", None, 1, (5, 5), None),
        ),
    ]);
}

#[test]
fn a_folder_with_a_year_names_the_series_its_files_do_not() {
    check([
        (
            "tv/Kettle (2019)/S01E01 - Tea.mkv",
            episode("Kettle", Some(2019), 1, (1, 1), Some("Tea")),
        ),
        (
            "tv/Kettle (2019)/Cup S01E01.mkv",
            episode("Cup", None, 1, (1, 1), None),
        ),
    ]);
}

#[test]
fn a_name_may_hold_any_character_or_byte() {
    check([
        ("Théière d’été (2002)/é.mkv", film("Théière d’été", 2002)),
        (
            "湯/Season 1/湯 - 01 - お茶.mkv",
            episode("湯", None, 1, (1, 1), Some("お茶")),
        ),
        (
            "éS01E01é S01E02É.mkv",
            episode("éS01E01é", None, 1, (2, 2), Some("É")),
        ),
    ]);
    let path = OsStr::from_bytes(b"Kettl\xe9 (2002).mkv");
    assert_eq!(recognize(Path::new(path)), film("Kettl\u{fffd}", 2002));
}
