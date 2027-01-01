//! Where each video was left, in `flow.db`, in the folder the server is given.

use std::{
    collections::HashMap,
    fs::{DirBuilder, OpenOptions},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior, config::DbConfig};
use serde::{Deserialize, Serialize};

/// Of the tables, in `PRAGMA user_version`: 0 is a database just made.
const SCHEMA: i64 = 1;

/// The one profile there is until there are profiles.
const PROFILE: i64 = 1;

/// Under these seconds nothing is written. The client holds the same: desktop/src/catalogue.cpp.
const FIRST_KEPT: f64 = 30.0;
/// Past this share of its duration a video is seen. The client holds the same.
const SEEN_PAST: f64 = 0.9;

pub type StoreError = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug)]
struct Newer(String);

impl std::fmt::Display for Newer {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.write_str(&self.0)
    }
}

impl std::error::Error for Newer {}

/// Whether opening would fail the same way again: a newer Flow's database, or a file that is
/// not one or is damaged. A full disk, a lock or a failed read may pass.
pub fn is_permanent(error: &StoreError) -> bool {
    let code = error
        .downcast_ref::<rusqlite::Error>()
        .and_then(rusqlite::Error::sqlite_error_code);
    error.is::<Newer>()
        || matches!(
            code,
            Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
        )
}

/// In seconds.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Progress {
    pub position: f64,
    pub duration: f64,
    /// How long ago the position was read, when it could not be told at once. Not given back.
    #[serde(default, skip_serializing)]
    pub age: u64,
}

impl Progress {
    /// A position within a duration that is one.
    pub fn is_possible(self) -> bool {
        self.duration.is_finite()
            && self.duration > 0.0
            && (0.0..=self.duration).contains(&self.position)
    }
}

/// The schema version of a database, unless a newer Flow made it.
fn readable(database: &Connection, path: &Path) -> Result<i64, StoreError> {
    let version = database.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA {
        return Err(Box::new(Newer(format!(
            "{} is from a newer Flow (schema {version}, this one reads {SCHEMA})",
            path.display()
        ))));
    }
    Ok(version)
}

pub struct Store {
    database: Mutex<Connection>,
}

impl Store {
    /// A database that is refused is left as it is: a newer server must find it again.
    pub fn open(folder: &Path) -> Result<Self, StoreError> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let path = folder.join("flow.db");
        // Made here, for SQLite would let others read it; its logs take the same permissions.
        OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(&path)?;
        let database = Connection::open(&path)?;
        // Closing would otherwise merge the log of a refused database into it.
        database.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        // Before anything that writes, the journal mode included.
        readable(&database, &path)?;
        database.execute_batch("PRAGMA journal_mode = WAL")?;
        // Locked before the version is read again: it may have changed since.
        let preparation = Transaction::new_unchecked(&database, TransactionBehavior::Immediate)?;
        if readable(&preparation, &path)? == 0 {
            preparation.execute_batch(&format!(
                "CREATE TABLE progress (
                     profile_id INTEGER NOT NULL,
                     video_id TEXT NOT NULL,
                     position REAL NOT NULL,
                     duration REAL NOT NULL,
                     updated_at INTEGER NOT NULL,
                     PRIMARY KEY (profile_id, video_id)
                 );
                 PRAGMA user_version = {SCHEMA};"
            ))?;
        }
        preparation.commit()?;
        // Only now: a database that could not be prepared is left with its log.
        database.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        Ok(Self {
            database: Mutex::new(database),
        })
    }

    /// Writes nothing under [`FIRST_KEPT`], nor for what cannot be: what was kept stays.
    /// So does a late one, with an age, read before the one kept. A fresh one is always written:
    /// the clock may have been set back since the row was. The row is dated from `arrived`, not
    /// from the write: a slow one would make a newer late position look older.
    pub fn keep(
        &self,
        video_id: &str,
        progress: Progress,
        arrived: SystemTime,
    ) -> Result<(), StoreError> {
        let Progress {
            position,
            duration,
            age,
        } = progress;
        let age = i64::try_from(age).unwrap_or(i64::MAX);
        let arrived = arrived.duration_since(UNIX_EPOCH)?.as_secs();
        let arrived = i64::try_from(arrived)?;
        if !progress.is_possible() || position < FIRST_KEPT {
            return Ok(());
        }
        self.database().execute(
            "INSERT INTO progress VALUES (?1, ?2, ?3, ?4, ?6 - ?5)
             ON CONFLICT (profile_id, video_id) DO UPDATE SET position = excluded.position,
                 duration = excluded.duration, updated_at = excluded.updated_at
             WHERE ?5 = 0 OR excluded.updated_at >= progress.updated_at",
            (PROFILE, video_id, position, duration, age, arrived),
        )?;
        Ok(())
    }

    /// What can be taken up again: past [`SEEN_PAST`] a video is seen, and its row stays.
    pub fn all(&self) -> Result<HashMap<String, Progress>, StoreError> {
        let database = self.database();
        let mut query = database.prepare(
            "SELECT video_id, position, duration FROM progress
             WHERE profile_id = ?1 AND position <= duration * ?2",
        )?;
        let rows = query.query_map((PROFILE, SEEN_PAST), |row| {
            let progress = Progress {
                position: row.get(1)?,
                duration: row.get(2)?,
                age: 0,
            };
            Ok((row.get(0)?, progress))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Each use is one statement: a panic elsewhere leaves nothing half done.
    fn database(&self) -> MutexGuard<'_, Connection> {
        self.database.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
