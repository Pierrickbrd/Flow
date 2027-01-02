//! The home page, of everything or of one category: what to take up again, what was added last,
//! and the few works shown large above them.

use std::collections::HashMap;

use serde::Serialize;

use super::{
    Card, File, Resume, cards,
    grid::{self, Sort, Summary, Work},
    to_take_up,
};
use crate::{
    document::{Category, Document, Episode},
    markers::Key,
    names::{bare, folder},
};

/// The most a row holds.
const ROW: usize = 20;
const FEATURED: usize = 5;

#[derive(Debug, Serialize)]
pub struct Home {
    featured: Vec<Featured>,
    /// The last played first.
    resume: Vec<Started>,
    /// The newest first.
    recent: Vec<Summary>,
}

/// A work shown large, over its backdrop.
#[derive(Debug, Serialize)]
struct Featured {
    id: String,
    category: &'static str,
    title: String,
    year: Option<u32>,
    overview: String,
    backdrop: String,
    logo: Option<String>,
    resume: Option<Resume>,
}

impl Featured {
    /// None without a backdrop.
    fn of(work: &Work, cards: &[Card]) -> Option<Self> {
        let document = &work.document;
        Some(Self {
            id: work.id.clone(),
            category: work.category.as_str(),
            title: document.title.clone(),
            year: document.year,
            overview: document.overview.clone(),
            backdrop: document.backdrop.clone()?,
            logo: document.logo.clone(),
            resume: to_take_up(cards).and_then(Resume::of),
        })
    }
}

/// A video left part way.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    #[serde(flatten)]
    resume: Resume,
    /// None, as `category`, for a video that belongs to no work.
    work_id: Option<String>,
    category: Option<&'static str>,
    title: String,
    /// Relative to the media folder, only for a video that belongs to no work.
    folder: Option<String>,
    /// None also when it is not known.
    episode_title: Option<String>,
    image: Option<String>,
    /// In seconds.
    duration: f64,
    #[serde(skip)]
    updated_at: Option<i64>,
}

impl Started {
    /// None when nothing of this work is left part way.
    fn of(work: &Work, cards: &[Card]) -> Option<Self> {
        let card = to_take_up(cards)?;
        let duration = card.state.progress?.duration;
        let document = &work.document;
        let episode = listed(document, card);
        let still = episode.and_then(|its| its.still.as_ref());
        let image = still.or(document.backdrop.as_ref());
        Some(Self {
            resume: Resume::of(card)?,
            work_id: Some(work.id.clone()),
            category: Some(work.category.as_str()),
            title: document.title.clone(),
            folder: None,
            episode_title: (episode.map(|its| its.title.clone())).filter(|title| !title.is_empty()),
            image: image.or(document.poster.as_ref()).cloned(),
            duration,
            updated_at: card.state.updated_at,
        })
    }

    /// The same for a video that belongs to no work, whose end credits are never known.
    fn alone(file: &File) -> Option<Self> {
        let left = file.left.filter(|_| !file.is_seen(None))?;
        Some(Self {
            resume: Resume {
                video: file.id.clone(),
                season: None,
                episode: None,
                position: left.progress.position,
            },
            work_id: None,
            category: None,
            title: bare(&file.path),
            folder: Some(folder(&file.path)),
            episode_title: None,
            image: None,
            duration: left.progress.duration,
            updated_at: Some(left.updated_at),
        })
    }
}

/// What TMDB says of the episode of this card.
fn listed<'a>(document: &'a Document, card: &Card) -> Option<&'a Episode> {
    let (season, episode) = card.place?;
    let mut seasons = document.seasons.iter().filter(|its| its.number == season);
    seasons.find_map(|season| season.episodes.iter().find(|its| its.number == episode))
}

/// `works` are those of the category asked for, or all; `alone` are the videos that belong to
/// none; `credits` is where the end credits start, when known.
pub fn home(
    works: Vec<Work>,
    alone: &[File],
    credits: &HashMap<Key, f64>,
    asked: Option<Category>,
) -> Home {
    // Without a work a video has no category.
    let alone = if asked.is_none() { alone } else { &[] };
    let mut resume: Vec<Started> = alone.iter().filter_map(Started::alone).collect();
    let mut recent = Vec::new();
    let mut with_backdrop = HashMap::new();
    for work in works {
        let cards = cards(&work.id, &work.document, &work.files, credits);
        resume.extend(Started::of(&work, &cards));
        with_backdrop.extend(Featured::of(&work, &cards).map(|its| (its.id.clone(), its)));
        recent.push(Summary::of(work, &cards));
    }
    // Two may have been left in the same second: their order is the same each time.
    resume.sort_by(|a, b| (b.updated_at, &a.resume.video).cmp(&(a.updated_at, &b.resume.video)));
    resume.truncate(ROW);
    grid::sort(&mut recent, Sort::Added);
    recent.truncate(ROW);
    let first = resume.iter().filter_map(|its| its.work_id.as_ref());
    let featured = first
        .chain(recent.iter().map(|work| &work.id))
        // Taken out: none comes twice.
        .filter_map(|id| with_backdrop.remove(id))
        .take(FEATURED)
        .collect();
    Home {
        featured,
        resume,
        recent,
    }
}
