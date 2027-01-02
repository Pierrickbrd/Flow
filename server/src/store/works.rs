//! What TMDB was found to say: which work each name is, and what is kept of it.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::PathBuf,
    sync::Arc,
};

use rusqlite::{OptionalExtension, Row, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use super::{Store, StoreError, path};
use crate::{
    document::{Category, Document},
    matching::{Kind, Match, Name, settled_names},
};

/// The column `manual` of a match says who gave it: TMDB asked under this name (0), a hand (1),
/// or the identifier a file of this title holds (2).
const FOUND: u8 = 0;
const BY_HAND: u8 = 1;
const COPIED: u8 = 2;

/// On the correction kept under a title alone.
const MARK_SHARED: &str = "UPDATE matches SET shared = 1
    WHERE kind = ?1 AND title = ?2 AND year = ?3 AND tmdb = 0 AND manual = ?4";

pub(super) const TABLES: &str = "
    CREATE TABLE matches (
        kind TEXT NOT NULL,
        title TEXT NOT NULL,
        year INTEGER NOT NULL,
        tmdb INTEGER NOT NULL,
        work TEXT,
        manual INTEGER NOT NULL,
        tried_at INTEGER NOT NULL,
        shared INTEGER NOT NULL DEFAULT 0,
        PRIMARY KEY (kind, title, year, tmdb)
    );
    CREATE TABLE works (
        id TEXT PRIMARY KEY NOT NULL,
        category TEXT NOT NULL,
        document TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );";

/// The name of a row that starts with kind, title, year and tmdb.
fn name_in(row: &Row) -> rusqlite::Result<Option<Name>> {
    let (year, tmdb): (u32, u64) = (row.get(2)?, row.get(3)?);
    let Some(kind) = Kind::parse(&row.get::<_, String>(0)?) else {
        return Ok(None);
    };
    Ok(Some(Name {
        kind,
        title: row.get(1)?,
        year: Some(year).filter(|&year| year != 0),
        tmdb: Some(tmdb).filter(|&tmdb| tmdb != 0),
    }))
}

/// Raised when a field is added to `Document`: what was kept without it is asked of TMDB again.
const VERSION: u32 = 1;

/// The column `document`.
#[derive(Serialize)]
struct Kept<'a> {
    version: u32,
    #[serde(flatten)]
    document: &'a Document,
}

/// What `Kept` adds to the document. Read apart: to read a flattened field holds the whole in
/// memory first.
#[derive(Deserialize)]
struct Written {
    /// That of the server that wrote it, 0 before there was one.
    #[serde(default)]
    version: u32,
}

/// A work as it is kept.
#[derive(Clone, Debug)]
pub struct Stored {
    pub category: Category,
    /// Shared: a grid reads thousands, each parsed once.
    pub document: Arc<Document>,
    pub fetched_at: i64,
    current: bool,
}

impl Stored {
    /// False for what an older server kept, which lacks what this one reads.
    pub fn is_current(&self) -> bool {
        self.current
    }

    /// None for what cannot be read back.
    fn read(category: &str, text: &str, fetched_at: i64) -> Option<Self> {
        let written: Result<Written, _> = serde_json::from_str(text);
        Some(Self {
            category: Category::parse(category)?,
            document: Arc::new(serde_json::from_str(text).ok()?),
            fetched_at,
            current: written.is_ok_and(|its| its.version >= VERSION),
        })
    }
}

/// The works already read, for a grid asks for all of them each time. Forgotten one by one as
/// they are written here, and all when another connection writes. Locked after the database,
/// never before.
#[derive(Default)]
pub(super) struct Cache {
    /// The `data_version` of the database when they were read.
    seen: i64,
    /// Raised by each forgetting: what was read before it is not put back.
    generation: u64,
    works: HashMap<String, Stored>,
}

impl Cache {
    fn forget_all(&mut self) {
        self.generation += 1;
        self.works.clear();
    }

    fn forget(&mut self, id: &str) {
        self.generation += 1;
        self.works.remove(id);
    }

    /// Keeps what was read at this `generation`, unless something was forgotten since.
    fn put(&mut self, generation: u64, id: &str, read: &Stored) {
        if self.generation == generation {
            self.works.insert(id.to_owned(), read.clone());
        }
    }
}

/// 0 for a year or an identifier there is not: a key cannot hold nothing.
fn key(name: &Name) -> (&'static str, &str, u32, u64) {
    let (year, tmdb) = (name.year.unwrap_or(0), name.tmdb.unwrap_or(0));
    (name.kind.as_str(), &name.title, year, tmdb)
}

impl Store {
    /// The paths of the videos that are there, relative to the media folder.
    pub fn present_paths(&self) -> Result<Vec<PathBuf>, StoreError> {
        let database = self.database();
        let mut query = database.prepare("SELECT path FROM videos WHERE present = 1")?;
        let paths = query.query_map((), |row| Ok(path(row.get(0)?)))?;
        Ok(paths.collect::<Result<_, _>>()?)
    }

    pub fn matched(&self, name: &Name) -> Result<Option<Match>, StoreError> {
        let found = self
            .database()
            .query_row(
                "SELECT work, manual = 1, tried_at FROM matches
                 WHERE kind = ?1 AND title = ?2 AND year = ?3 AND tmdb = ?4",
                key(name),
                |row| {
                    Ok(Match {
                        work: row.get(0)?,
                        manual: row.get(1)?,
                        tried_at: row.get(2)?,
                    })
                },
            )
            .optional()?;
        Ok(found)
    }

    /// What was found, never over a correction by hand, made meanwhile perhaps.
    pub fn save_match(&self, name: &Name, work: Option<&str>, now: i64) -> Result<(), StoreError> {
        self.write_match(name, work, FOUND, now)
    }

    /// The work an identifier gave, kept under the title alone.
    pub fn save_copy(&self, name: &Name, work: &str, now: i64) -> Result<(), StoreError> {
        self.write_match(&name.untagged(), Some(work), COPIED, now)
    }

    /// Takes back what `save_copy` gave the title of this name, and nothing else.
    pub fn forget_copy(&self, name: &Name) -> Result<(), StoreError> {
        let untagged = name.untagged();
        let (kind, title, year, tmdb) = key(&untagged);
        self.database().execute(
            "DELETE FROM matches
             WHERE kind = ?1 AND title = ?2 AND year = ?3 AND tmdb = ?4 AND manual = ?5",
            (kind, title, year, tmdb, COPIED),
        )?;
        Ok(())
    }

    fn write_match(
        &self,
        name: &Name,
        work: Option<&str>,
        origin: u8,
        now: i64,
    ) -> Result<(), StoreError> {
        let (kind, title, year, tmdb) = key(name);
        let tried_at = if work.is_some() { 0 } else { now };
        self.database().execute(
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0)
             ON CONFLICT (kind, title, year, tmdb) DO UPDATE SET work = excluded.work,
                 manual = excluded.manual, tried_at = excluded.tried_at
             WHERE manual != 1",
            (kind, title, year, tmdb, work, origin, tried_at),
        )?;
        Ok(())
    }

    /// Nothing came of asking for `work`: the name waits, whatever it had being left to it.
    /// A correction made by hand meanwhile, of another work, does not.
    pub fn note_failure(
        &self,
        name: &Name,
        work: Option<&str>,
        now: i64,
    ) -> Result<(), StoreError> {
        let (kind, title, year, tmdb) = key(name);
        self.database().execute(
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, NULL, 0, ?5, 0)
             ON CONFLICT (kind, title, year, tmdb) DO UPDATE SET tried_at = excluded.tried_at
             WHERE manual != 1 OR work IS ?6",
            (kind, title, year, tmdb, now, work),
        )?;
        Ok(())
    }

    /// A correction by hand, `present` being the names of the videos there are. With no homonym
    /// it is kept under the title too, for a file renamed without its identifier, or with
    /// another. With one, what an older correction left there stays, for a file under the title
    /// alone, but no longer follows the title; unless it is a copy of the choice replaced here.
    pub fn correct(
        &self,
        name: &Name,
        work: Option<&str>,
        present: &[Option<Name>],
    ) -> Result<(), StoreError> {
        let database = self.database();
        let change = Transaction::new_unchecked(&database, TransactionBehavior::Immediate)?;
        let untagged = name.untagged();
        let alone = name.is_alone(present.iter().flatten());
        if !alone {
            let (kind, title, year, tmdb) = key(name);
            // A file still under the title alone has its own correction there.
            if tmdb != 0 && !present.iter().flatten().any(|other| *other == untagged) {
                change.execute(
                    "DELETE FROM matches
                     WHERE kind = ?1 AND title = ?2 AND year = ?3 AND tmdb = 0 AND manual = ?5
                         AND work IS NOT ?6
                         AND EXISTS (SELECT 1 FROM matches AS mine WHERE mine.kind = ?1
                             AND mine.title = ?2 AND mine.year = ?3 AND mine.tmdb = ?4
                             AND mine.manual = ?5 AND mine.work IS matches.work)",
                    (kind, title, year, tmdb, BY_HAND, work),
                )?;
            }
            change.execute(MARK_SHARED, (kind, title, year, BY_HAND))?;
        }
        let title = (alone && name.tmdb.is_some()).then_some(&untagged);
        for name in [Some(name), title].into_iter().flatten() {
            let (kind, title, year, tmdb) = key(name);
            change.execute(
                "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)
                 ON CONFLICT (kind, title, year, tmdb) DO UPDATE SET work = excluded.work,
                     manual = excluded.manual, tried_at = 0, shared = excluded.shared",
                (kind, title, year, tmdb, work, BY_HAND, !alone),
            )?;
        }
        change.commit()?;
        Ok(())
    }

    /// Another file holds this title with an identifier: from now on that identifier wins over
    /// a correction by hand kept under the title alone, which would follow it otherwise.
    pub fn mark_shared(&self, name: &Name) -> Result<(), StoreError> {
        let (kind, title, year, _) = key(name);
        self.database()
            .execute(MARK_SHARED, (kind, title, year, BY_HAND))?;
        Ok(())
    }

    /// The corrections by hand whose work is still to be fetched.
    pub fn awaiting(&self) -> Result<Vec<(Name, String)>, StoreError> {
        let database = self.database();
        let mut query = database.prepare_cached(
            "SELECT kind, title, year, tmdb, work FROM matches
             WHERE manual = ?1 AND work IS NOT NULL AND work NOT IN (SELECT id FROM works)",
        )?;
        let rows = query.query_map([BY_HAND], |row| {
            let work: String = row.get(4)?;
            Ok(name_in(row)?.map(|name| (name, work)))
        })?;
        Ok(rows
            .filter_map(Result::transpose)
            .collect::<Result<_, _>>()?)
    }

    /// The names that were corrected by hand, and whose correction follows their title.
    pub fn corrected(&self) -> Result<BTreeSet<Name>, StoreError> {
        let database = self.database();
        let mut query = database.prepare(
            "SELECT kind, title, year, tmdb FROM matches WHERE manual = ?1 AND shared = 0",
        )?;
        let rows = query.query_map([BY_HAND], name_in)?;
        Ok(rows
            .filter_map(Result::transpose)
            .collect::<Result<_, _>>()?)
    }

    /// The work and the category of each name whose work is kept.
    pub fn classified(&self) -> Result<BTreeMap<Name, (String, Category)>, StoreError> {
        let database = self.database();
        let mut query = database.prepare(
            "SELECT kind, title, year, tmdb, works.id, category
             FROM matches JOIN works ON works.id = matches.work",
        )?;
        let rows = query.query_map((), |row| {
            let category = Category::parse(&row.get::<_, String>(5)?);
            let work: String = row.get(4)?;
            Ok(name_in(row)?.zip(category.map(|category| (work, category))))
        })?;
        Ok(rows
            .filter_map(Result::transpose)
            .collect::<Result<_, _>>()?)
    }

    /// The work and the category of each video, in their order, by the `name_of` its path.
    pub fn works_of(
        &self,
        names: impl IntoIterator<Item = Option<Name>>,
    ) -> Result<Vec<Option<(String, Category)>>, StoreError> {
        let classified = self.classified()?;
        let names = settled_names(names, &self.corrected()?);
        let work = |name: Option<Name>| classified.get(&name?).cloned();
        Ok(names.into_iter().map(work).collect())
    }

    /// Whether a work a name leads to has this poster.
    pub fn shows(&self, poster: &str) -> Result<bool, StoreError> {
        let works = {
            let database = self.database();
            let mut query =
                database.prepare("SELECT id FROM works WHERE id IN (SELECT work FROM matches)")?;
            let ids = query.query_map((), |row| row.get(0))?;
            ids.collect::<Result<Vec<String>, _>>()?
        };
        // Mostly read already, for a grid.
        for id in works {
            let kept = self.work(&id)?;
            if kept.is_some_and(|kept| kept.document.poster.as_deref() == Some(poster)) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// None also for what cannot be read back.
    pub fn work(&self, id: &str) -> Result<Option<Stored>, StoreError> {
        // The database is free again before the document, which may be long, is read.
        let (found, generation) = {
            let database = self.database();
            let mut version = database.prepare_cached("PRAGMA data_version")?;
            let version: i64 = version.query_row((), |row| row.get(0))?;
            let mut cache = self.cache();
            if cache.seen != version {
                cache.seen = version;
                cache.forget_all();
            }
            if let Some(kept) = cache.works.get(id) {
                return Ok(Some(kept.clone()));
            }
            let mut query = database
                .prepare_cached("SELECT category, document, fetched_at FROM works WHERE id = ?1")?;
            let row = query.query_row([id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get(2)?,
                ))
            });
            (row.optional()?, cache.generation)
        };
        let read = found
            .and_then(|(category, text, fetched_at)| Stored::read(&category, &text, fetched_at));
        if let Some(kept) = &read {
            self.cache().put(generation, id, kept);
        }
        Ok(read)
    }

    pub fn save_work(
        &self,
        id: &str,
        category: Category,
        document: &Document,
        now: i64,
    ) -> Result<(), StoreError> {
        let version = VERSION;
        let document = serde_json::to_string(&Kept { version, document })?;
        let database = self.database();
        database.execute(
            "INSERT OR REPLACE INTO works VALUES (?1, ?2, ?3, ?4)",
            (id, category.as_str(), document, now),
        )?;
        self.cache().forget(id);
        Ok(())
    }

    /// The matches stay: they hold the corrections made by hand.
    pub fn drop_works_before(&self, time: i64) -> Result<(), StoreError> {
        let database = self.database();
        // Asked at each pass, which mostly drops nothing.
        if database.execute("DELETE FROM works WHERE fetched_at < ?1", [time])? > 0 {
            self.cache().forget_all();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Here and not in tests/: only from inside can a write fall between a reading and its keeping.
    #[test]
    fn what_was_read_before_a_write_is_not_kept() {
        let read = Stored::read("films", "{}", 0).unwrap();
        let mut cache = Cache::default();
        let before = cache.generation;
        cache.forget("movie-7");

        cache.put(before, "movie-7", &read);
        assert!(cache.works.is_empty());

        cache.put(cache.generation, "movie-7", &read);
        assert!(cache.works.contains_key("movie-7"));
    }
}
