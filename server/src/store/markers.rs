//! Where the end credits of the works were found to start.

use std::collections::HashMap;

use rusqlite::OptionalExtension;

use super::{Store, StoreError};
use crate::markers::Key;

/// `credits` is null when none was found.
pub(super) const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS markers (
        work TEXT NOT NULL,
        season INTEGER NOT NULL,
        episode INTEGER NOT NULL,
        credits REAL,
        fetched_at INTEGER NOT NULL,
        PRIMARY KEY (work, season, episode)
    );";

impl Store {
    /// In seconds, those that were found.
    pub fn credits(&self) -> Result<HashMap<Key, f64>, StoreError> {
        let database = self.database();
        let mut query = database.prepare(
            "SELECT work, season, episode, credits FROM markers WHERE credits IS NOT NULL",
        )?;
        let rows = query.query_map((), |row| {
            let key = Key {
                work: row.get(0)?,
                season: row.get(1)?,
                episode: row.get(2)?,
            };
            Ok((key, row.get(3)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn marker_fetched_at(&self, key: &Key) -> Result<Option<i64>, StoreError> {
        let database = self.database();
        let found = database.query_row(
            "SELECT fetched_at FROM markers WHERE work = ?1 AND season = ?2 AND episode = ?3",
            (&key.work, key.season, key.episode),
            |row| row.get(0),
        );
        Ok(found.optional()?)
    }

    pub fn save_marker(&self, key: &Key, credits: Option<f64>, now: i64) -> Result<(), StoreError> {
        self.database().execute(
            "INSERT OR REPLACE INTO markers VALUES (?1, ?2, ?3, ?4, ?5)",
            (&key.work, key.season, key.episode, credits, now),
        )?;
        Ok(())
    }

    /// Dates a marker, found or not, without losing the one there is.
    pub fn date_marker(&self, key: &Key, fetched_at: i64) -> Result<(), StoreError> {
        self.database().execute(
            "INSERT INTO markers VALUES (?1, ?2, ?3, NULL, ?4)
             ON CONFLICT (work, season, episode) DO UPDATE SET fetched_at = excluded.fetched_at",
            (&key.work, key.season, key.episode, fetched_at),
        )?;
        Ok(())
    }
}
