//! Which work of TMDB a name is, and when to ask again: no request and no database here.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use unicode_normalization::UnicodeNormalization;

use crate::names::{self, Recognized};

const DAY: i64 = 24 * 3600;
/// A name that found nothing is searched again after this long.
const RETRY: i64 = 7 * DAY;
/// TMDB lets its answers be kept six months: fetched again before, dropped after.
const STALE: i64 = 150 * DAY;
const EXPIRED: i64 = 180 * DAY;
/// A date this far ahead is the clock's own drift; further, the clock has been set back.
const SKEW: i64 = DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Movie,
    Show,
}

impl Kind {
    /// As TMDB's addresses name it, and the database.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Show => "tv",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Movie, Self::Show]
            .into_iter()
            .find(|kind| kind.as_str() == text)
    }
}

/// What a match holds for: a film, or every episode of a series.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Name {
    pub kind: Kind,
    pub title: String,
    pub year: Option<u32>,
    /// The identifier written in the name: two homonyms told apart by it are two names.
    pub tmdb: Option<u64>,
}

impl Name {
    /// The title alone, as a file without an identifier gives it.
    pub fn untagged(&self) -> Self {
        Self {
            tmdb: None,
            ..self.clone()
        }
    }

    /// No other identifier, nor the lack of one, is found under this title and year.
    pub fn is_alone<'a>(&self, names: impl IntoIterator<Item = &'a Name>) -> bool {
        !names.into_iter().any(|other| {
            (other.kind, &other.title, other.year) == (self.kind, &self.title, self.year)
                && other.tmdb != self.tmdb
        })
    }
}

/// What a path is searched under.
pub fn name_of(path: &Path) -> Option<Name> {
    name_as(path, &names::recognize(path))
}

/// The same for a path already recognised, as `what`.
pub fn name_as(path: &Path, what: &Recognized) -> Option<Name> {
    let (kind, title, year) = match what {
        Recognized::Film { title, year } => (Kind::Movie, title, Some(*year)),
        Recognized::Episode { series, year, .. } => (Kind::Show, series, *year),
        Recognized::Unknown => return None,
    };
    Some(Name {
        kind,
        title: title.clone(),
        year,
        tmdb: names::tmdb_id(path),
    })
}

/// The name of each path, in the same order, as `tagged` gives them.
pub fn names_of<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<Option<Name>> {
    tagged(paths.into_iter().map(name_of))
}

/// An episode without an identifier takes the one its series has elsewhere, unless there are
/// several: otherwise one series would be two.
fn tagged(names: impl IntoIterator<Item = Option<Name>>) -> Vec<Option<Name>> {
    let mut names: Vec<_> = names.into_iter().collect();
    let mut numbered: BTreeMap<(String, Option<u32>), BTreeSet<u64>> = BTreeMap::new();
    for name in names.iter().flatten() {
        if let (Kind::Show, Some(id)) = (name.kind, name.tmdb) {
            let series = (name.title.clone(), name.year);
            numbered.entry(series).or_default().insert(id);
        }
    }
    for name in names.iter_mut().flatten() {
        if name.kind == Kind::Show
            && name.tmdb.is_none()
            && let Some(ids) = numbered.get(&(name.title.clone(), name.year))
            && ids.len() == 1
        {
            name.tmdb = ids.first().copied();
        }
    }
    names
}

/// The `name_of` each path, given as `names_of` does; but a title that is one work alone takes
/// the correction made by hand on it, whatever identifier a file holds: a file renamed with or
/// without its tag keeps it.
/// Not so once another file has held the title: `corrected` then leaves it out.
pub fn settled_names(
    names: impl IntoIterator<Item = Option<Name>>,
    corrected: &BTreeSet<Name>,
) -> Vec<Option<Name>> {
    let mut names = tagged(names);
    let concerned = |name: &&Name| corrected.contains(&name.untagged());
    let concerned: BTreeSet<Name> = (names.iter().flatten().filter(concerned).cloned()).collect();
    for name in names.iter_mut().flatten() {
        if name.tmdb.is_some() && concerned.contains(name) && name.is_alone(&concerned) {
            name.tmdb = None;
        }
    }
    names
}

/// The highest episode the files of a series hold of each of its seasons, specials apart.
pub type Held = BTreeMap<u32, u32>;

/// Each name, with what the files of that name hold: `names` is that of `paths`, in order.
pub fn held_by_name(paths: &[PathBuf], names: Vec<Option<Name>>) -> BTreeMap<Name, Held> {
    let mut held: BTreeMap<Name, Held> = BTreeMap::new();
    for (path, name) in paths.iter().zip(names) {
        let Some(name) = name else { continue };
        let seasons = held.entry(name).or_default();
        if let Recognized::Episode { season, last, .. } = names::recognize(path)
            && season > 0
        {
            let highest = seasons.entry(season).or_default();
            *highest = last.max(*highest);
        }
    }
    held
}

/// Whether this is the identifier of a work of this kind, written as `work_id` writes it.
pub fn is_work_of(kind: Kind, work: &str) -> bool {
    parse_work(work).is_some_and(|(its, id)| its == kind && work == work_id(its, id))
}

/// `movie-12` or `tv-12`.
pub fn work_id(kind: Kind, id: u64) -> String {
    format!("{}-{id}", kind.as_str())
}

pub fn parse_work(work: &str) -> Option<(Kind, u64)> {
    let (kind, id) = work.split_once('-')?;
    Some((Kind::parse(kind)?, id.parse().ok()?))
}

/// One result of a search.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    pub id: u64,
    pub title: String,
    pub original_title: String,
    pub year: Option<u32>,
    pub overview: String,
    pub poster: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    One(u64),
    /// Several could be it: these.
    Doubt(Vec<u64>),
    Nothing,
}

/// The candidate of this title, or original title, and of this year, or else one year off.
pub fn choose(title: &str, year: Option<u32>, candidates: &[Candidate]) -> Choice {
    let title = folded(title);
    if title.is_empty() {
        return Choice::Nothing;
    }
    let mut found: Vec<&Candidate> = candidates
        .iter()
        .filter(|found| folded(&found.title) == title || folded(&found.original_title) == title)
        .collect();
    if let Some(year) = year {
        found.retain(|found| found.year.is_some_and(|its| its.abs_diff(year) <= 1));
        if found.iter().any(|found| found.year == Some(year)) {
            found.retain(|found| found.year == Some(year));
        }
    }
    let mut ids: Vec<u64> = found.iter().map(|found| found.id).collect();
    ids.sort_unstable();
    ids.dedup();
    match ids[..] {
        [] => Choice::Nothing,
        [id] => Choice::One(id),
        _ => Choice::Doubt(ids),
    }
}

/// The letters and digits, without case or accents: "Greys" is "Grey's". Only the accents of
/// U+0300 to U+036F: the other marks, those of Japanese among them, change the word.
pub(crate) fn folded(title: &str) -> String {
    title
        .nfd()
        .filter(|&letter| {
            let kana_mark = ('\u{3099}'..='\u{309a}').contains(&letter);
            let accent = ('\u{300}'..='\u{36f}').contains(&letter);
            !accent && (letter.is_alphanumeric() || kana_mark)
        })
        .flat_map(char::to_lowercase)
        .collect()
}

/// What was found for a name.
#[derive(Debug, PartialEq, Eq)]
pub struct Match {
    /// None: nothing was found or, by hand, there is nothing to find.
    pub work: Option<String>,
    pub manual: bool,
    /// The last time nothing came of asking, 0 otherwise.
    pub tried_at: i64,
}

/// What there is to do for a name.
#[derive(Debug, PartialEq, Eq)]
pub enum Step<'a> {
    Leave,
    Search,
    /// Fetch this work, unless it is kept and fresh.
    Have(&'a str),
}

/// A name that gave nothing waits; a correction by hand is never searched over.
pub fn next_step(existing: Option<&Match>, now: i64) -> Step<'_> {
    let Some(found) = existing else {
        return Step::Search;
    };
    if within(now - found.tried_at, RETRY) {
        return Step::Leave;
    }
    match &found.work {
        Some(work) => Step::Have(work),
        None if found.manual => Step::Leave,
        None => Step::Search,
    }
}

/// A date from too far ahead is no age at all: it is as old as can be.
fn within(age: i64, limit: i64) -> bool {
    (-SKEW..limit).contains(&age)
}

pub fn is_stale(fetched_at: i64, now: i64) -> bool {
    !within(now - fetched_at, STALE)
}

/// What was fetched before this is dropped.
// A date ahead of the clock is no proof of age: a dead clock battery must not wipe the library.
pub fn oldest_kept(now: i64) -> i64 {
    now - EXPIRED
}
