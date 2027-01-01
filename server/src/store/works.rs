//! What TMDB was found to say: which work each name is, and what is kept of it.

use std::{collections::BTreeMap, path::PathBuf};

use rusqlite::OptionalExtension;

use super::{Store, StoreError, path};
use crate::{
    document::{Category, Document},
    matching::{Kind, Match, Name},
};

/// The column `manual` of a match says who gave it: TMDB asked under this name (0), a hand (1),
/// or the identifier a file of this title holds (2).
const FOUND: u8 = 0;
const COPIED: u8 = 2;

pub(super) const TABLES: &str = "
    CREATE TABLE matches (
        kind TEXT NOT NULL,
        title TEXT NOT NULL,
        year INTEGER NOT NULL,
        tmdb INTEGER NOT NULL,
        work TEXT,
        manual INTEGER NOT NULL,
        tried_at INTEGER NOT NULL,
        PRIMARY KEY (kind, title, year, tmdb)
    );
    CREATE TABLE works (
        id TEXT PRIMARY KEY NOT NULL,
        category TEXT NOT NULL,
        document TEXT NOT NULL,
        fetched_at INTEGER NOT NULL
    );";

/// A work as it is kept.
#[derive(Debug)]
pub struct Stored {
    pub category: Category,
    pub document: Document,
    pub fetched_at: i64,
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
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (kind, title, year, tmdb) DO UPDATE SET work = excluded.work,
                 manual = excluded.manual, tried_at = excluded.tried_at
             WHERE manual != 1",
            (kind, title, year, tmdb, work, origin, tried_at),
        )?;
        Ok(())
    }

    /// Nothing came of this name: it waits, whatever it had being left to it.
    pub fn note_failure(&self, name: &Name, now: i64) -> Result<(), StoreError> {
        let (kind, title, year, tmdb) = key(name);
        self.database().execute(
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, NULL, 0, ?5)
             ON CONFLICT (kind, title, year, tmdb) DO UPDATE SET tried_at = excluded.tried_at",
            (kind, title, year, tmdb, now),
        )?;
        Ok(())
    }

    /// The work and the category of each name whose work is kept.
    pub fn classified(&self) -> Result<BTreeMap<Name, (String, Category)>, StoreError> {
        let database = self.database();
        let mut query = database.prepare(
            "SELECT kind, title, year, tmdb, works.id, category
             FROM matches JOIN works ON works.id = matches.work",
        )?;
        let rows = query.query_map((), |row| {
            let (year, tmdb): (u32, u64) = (row.get(2)?, row.get(3)?);
            let kind = Kind::parse(&row.get::<_, String>(0)?);
            let category = Category::parse(&row.get::<_, String>(5)?);
            let name = kind.map(|kind| -> rusqlite::Result<Name> {
                Ok(Name {
                    kind,
                    title: row.get(1)?,
                    year: Some(year).filter(|&year| year != 0),
                    tmdb: Some(tmdb).filter(|&tmdb| tmdb != 0),
                })
            });
            let work: String = row.get(4)?;
            Ok(name
                .transpose()?
                .zip(category.map(|category| (work, category))))
        })?;
        Ok(rows
            .filter_map(Result::transpose)
            .collect::<Result<_, _>>()?)
    }

    /// None also for what cannot be read back.
    pub fn work(&self, id: &str) -> Result<Option<Stored>, StoreError> {
        let found: Option<(String, String, i64)> = self
            .database()
            .query_row(
                "SELECT category, document, fetched_at FROM works WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        Ok(found.and_then(|(category, document, fetched_at)| {
            Some(Stored {
                category: Category::parse(&category)?,
                document: serde_json::from_str(&document).ok()?,
                fetched_at,
            })
        }))
    }

    pub fn save_work(
        &self,
        id: &str,
        category: Category,
        document: &Document,
        now: i64,
    ) -> Result<(), StoreError> {
        let document = serde_json::to_string(document)?;
        self.database().execute(
            "INSERT OR REPLACE INTO works VALUES (?1, ?2, ?3, ?4)",
            (id, category.as_str(), document, now),
        )?;
        Ok(())
    }

    /// The matches stay: they hold the corrections made by hand.
    pub fn drop_works_before(&self, time: i64) -> Result<(), StoreError> {
        self.database()
            .execute("DELETE FROM works WHERE fetched_at < ?1", [time])?;
        Ok(())
    }
}
