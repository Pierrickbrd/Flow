//! What the screens show of the works, from what is kept and what is on the disk: the rules,
//! apart from what is asked and read.

pub mod grid;
pub mod home;

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
};

use serde::Serialize;

use crate::{
    document::{self, Category, Document},
    markers::{Key, Progress, key_of},
    matching::{Kind, parse_work},
    names::Recognized,
};

/// The most episodes one file adds to those TMDB lists: its name may claim any number.
const MADE_UP: u32 = 100;

/// A video that is there.
#[derive(Clone, Debug)]
pub struct File {
    pub id: String,
    /// Relative to the media folder.
    pub path: PathBuf,
    /// What `path` was recognised as: read once, for a grid asks it of thousands.
    pub what: Recognized,
    /// The date of the file, in seconds since 1970.
    pub modified: i64,
    pub left: Option<Left>,
}

impl File {
    /// `credits` is where its end credits start: never known without a work.
    pub fn is_seen(&self, credits: Option<f64>) -> bool {
        (self.left).is_some_and(|left| left.progress.is_seen(credits))
    }
}

/// Where a video was left, seen or not.
#[derive(Clone, Copy, Debug)]
pub struct Left {
    pub progress: Progress,
    /// In seconds since 1970.
    pub updated_at: i64,
}

/// What there is to play of a film or of an episode, and how far it was watched.
#[derive(Clone, Debug, Default, Serialize)]
pub struct State {
    /// None when it is not on the disk.
    pub video: Option<String>,
    /// The other files there are of it, by path.
    #[serde(rename = "otherVideos", skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
    /// Where to take it up again: None once seen.
    pub progress: Option<Progress>,
    pub seen: bool,
    /// When it was last played.
    #[serde(skip)]
    pub updated_at: Option<i64>,
}

impl State {
    /// Of the first of `files`, those of one card; nothing when there is none.
    fn of<'a>(
        mut files: impl Iterator<Item = &'a File>,
        work: &str,
        credits: &HashMap<Key, f64>,
    ) -> Self {
        let Some(file) = files.next() else {
            return Self::default();
        };
        let mut others: Vec<&File> = files.collect();
        others.sort_by_key(|file| &file.path);
        // Asked only of what was started: of thousands, few were.
        let end = || credits.get(&key_of(&file.what, work)?).copied();
        let seen = file.left.is_some() && file.is_seen(end());
        Self {
            video: Some(file.id.clone()),
            others: others.into_iter().map(|file| file.id.clone()).collect(),
            progress: file.left.map(|left| left.progress).filter(|_| !seen),
            seen,
            updated_at: file.left.map(|left| left.updated_at),
        }
    }
}

/// A season and an episode, in the order they are watched.
type Place = (u32, u32);

/// A film, or an episode: TMDB lists it, or it is on the disk, or both.
#[derive(Clone, Debug)]
pub struct Card {
    /// None for a film.
    pub place: Option<Place>,
    pub state: State,
}

impl Card {
    fn is_special(&self) -> bool {
        matches!(self.place, Some((0, _)))
    }
}

/// The one card of a film, or those of a series in order, each episode once. `files` are those
/// of this work; `credits` is where the end credits start, when known.
pub fn cards(
    work: &str,
    document: &Document,
    files: &[File],
    credits: &HashMap<Key, f64>,
) -> Vec<Card> {
    let mut files: Vec<&File> = files.iter().collect();
    // Of several files for one card the last played is taken, else the first by path.
    files.sort_by_key(|file| (Reverse(file.left.map(|left| left.updated_at)), &file.path));
    if matches!(parse_work(work), Some((Kind::Movie, _))) {
        let state = State::of(files.into_iter(), work, credits);
        return vec![Card { place: None, state }];
    }
    let held = by_season(&files);
    let listed = (document.seasons.iter()).flat_map(|season| {
        season
            .episodes
            .iter()
            .map(|its| (season.number, its.number))
    });
    // Numbered otherwise than by TMDB, or not there yet: nothing on the disk is left out.
    let made_up = held.iter().flat_map(|(&season, files)| {
        files.iter().flat_map(move |&(first, last, _)| {
            (first..=last.min(first.saturating_add(MADE_UP - 1))).map(move |its| (season, its))
        })
    });
    let places: BTreeSet<Place> = listed.chain(made_up).collect();
    let card = |(season, episode): Place| {
        let files = held.get(&season).into_iter().flatten();
        let its = files.filter(|(first, last, _)| (*first..=*last).contains(&episode));
        Card {
            place: Some((season, episode)),
            state: State::of(its.map(|(.., file)| *file), work, credits),
        }
    };
    places.into_iter().map(card).collect()
}

/// The files of each season in the same order, with the first and the last episode of each: a
/// name may claim any number of them, so they are never counted out.
fn by_season<'a>(files: &[&'a File]) -> HashMap<u32, Vec<(u32, u32, &'a File)>> {
    let mut seasons: HashMap<u32, Vec<_>> = HashMap::new();
    for file in files {
        if let Recognized::Episode {
            season,
            first,
            last,
            ..
        } = file.what
        {
            seasons
                .entry(season)
                .or_default()
                .push((first, last, *file));
        }
    }
    seasons
}

/// The card to go on with, by what was played last: left part way, it is taken up; seen to its
/// end, the one after it follows. With neither, the first. A special is taken up again, but
/// never proposed, and watching one says nothing of what follows.
pub fn to_take_up(cards: &[Card]) -> Option<&Card> {
    let there = || cards.iter().filter(|card| card.state.video.is_some());
    let regular = || there().filter(|card| !card.is_special());
    let started = there()
        .filter(|card| card.state.progress.is_some())
        // A file of several episodes is taken up under the first.
        .max_by_key(|card| (card.state.updated_at, Reverse(card.place)));
    let last_seen = last_seen(cards);
    let seen_at = last_seen.and_then(|card| card.state.updated_at);
    let next = || {
        let after = last_seen?.place;
        regular()
            .filter(|card| card.place > after)
            .min_by_key(|card| card.place)
    };
    started
        .filter(|card| card.state.updated_at >= seen_at)
        // Left before another was watched to its end: it waits only for one not seen yet.
        .or_else(|| next().filter(|card| !card.state.seen))
        .or(started)
        .or_else(next)
        .or_else(|| regular().min_by_key(|card| card.place))
}

/// The episode seen to its end last: what follows is reckoned from it. Never a special.
fn last_seen(cards: &[Card]) -> Option<&Card> {
    (cards.iter())
        .filter(|card| card.state.video.is_some() && !card.is_special() && card.state.seen)
        .max_by_key(|card| (card.state.updated_at, card.place))
}

/// The card to go on with when it is the episode that follows one watched, with when that one
/// was: an episode left part way before then does not stand in its way. Never of a film.
pub fn to_follow(cards: &[Card]) -> Option<(&Card, Option<i64>)> {
    let card = to_take_up(cards)?;
    let last = last_seen(cards)?;
    let new = !card.state.seen && card.state.progress.is_none();
    (new && card.place > last.place).then_some((card, last.state.updated_at))
}

/// What the button of a title page plays.
#[derive(Debug, PartialEq, Serialize)]
pub struct Resume {
    pub video: String,
    /// None, as `episode`, for a film.
    pub season: Option<u32>,
    pub episode: Option<u32>,
    /// In seconds, 0 to play from the start.
    pub position: f64,
}

impl Resume {
    /// None when it is not on the disk.
    pub fn of(card: &Card) -> Option<Self> {
        let (season, episode) = card.place.unzip();
        Some(Self {
            video: card.state.video.clone()?,
            season,
            episode,
            position: card.state.progress.map_or(0.0, |left| left.position),
        })
    }
}

/// A work whole.
#[derive(Debug, Serialize)]
pub struct Page {
    id: String,
    category: &'static str,
    /// Without its seasons, which are given below.
    #[serde(flatten)]
    document: Document,
    seasons: Vec<Season>,
    /// Of a film only.
    #[serde(flatten)]
    film: Option<State>,
    resume: Option<Resume>,
    /// The season to show first, by number: None for a film, or without any season.
    #[serde(rename = "openSeason")]
    open_season: Option<u32>,
}

#[derive(Debug, Default, Serialize)]
struct Season {
    number: u32,
    title: String,
    /// Whether one of its episodes, at least, is.
    #[serde(rename = "onDisk")]
    on_disk: bool,
    #[serde(rename = "seenEpisodes")]
    seen_episodes: usize,
    episodes: Vec<Episode>,
}

/// That of the episode to go on with; else the first with something to play; else the first
/// that is not the specials.
fn open_season(seasons: &BTreeMap<u32, Season>, resume: Option<&Resume>) -> Option<u32> {
    (resume.and_then(|resume| resume.season))
        .or_else(|| (seasons.values().find(|season| season.on_disk)).map(|season| season.number))
        .or_else(|| seasons.keys().copied().find(|&number| number > 0))
        .or_else(|| seasons.keys().next().copied())
}

#[derive(Debug, Serialize)]
struct Episode {
    #[serde(flatten)]
    episode: document::Episode,
    #[serde(flatten)]
    state: State,
}

/// `files` and `credits` as for [`cards`].
pub fn page(
    id: String,
    category: Category,
    mut document: Document,
    files: &[File],
    credits: &HashMap<Key, f64>,
) -> Page {
    let cards = cards(&id, &document, files, credits);
    let resume = to_take_up(&cards).and_then(Resume::of);
    let mut listed = HashMap::new();
    let mut seasons: BTreeMap<u32, Season> = BTreeMap::new();
    for document::Season {
        number,
        title,
        episodes,
    } in std::mem::take(&mut document.seasons)
    {
        listed.extend(episodes.into_iter().map(|its| ((number, its.number), its)));
        seasons.entry(number).or_default().title = title;
    }
    let mut film = None;
    for Card { place, state } in cards {
        let Some((season, number)) = place else {
            film = Some(state);
            continue;
        };
        let episode = listed.remove(&(season, number));
        let episode = episode.unwrap_or_else(|| document::Episode {
            number,
            ..document::Episode::default()
        });
        let season = seasons.entry(season).or_default();
        season.on_disk |= state.video.is_some();
        season.seen_episodes += usize::from(state.seen);
        season.episodes.push(Episode { episode, state });
    }
    for (number, season) in &mut seasons {
        season.number = *number;
    }
    Page {
        id,
        category: category.as_str(),
        document,
        open_season: open_season(&seasons, resume.as_ref()),
        seasons: seasons.into_values().collect(),
        film,
        resume,
    }
}
