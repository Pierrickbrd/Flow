//! What is kept of a work, as the API will give it, read from the answers of TMDB. Their
//! unknown fields are passed over, and what is missing is left empty.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    matching::{Candidate, Held, Kind},
    tmdb::is_image_name,
};

const CAST: usize = 20;
/// Each is a request: far more than any series has.
const SEASONS: usize = 200;
/// Of a whole series, and of one text: what is kept stays small whatever is answered.
const EPISODES: usize = 5000;
const TEXT: usize = 2000;
const GENRES: usize = 20;
const CREATORS: usize = 20;
const ANIMATION: u64 = 16;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Films,
    Series,
    Animes,
}

impl Category {
    /// Japanese animation is apart; the rest goes by its kind.
    pub fn of(kind: Kind, details: &Value) -> Self {
        let animation = list(details, "genres")
            .iter()
            .any(|genre| genre["id"].as_u64() == Some(ANIMATION));
        match kind {
            _ if animation && details["original_language"] == "ja" => Self::Animes,
            Kind::Movie => Self::Films,
            Kind::Show => Self::Series,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Films => "films",
            Self::Series => "series",
            Self::Animes => "animes",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Films, Self::Series, Self::Animes]
            .into_iter()
            .find(|category| category.as_str() == text)
    }
}

/// Images are names of TMDB, without their slash: `is_image_name` holds for each. A field
/// added later is left empty in what was kept before it, which stays readable: raise `VERSION`
/// of store/works.rs for it to be asked again.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct Document {
    pub title: String,
    pub original_title: String,
    pub original_language: String,
    pub year: Option<u32>,
    pub overview: String,
    pub genres: Vec<String>,
    pub cast: Vec<Role>,
    pub poster: Option<String>,
    pub backdrop: Option<String>,
    pub logo: Option<String>,
    pub imdb_id: Option<String>,
    /// Empty for a film, and then not written: the API gives its own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub seasons: Vec<Season>,
    /// Out of ten.
    pub rating: Option<f32>,
    /// Of a film, in minutes.
    pub runtime: Option<u32>,
    /// Of a series that is over.
    pub end_year: Option<u32>,
    /// Who created a series, who directed a film.
    pub creators: Vec<String>,
    /// As France rates it.
    pub certification: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Role {
    pub name: String,
    pub character: String,
    pub profile: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Season {
    /// 0 for the specials.
    pub number: u32,
    pub title: String,
    pub episodes: Vec<Episode>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Episode {
    pub number: u32,
    pub title: String,
    pub overview: String,
    pub still: Option<String>,
    /// In minutes.
    pub runtime: Option<u32>,
    /// `2002-01-31`.
    pub air_date: Option<String>,
}

impl Document {
    /// From the details of a film or of a series, its seasons still to be added. `None` for
    /// what has no title.
    pub fn of(details: &Value) -> Option<Self> {
        let title = either(details, "title", "name");
        if title.is_empty() {
            return None;
        }
        Some(Self {
            title,
            original_title: either(details, "original_title", "original_name"),
            original_language: text(details, "original_language"),
            year: year(details),
            overview: text(details, "overview"),
            genres: list(details, "genres")
                .iter()
                .map(|genre| text(genre, "name"))
                .filter(|name| !name.is_empty())
                .take(GENRES)
                .collect(),
            cast: list(&details["credits"], "cast")
                .iter()
                .filter(|role| !text(role, "name").is_empty())
                .take(CAST)
                .map(|role| Role {
                    name: text(role, "name"),
                    character: text(role, "character"),
                    profile: image(role, "profile_path"),
                })
                .collect(),
            poster: image(details, "poster_path"),
            backdrop: image(details, "backdrop_path"),
            logo: logo(details),
            imdb_id: Some(text(&details["external_ids"], "imdb_id")).filter(|id| !id.is_empty()),
            seasons: Vec::new(),
            rating: rating(details),
            runtime: number(details, "runtime").filter(|&minutes| minutes > 0),
            end_year: end_year(details),
            creators: creators(details),
            certification: certification(details),
        })
    }

    /// Every image it shows, with the width it is kept at.
    pub fn images(&self) -> impl Iterator<Item = (&'static str, &str)> {
        let own = [
            ("w500", &self.poster),
            ("w1280", &self.backdrop),
            ("w500", &self.logo),
        ];
        let cast = self.cast.iter().map(|role| ("w185", &role.profile));
        let episodes = self.seasons.iter().flat_map(|season| &season.episodes);
        let stills = episodes.map(|episode| ("w300", &episode.still));
        own.into_iter()
            .chain(cast)
            .chain(stills)
            .filter_map(|(size, name)| Some((size, name.as_deref()?)))
    }

    /// `answer` is what TMDB says of the season.
    pub fn add_season(&mut self, number_of_season: u32, title: String, answer: &Value) {
        let had: usize = self
            .seasons
            .iter()
            .map(|season| season.episodes.len())
            .sum();
        let episodes = list(answer, "episodes")
            .iter()
            .filter_map(|episode| {
                Some(Episode {
                    number: number(episode, "episode_number")?,
                    title: text(episode, "name"),
                    overview: text(episode, "overview"),
                    still: image(episode, "still_path"),
                    runtime: number(episode, "runtime"),
                    air_date: Some(text(episode, "air_date")).filter(|date| !date.is_empty()),
                })
            })
            .take(EPISODES - had)
            .collect();
        self.seasons.push(Season {
            number: number_of_season,
            title,
            episodes,
        });
    }
}

/// The seasons the details of a series announce: number and title.
pub fn season_list(details: &Value) -> Vec<(u32, String)> {
    list(details, "seasons")
        .iter()
        .filter_map(|season| Some((number(season, "season_number")?, text(season, "name"))))
        .take(SEASONS)
        .collect()
}

/// Whether a series has every season held, and as many episodes of it.
pub fn has_seasons(details: &Value, held: &Held) -> bool {
    held.iter().all(|(&season, &episode)| {
        list(details, "seasons").iter().any(|its| {
            number(its, "season_number") == Some(season)
                && number(its, "episode_count").is_some_and(|count| count >= episode)
        })
    })
}

/// The results of a search, of films or of series.
pub fn candidates(answer: &Value) -> Vec<Candidate> {
    list(answer, "results")
        .iter()
        .filter_map(|found| {
            Some(Candidate {
                id: found["id"].as_u64()?,
                title: either(found, "title", "name"),
                original_title: either(found, "original_title", "original_name"),
                year: year(found),
                overview: text(found, "overview"),
                poster: image(found, "poster_path"),
            })
        })
        .collect()
}

/// How many pages the results of a search fill.
pub fn pages(answer: &Value) -> u64 {
    answer["total_pages"].as_u64().unwrap_or(1)
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn text(value: &Value, key: &str) -> String {
    let text = value[key].as_str().unwrap_or_default();
    text.chars().take(TEXT).collect()
}

/// A film and a series do not name their fields alike.
fn either(value: &Value, film: &str, series: &str) -> String {
    let found = text(value, film);
    if found.is_empty() {
        text(value, series)
    } else {
        found
    }
}

fn number(value: &Value, key: &str) -> Option<u32> {
    value[key].as_u64()?.try_into().ok()
}

fn year(value: &Value) -> Option<u32> {
    year_of(&either(value, "release_date", "first_air_date"))
}

fn year_of(date: &str) -> Option<u32> {
    date.get(..4)?.parse().ok()
}

/// TMDB answers 0 for what nobody voted on.
fn rating(details: &Value) -> Option<f32> {
    details["vote_count"].as_u64().filter(|&votes| votes > 0)?;
    let average = details["vote_average"].as_f64()? as f32;
    (0.0..=10.0).contains(&average).then_some(average)
}

fn end_year(details: &Value) -> Option<u32> {
    let over = matches!(details["status"].as_str(), Some("Ended" | "Canceled"));
    year_of(&text(details, "last_air_date")).filter(|_| over)
}

/// A film has a `title` where a series has a `name`, and its directors among its crew.
fn creators(details: &Value) -> Vec<String> {
    let film = details["title"].is_string();
    let directors = list(&details["credits"], "crew")
        .iter()
        .filter(|member| film && member["job"] == "Director");
    list(details, "created_by")
        .iter()
        .chain(directors)
        .map(|person| text(person, "name"))
        .filter(|name| !name.is_empty())
        .take(CREATORS)
        .collect()
}

/// For its release in cinemas, of those TMDB numbers.
const CINEMA: u64 = 3;

/// A film is rated at each of its releases, that in cinemas coming first; a series once.
fn certification(details: &Value) -> Option<String> {
    let french = |key: &str| {
        list(&details[key], "results")
            .iter()
            .filter(|country| country["iso_3166_1"] == "FR")
    };
    let film = french("release_dates")
        .flat_map(|country| list(country, "release_dates"))
        .map(|release| (release["type"] != CINEMA, text(release, "certification")));
    let series = french("content_ratings").map(|country| (false, text(country, "rating")));
    film.chain(series)
        .filter(|(_, rated)| !rated.is_empty())
        .min_by_key(|(elsewhere, _)| *elsewhere)
        .map(|(_, rated)| rated)
}

fn image(value: &Value, key: &str) -> Option<String> {
    let name = value[key].as_str()?;
    let name = name.strip_prefix('/').unwrap_or(name);
    is_image_name(name).then(|| name.to_owned())
}

/// A PNG logo, French before English before one without words.
fn logo(details: &Value) -> Option<String> {
    let rank = |logo: &Value| match logo["iso_639_1"].as_str() {
        Some("fr") => 0,
        Some("en") => 1,
        None => 2,
        Some(_) => 3,
    };
    list(&details["images"], "logos")
        .iter()
        .filter_map(|logo| Some((rank(logo), image(logo, "file_path")?)))
        .filter(|(_, name)| name.ends_with(".png"))
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, name)| name)
}
