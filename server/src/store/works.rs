//! What TMDB was found to say: which work each name is, and what is kept of it.

use std::path::PathBuf;

use rusqlite::OptionalExtension;

use super::{Store, StoreError, path};
use crate::{
    document::{Category, Document},
    matching::{Match, Name},
};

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
                "SELECT work, manual, tried_at FROM matches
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
        let (kind, title, year, tmdb) = key(name);
        let tried_at = if work.is_some() { 0 } else { now };
        self.database().execute(
            "INSERT INTO matches VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)
             ON CONFLICT (kind, title, year, tmdb) DO UPDATE SET work = excluded.work,
                 tried_at = excluded.tried_at
             WHERE manual = 0",
            (kind, title, year, tmdb, work, tried_at),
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

    /// When a work that is kept was fetched.
    pub fn fetched_at(&self, id: &str) -> Result<Option<i64>, StoreError> {
        let found = self
            .database()
            .query_row("SELECT fetched_at FROM works WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(found)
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
