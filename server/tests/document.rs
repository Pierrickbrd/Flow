use flow_server::{
    document::{Category, Document, Episode, Role, candidates, pages, season_list},
    matching::{Candidate, Kind},
};
use serde_json::{Value, json};

#[test]
fn the_category_is_anime_only_for_japanese_animation() {
    let details = |genre: u32, language: &str| json!({"genres": [{"id": genre}], "original_language": language});

    for (kind, genre, language, category) in [
        (Kind::Movie, 16, "ja", Category::Animes),
        (Kind::Show, 16, "ja", Category::Animes),
        (Kind::Movie, 16, "en", Category::Films),
        (Kind::Show, 16, "fr", Category::Series),
        (Kind::Movie, 18, "ja", Category::Films),
        (Kind::Show, 18, "ja", Category::Series),
    ] {
        assert_eq!(Category::of(kind, &details(genre, language)), category);
    }
    assert_eq!(Category::of(Kind::Show, &json!({})), Category::Series);
    for category in [Category::Films, Category::Series, Category::Animes] {
        assert_eq!(Category::parse(category.as_str()), Some(category));
    }
    assert_eq!(Category::parse("other"), None);
}

#[test]
fn a_movie_keeps_what_the_api_gives_and_nothing_else() {
    let cast: Vec<Value> = (0..25)
        .map(|n| json!({"name": format!("Actor {n}"), "character": "Someone", "profile_path": "/face.jpg"}))
        .collect();
    let details = json!({
        "title": "Marée basse",
        "original_title": "Low Tide",
        "original_language": "en",
        "release_date": "2001-03-04",
        "overview": "A tide.",
        "genres": [{"id": 18, "name": "Drame"}, {"id": 1}],
        "poster_path": "/poster.jpg",
        "backdrop_path": "/../escape.jpg",
        "external_ids": {"imdb_id": "tt0000001"},
        "credits": {"cast": cast},
        "images": {"logos": [
            {"iso_639_1": "ja", "file_path": "/japanese.png"},
            {"iso_639_1": null, "file_path": "/none.png"},
            {"iso_639_1": "en", "file_path": "/english.png"},
            {"iso_639_1": "fr", "file_path": "/french.svg"},
            {"iso_639_1": "fr", "file_path": "/french.png"},
        ]},
        "a field nobody knows": true,
    });

    let document = Document::of(&details).unwrap();

    assert_eq!(document.title, "Marée basse");
    assert_eq!(document.original_title, "Low Tide");
    assert_eq!(document.original_language, "en");
    assert_eq!(document.year, Some(2001));
    assert_eq!(document.overview, "A tide.");
    assert_eq!(document.genres, ["Drame"]);
    assert_eq!(document.poster.as_deref(), Some("poster.jpg"));
    assert_eq!(document.backdrop, None);
    assert_eq!(document.logo.as_deref(), Some("french.png"));
    assert_eq!(document.imdb_id.as_deref(), Some("tt0000001"));
    assert_eq!(document.cast.len(), 20);
    assert_eq!(
        document.cast[0],
        Role {
            name: "Actor 0".into(),
            character: "Someone".into(),
            profile: Some("face.jpg".into()),
        }
    );
    assert!(document.seasons.is_empty());
}

#[test]
fn a_show_and_its_seasons_are_read_and_what_is_missing_is_empty() {
    let details = json!({
        "name": "Salt Road",
        "original_name": "Salt Road",
        "first_air_date": "",
        "seasons": [{"season_number": 0, "name": "Specials"}, {"season_number": 1}, {"name": "no number"}],
    });

    let document = Document::of(&details).unwrap();
    assert_eq!(document.title, "Salt Road");
    assert_eq!(document.year, None);
    assert_eq!(document.logo, None);
    assert_eq!(
        season_list(&details),
        [(0, "Specials".to_owned()), (1, String::new())]
    );

    let season = json!({"episodes": [
        {"episode_number": 1, "name": "Pilot", "overview": "Start.", "still_path": "/still.jpg",
         "runtime": 42, "air_date": "2002-01-01"},
        {"episode_number": 2, "runtime": null, "air_date": ""},
        {"name": "no number"},
    ]});
    let mut document = document;
    document.add_season(1, "One".into(), &season);

    let season = &document.seasons[0];
    assert_eq!((season.number, season.title.as_str()), (1, "One"));
    assert_eq!(
        season.episodes,
        [
            Episode {
                number: 1,
                title: "Pilot".into(),
                overview: "Start.".into(),
                still: Some("still.jpg".into()),
                runtime: Some(42),
                air_date: Some("2002-01-01".into()),
            },
            Episode {
                number: 2,
                ..Episode::default()
            },
        ]
    );
}

#[test]
fn a_document_without_a_title_is_none() {
    for unusable in [json!({}), json!(null), json!([1]), json!({"title": ""})] {
        assert!(Document::of(&unusable).is_none(), "{unusable}");
    }
}

#[test]
fn the_results_of_a_search_are_read_leaving_out_those_without_a_number() {
    let answer = json!({"results": [
        {"id": 1, "title": "A", "original_title": "B", "release_date": "1999-01-01",
         "overview": "Salt.", "poster_path": "/a.jpg"},
        {"id": 2, "poster_path": "/../a.jpg", "name": "C", "original_name": "D", "first_air_date": "x"},
        {"title": "no number"},
    ]});

    assert_eq!(
        candidates(&answer),
        [
            Candidate {
                id: 1,
                title: "A".into(),
                original_title: "B".into(),
                year: Some(1999),
                overview: "Salt.".into(),
                poster: Some("a.jpg".into()),
            },
            Candidate {
                id: 2,
                title: "C".into(),
                original_title: "D".into(),
                year: None,
                ..Candidate::default()
            },
        ]
    );
    assert!(candidates(&json!("nonsense")).is_empty());
}

#[test]
fn what_is_kept_stays_small_whatever_is_answered() {
    let long = "é".repeat(3000);
    let genres: Vec<Value> = (0..30).map(|_| json!({"name": "Genre"})).collect();
    let mut document =
        Document::of(&json!({"name": "A", "overview": long, "genres": genres})).unwrap();
    let episodes: Vec<Value> = (0..3000).map(|n| json!({"episode_number": n})).collect();
    for number in 1..=3 {
        document.add_season(number, String::new(), &json!({"episodes": episodes}));
    }

    assert_eq!(document.overview.chars().count(), 2000);
    assert_eq!(document.genres.len(), 20);
    let kept: Vec<usize> = document.seasons.iter().map(|s| s.episodes.len()).collect();
    assert_eq!(kept, [3000, 2000, 0]);
    assert_eq!(pages(&json!({"total_pages": 3})), 3);
    assert_eq!(pages(&json!({})), 1);
}

#[test]
fn each_image_is_asked_at_its_own_size() {
    let mut document = Document::of(&json!({
        "name": "Salt Road", "poster_path": "/poster.jpg", "backdrop_path": "/back.jpg",
        "images": {"logos": [{"file_path": "/logo.png"}]},
        "credits": {"cast": [{"name": "Ana", "profile_path": "/ana.jpg"}, {"name": "Bo"}]},
    }))
    .unwrap();
    let season = json!({"episodes": [{"episode_number": 1, "still_path": "/still.jpg"}]});
    document.add_season(1, String::new(), &season);

    assert_eq!(
        document.images().collect::<Vec<_>>(),
        [
            ("w500", "poster.jpg"),
            ("w1280", "back.jpg"),
            ("w500", "logo.png"),
            ("w185", "ana.jpg"),
            ("w300", "still.jpg"),
        ]
    );
}

#[test]
fn what_was_kept_before_a_field_was_added_is_still_read() {
    let kept = r#"{"title": "A", "cast": [{}], "seasons": [{"episodes": [{}]}]}"#;

    let document: Document = serde_json::from_str(kept).unwrap();

    assert_eq!((document.title.as_str(), document.poster), ("A", None));
}

#[test]
fn a_film_keeps_its_rating_runtime_directors_and_french_certification() {
    let film = Document::of(&json!({
        "title": "Marée basse", "vote_average": 7.5, "vote_count": 12, "runtime": 97,
        "status": "Released",
        "created_by": [],
        "credits": {"crew": [
            {"job": "Director", "name": "Ana"},
            {"job": "Writer", "name": "Bo"},
            {"job": "Director", "name": ""},
            {"job": "Director", "name": "Cy"},
        ]},
        "release_dates": {"results": [
            {"iso_3166_1": "US", "release_dates": [{"certification": "R"}]},
            {"iso_3166_1": "FR", "release_dates": [
                {"certification": "", "type": 3}, {"certification": "16", "type": 4},
                {"certification": "12", "type": 3}, {"certification": "10", "type": 3},
            ]},
        ]},
    }))
    .unwrap();

    assert_eq!(film.rating, Some(7.5));
    assert_eq!(film.runtime, Some(97));
    assert_eq!(film.end_year, None);
    assert_eq!(film.creators, ["Ana", "Cy"]);
    assert_eq!(film.certification.as_deref(), Some("12"));
}

#[test]
fn a_film_rated_in_france_but_not_for_the_cinema_keeps_the_first_it_has() {
    let film = Document::of(&json!({
        "title": "A",
        "release_dates": {"results": [{"iso_3166_1": "FR", "release_dates": [
            {"certification": "", "type": 3}, {"certification": "16", "type": 4},
            {"certification": "12"},
        ]}]},
    }));

    assert_eq!(film.unwrap().certification.as_deref(), Some("16"));
}

#[test]
fn a_series_keeps_its_creators_its_certification_and_the_year_it_ended() {
    let series = |status: &str| {
        Document::of(&json!({
            "name": "Salt Road", "status": status, "last_air_date": "2009-05-01",
            "created_by": [{"name": "Ana"}, {"id": 1}],
            "credits": {"crew": [{"job": "Director", "name": "Bo"}]},
            "content_ratings": {"results": [
                {"iso_3166_1": "US", "rating": "TV-14"},
                {"iso_3166_1": "FR", "rating": "16"},
            ]},
        }))
        .unwrap()
    };

    for status in ["Ended", "Canceled"] {
        assert_eq!(series(status).end_year, Some(2009));
    }
    let running = series("Returning Series");
    assert_eq!(running.end_year, None);
    assert_eq!(running.creators, ["Ana"]);
    assert_eq!(running.certification.as_deref(), Some("16"));
    assert_eq!(running.runtime, None);
}

#[test]
fn what_is_unknown_or_of_another_type_is_passed_over() {
    for details in [
        json!({"title": "A"}),
        json!({"title": "A", "vote_average": 0.0, "vote_count": 0, "runtime": 0}),
        json!({"title": "A", "vote_average": 5.0}),
        json!({"title": "A", "vote_average": 11.0, "vote_count": 1, "runtime": -1,
               "status": "Ended", "last_air_date": "soon"}),
        json!({"title": "A", "vote_average": "7", "vote_count": "3", "runtime": "90",
               "status": 1, "created_by": "Ana", "credits": {"crew": {}},
               "release_dates": {"results": [{"iso_3166_1": "FR", "release_dates": 12}]},
               "content_ratings": []}),
    ] {
        let film = Document::of(&details).unwrap();

        assert_eq!(
            (film.rating, film.runtime, film.end_year),
            (None, None, None)
        );
        assert_eq!(
            (film.creators.len(), film.certification),
            (0, None),
            "{details}"
        );
    }
}

#[test]
fn no_more_than_twenty_creators_are_kept() {
    let created_by: Vec<Value> = (0..25).map(|n| json!({"name": format!("{n}")})).collect();

    let series = Document::of(&json!({"name": "Salt Road", "created_by": created_by})).unwrap();

    assert_eq!(series.creators.len(), 20);
}

#[test]
fn the_overview_of_a_result_is_bounded() {
    let answer = json!({"results": [{"id": 1, "overview": "é".repeat(5000)}]});

    assert_eq!(candidates(&answer)[0].overview, "é".repeat(2000));
}
