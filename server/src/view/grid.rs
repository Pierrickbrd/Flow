//! The works side by side: what a grid shows of each, which ones and in what order.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap},
};

use serde::{Deserialize, Serialize};

use super::{Card, File, cards};
use crate::{
    document::{Category, Document},
    markers::Key,
    matching::folded,
};

/// A work of which something is on the disk: `files`, never empty.
#[derive(Debug)]
pub struct Work {
    pub id: String,
    pub category: Category,
    pub document: Document,
    pub files: Vec<File>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sort {
    #[default]
    Title,
    /// The newest first, as `Year`.
    Added,
    Year,
}

/// The query of a grid: every work by title when it says nothing.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Asked {
    pub category: Option<Category>,
    pub genre: Option<String>,
    pub year: Option<u32>,
    pub unseen: bool,
    pub sort: Sort,
}

impl Asked {
    /// All that is asked but `unseen`, which takes the files.
    fn suits(&self, work: &Work) -> bool {
        let Document { genres, year, .. } = &work.document;
        self.category.is_none_or(|asked| work.category == asked)
            && self.year.is_none_or(|asked| *year == Some(asked))
            && (self.genre.as_ref()).is_none_or(|asked| genres.contains(asked))
    }
}

/// What is shown of a work among others.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub category: &'static str,
    pub title: String,
    pub original_title: String,
    pub original_language: String,
    pub year: Option<u32>,
    pub poster: Option<String>,
    pub genres: Vec<String>,
    /// Of a film, in minutes.
    pub runtime: Option<u32>,
    /// The date of its newest file, in seconds since 1970.
    pub added: i64,
    /// Whether all that is on the disk is.
    pub seen: bool,
    /// Of a series only.
    #[serde(flatten)]
    pub count: Option<Count>,
}

/// The episodes on the disk. The specials count only when there is nothing else.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Count {
    pub episodes: usize,
    pub seen_episodes: usize,
}

impl Count {
    fn of(cards: &[Card]) -> Self {
        let there = || cards.iter().filter(|card| card.state.video.is_some());
        let only_specials = there().all(Card::is_special);
        let counted = there().filter(|card| only_specials || !card.is_special());
        counted.fold(Self::default(), |count, card| Self {
            episodes: count.episodes + 1,
            seen_episodes: count.seen_episodes + usize::from(card.state.seen),
        })
    }
}

impl Summary {
    /// `cards` are those of this work.
    pub fn of(work: Work, cards: &[Card]) -> Self {
        let document = work.document;
        let count = Count::of(cards);
        // A film counts as one episode here, and does not say so.
        let is_film = cards.iter().all(|card| card.place.is_none());
        Self {
            id: work.id,
            category: work.category.as_str(),
            title: document.title,
            original_title: document.original_title,
            original_language: document.original_language,
            year: document.year,
            poster: document.poster,
            genres: document.genres,
            runtime: document.runtime,
            added: (work.files.iter().map(|file| file.modified).max()).unwrap_or_default(),
            seen: count.episodes > 0 && count.seen_episodes == count.episodes,
            count: (!is_film).then_some(count),
        }
    }
}

/// The works that suit what is asked, in the order asked.
/// `credits` is where the end credits start, when known.
pub fn grid(works: Vec<Work>, credits: &HashMap<Key, f64>, asked: &Asked) -> Vec<Summary> {
    let mut shown: Vec<Summary> = (works.into_iter())
        .filter(|work| asked.suits(work))
        .map(|work| {
            let cards = cards(&work.id, &work.document, &work.files, credits);
            Summary::of(work, &cards)
        })
        .filter(|work| !(asked.unseen && work.seen))
        .collect();
    sort(&mut shown, asked.sort);
    shown
}

/// Those that are equal in this order are by title.
pub(super) fn sort(works: &mut [Summary], order: Sort) {
    works.sort_by_cached_key(|work| (folded(&work.title), work.id.clone()));
    match order {
        Sort::Title => {}
        Sort::Added => works.sort_by_key(|work| Reverse(work.added)),
        Sort::Year => works.sort_by_key(|work| Reverse(work.year)),
    }
}

/// What a grid can be asked for.
#[derive(Debug, Serialize)]
pub struct Filters {
    /// By name.
    genres: Vec<String>,
    /// The newest first.
    years: BTreeSet<Reverse<u32>>,
}

pub fn filters(works: Vec<Work>) -> Filters {
    let years = works.iter().filter_map(|work| work.document.year);
    let years = years.map(Reverse).collect();
    let genres = works.into_iter().flat_map(|work| work.document.genres);
    let genres: BTreeSet<String> = genres.collect();
    let mut genres: Vec<String> = genres.into_iter().collect();
    genres.sort_by_cached_key(|genre| folded(genre));
    Filters { genres, years }
}
