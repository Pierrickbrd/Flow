//! The videos seen and where each was left, in `flow.db`, in the folder the server is given;
//! what TMDB says of them in `works`.

mod markers;
mod works;

pub use works::Stored;

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs::{DirBuilder, OpenOptions},
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::{DirBuilderExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{
    Connection, ErrorCode, OptionalExtension, Transaction, TransactionBehavior, config::DbConfig,
};

use crate::{
    library::{Listing, Video},
    markers::Progress,
    names::{Recognized, recognize},
    view::{File, Left},
};

/// Of the tables, in `PRAGMA user_version`: 0 is a database just made.
const SCHEMA: i64 = 3;

/// The one profile there is until there are profiles.
const PROFILE: i64 = 1;

/// Under these seconds nothing is written. The client holds the same: desktop/src/catalogue.cpp.
const FIRST_KEPT: f64 = 30.0;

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

/// A video as the table has it.
struct Row {
    id: String,
    /// Relative to the media folder.
    path: PathBuf,
    size: u64,
    modified: i64,
    present: bool,
    /// Whether it has a position.
    started: bool,
}

impl Row {
    fn is_under(&self, folders: &HashSet<PathBuf>) -> bool {
        self.path.ancestors().any(|folder| folders.contains(folder))
    }
}

fn rows(database: &Connection) -> rusqlite::Result<Vec<Row>> {
    let mut query = database.prepare(
        "SELECT id, path, size, modified, present, id IN (SELECT video_id FROM progress)
         FROM videos",
    )?;
    let rows = query.query_map((), |row| {
        Ok(Row {
            id: row.get(0)?,
            path: path(row.get(1)?),
            size: row.get(2)?,
            modified: row.get(3)?,
            present: row.get(4)?,
            started: row.get(5)?,
        })
    })?;
    rows.collect()
}

/// Kept as bytes: a name may not be UTF-8.
fn path(bytes: Vec<u8>) -> PathBuf {
    OsString::from_vec(bytes).into()
}

/// Of a row of `files`, whose last columns are null for a video without a position.
fn left(row: &rusqlite::Row) -> rusqlite::Result<Option<Left>> {
    let Some(updated_at) = row.get(3)? else {
        return Ok(None);
    };
    Ok(Some(Left {
        progress: Progress {
            position: row.get(4)?,
            duration: row.get(5)?,
            age: 0,
        },
        updated_at,
    }))
}

/// The film or the episodes a file holds.
struct Work {
    title: String,
    year: Option<u32>,
    /// None for a film, whose episodes are then 0.
    season: Option<u32>,
    first: u32,
    last: u32,
}

impl Work {
    fn of(path: &Path) -> Option<Self> {
        match recognize(path) {
            Recognized::Film { title, year } => Some(Self {
                title,
                year: Some(year),
                season: None,
                first: 0,
                last: 0,
            }),
            Recognized::Episode {
                series,
                year,
                season,
                first,
                last,
                ..
            } => Some(Self {
                title: series,
                year,
                season: Some(season),
                first,
                last,
            }),
            Recognized::Unknown => None,
        }
    }

    /// A year that is not known may be any.
    fn is_same(&self, other: &Self) -> bool {
        let years = self.year.zip(other.year);
        (&self.title, self.season, self.first) == (&other.title, other.season, other.first)
            && years.is_none_or(|(one, another)| one == another)
    }
}

/// The missing and the listed that are one file, by size and date: the identifier of the second
/// by that of the first. What changed comes first: a row under an emptied folder counts only if
/// none vanished, and a video `known` before only if none appeared. Then only one of each will do.
fn same_files<'a>(
    vanished: &[&'a Row],
    unmounted: &[&'a Row],
    listed: &'a [Video],
    known: &HashSet<&str>,
) -> HashMap<&'a str, &'a str> {
    let mut alike: HashMap<(u64, i64), [Vec<&str>; 4]> = HashMap::new();
    for (side, rows) in [vanished, unmounted].into_iter().enumerate() {
        for row in rows {
            alike.entry((row.size, row.modified)).or_default()[side].push(&row.id);
        }
    }
    for video in listed {
        if let Some(found) = alike.get_mut(&(video.size, video.modified)) {
            found[2 + usize::from(known.contains(&*video.id))].push(&video.id);
        }
    }
    alike
        .into_values()
        .filter_map(|[vanished, unmounted, appeared, known]| {
            Some((one(&vanished, &unmounted)?, one(&appeared, &known)?))
        })
        .collect()
}

/// The only one of `first` or, when that is empty, of `second`.
fn one<'a>(first: &[&'a str], second: &[&'a str]) -> Option<&'a str> {
    match if first.is_empty() { second } else { first } {
        [only] => Some(only),
        _ => None,
    }
}

/// The vanished, all of them started, and the appeared that are the same work, by identifiers,
/// when that work has no other of the vanished nor any other of those `there`, the appeared
/// among them.
fn same_works<'a>(
    vanished: &[&'a Row],
    there: &[(&'a str, &Path)],
    appeared: &HashSet<&str>,
) -> Vec<(&'a str, &'a str)> {
    // The most frequent case, which need not read every name.
    if vanished.is_empty() || appeared.is_empty() {
        return Vec::new();
    }
    let works = |files: &[(&'a str, &Path)]| -> Vec<(&'a str, Work)> {
        let works = files.iter().map(|(id, path)| Some((*id, Work::of(path)?)));
        works.flatten().collect()
    };
    let gone: Vec<_> = vanished.iter().map(|row| (&*row.id, &*row.path)).collect();
    let (gone, there) = (works(&gone), works(there));
    let pair = |(old, work): &(&'a str, Work)| {
        let (new, by) = only(&there, work)?;
        // What held several episodes may have been left in the last of them.
        let follows = appeared.contains(new) && by.last >= work.last && only(&gone, by).is_some();
        follows.then_some((*old, *new))
    };
    gone.iter().filter_map(pair).collect()
}

/// The one of `files` that is this work, unless there are several.
fn only<'a, 'b>(files: &'b [(&'a str, Work)], work: &Work) -> Option<&'b (&'a str, Work)> {
    let mut same = files.iter().filter(|(_, other)| work.is_same(other));
    same.next().filter(|_| same.next().is_none())
}

/// The folders, among those `empty`, that held one of the videos `missing`.
fn emptied(missing: &[&Row], empty: &[PathBuf]) -> HashSet<PathBuf> {
    let empty: HashSet<&Path> = empty.iter().map(PathBuf::as_path).collect();
    missing
        .iter()
        .filter(|row| row.present)
        .filter_map(|row| row.path.ancestors().find(|folder| empty.contains(folder)))
        .map(Path::to_owned)
        .collect()
}

/// Gives the position of `old` to `new`, unless that one has a newer.
fn copy_position(database: &Connection, old: &str, new: &str) -> rusqlite::Result<()> {
    database
        .prepare_cached(
            "INSERT INTO progress
             SELECT profile_id, ?2, position, duration, updated_at FROM progress
             WHERE video_id = ?1
             ON CONFLICT (profile_id, video_id) DO UPDATE SET position = excluded.position,
                 duration = excluded.duration, updated_at = excluded.updated_at
             WHERE excluded.updated_at > progress.updated_at",
        )?
        .execute((old, new))?;
    Ok(())
}

/// Left there once its position has gone to another, it would be a second candidate the next
/// time that one changes.
fn forget(database: &Connection, id: &str) -> rusqlite::Result<()> {
    database
        .prepare_cached("DELETE FROM progress WHERE video_id = ?1")?
        .execute([id])?;
    database
        .prepare_cached("DELETE FROM videos WHERE id = ?1")?
        .execute([id])?;
    Ok(())
}

fn note(database: &Connection, video: &Video) -> rusqlite::Result<()> {
    // Nothing is written for what has not changed: a list is asked for often.
    database
        .prepare_cached(
            "INSERT INTO videos VALUES (?1, ?2, ?3, ?4, 1)
             ON CONFLICT (id) DO UPDATE SET size = excluded.size,
                 modified = excluded.modified, present = 1
             WHERE (size, modified, present) <> (excluded.size, excluded.modified, 1)",
        )?
        .execute((
            &video.id,
            video.path.as_os_str().as_bytes(),
            video.size,
            video.modified,
        ))?;
    Ok(())
}

pub struct Store {
    database: Mutex<Connection>,
    cache: Mutex<works::Cache>,
    /// What each path was recognised as: a pure reading of it, never to be done twice.
    recognized: Mutex<HashMap<PathBuf, Recognized>>,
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
        let version = readable(&preparation, &path)?;
        if version < 1 {
            preparation.execute_batch(
                "CREATE TABLE progress (
                     profile_id INTEGER NOT NULL,
                     video_id TEXT NOT NULL,
                     position REAL NOT NULL,
                     duration REAL NOT NULL,
                     updated_at INTEGER NOT NULL,
                     PRIMARY KEY (profile_id, video_id)
                 );",
            )?;
        }
        if version < 2 {
            preparation.execute_batch(
                "CREATE TABLE videos (
                     id TEXT PRIMARY KEY NOT NULL,
                     path BLOB NOT NULL,
                     size INTEGER NOT NULL,
                     modified INTEGER NOT NULL,
                     present INTEGER NOT NULL
                 );",
            )?;
        }
        if version < 3 {
            preparation.execute_batch(works::TABLES)?;
        }
        // Each time: schema 3 is not released, and a build of it may have run without this one.
        preparation.execute_batch(markers::TABLE)?;
        preparation.pragma_update(None, "user_version", SCHEMA)?;
        preparation.commit()?;
        // Only now: a database that could not be prepared is left with its log.
        database.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, false)?;
        Ok(Self {
            database: Mutex::new(database),
            cache: Mutex::default(),
            recognized: Mutex::default(),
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

    /// What can be taken up again: past [`crate::markers::seen_past`] a video is seen, and its row stays.
    /// `credits` is where the end credits start, by video, when known.
    pub fn all(
        &self,
        credits: &HashMap<String, f64>,
    ) -> Result<HashMap<String, Progress>, StoreError> {
        let database = self.database();
        let mut query = database
            .prepare("SELECT video_id, position, duration FROM progress WHERE profile_id = ?1")?;
        let rows = query.query_map([PROFILE], |row| {
            let progress = Progress {
                position: row.get(1)?,
                duration: row.get(2)?,
                age: 0,
            };
            Ok((row.get::<_, String>(0)?, progress))
        })?;
        let mut kept: HashMap<String, Progress> = rows.collect::<Result<_, _>>()?;
        kept.retain(|id, progress| !progress.is_seen(credits.get(id).copied()));
        Ok(kept)
    }

    /// The videos that are there, each with where it was left, seen or not.
    pub fn files(&self) -> Result<Vec<File>, StoreError> {
        // The database is free again before the names are read, which takes longer.
        let rows: Vec<(String, PathBuf, i64, Option<Left>)> = {
            let database = self.database();
            let mut query = database.prepare(
                "SELECT id, path, modified, updated_at, position, duration
                 FROM videos LEFT JOIN progress ON video_id = id AND profile_id = ?1
                 WHERE present = 1",
            )?;
            let rows = query.query_map([PROFILE], |row| {
                Ok((row.get(0)?, path(row.get(1)?), row.get(2)?, left(row)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        let mut recognized = (self.recognized.lock()).unwrap_or_else(PoisonError::into_inner);
        // Only the paths still there are kept.
        let mut there = HashMap::with_capacity(rows.len());
        let files = rows.into_iter().map(|(id, path, modified, left)| {
            let what = recognized.remove(&path);
            let what = what.unwrap_or_else(|| recognize(&path));
            there.insert(path.clone(), what.clone());
            File {
                id,
                what,
                path,
                modified,
                left,
            }
        });
        let files = files.collect();
        *recognized = there;
        Ok(files)
    }

    /// Takes note of what a whole reading of the media folder found. What is not there any more
    /// is marked absent, and its position goes to the one file of the same size and date, else
    /// to the one new file of the same film or episodes.
    ///
    /// A folder that held videos and is now empty is a disk not mounted: it is added to those
    /// skipped, even when the rest fails, and nothing under any of them changes. The very file
    /// found elsewhere, moved or copied, still takes a copy of the position.
    pub fn remember(&self, listing: &mut Listing) -> Result<(), StoreError> {
        let database = self.database();
        let rows = rows(&database)?;
        let listed: HashSet<&str> = listing.videos.iter().map(|video| &*video.id).collect();
        let (known, missing): (Vec<&Row>, Vec<&Row>) =
            rows.iter().partition(|row| listed.contains(&*row.id));
        let unread: HashSet<PathBuf> = listing.skipped.iter().cloned().collect();
        let emptied = emptied(&missing, &listing.empty);
        listing.skipped.extend(emptied.iter().cloned());
        listing.skipped.sort();

        let (unread, missing): (Vec<&Row>, Vec<&Row>) =
            missing.into_iter().partition(|row| row.is_under(&unread));
        let (unmounted, mut vanished): (Vec<&Row>, Vec<&Row>) =
            missing.into_iter().partition(|row| row.is_under(&emptied));
        let known = known.iter().filter(|row| row.present);
        let known: HashSet<&str> = known.map(|row| &*row.id).collect();
        let files = same_files(&vanished, &unmounted, &listing.videos, &known);
        let taken: HashSet<&str> = known.iter().chain(files.values()).copied().collect();
        let appeared = listed.difference(&taken).copied().collect();
        // Not those under an emptied folder: the file may have been moved out of it, and its old
        // row would then stand in the way for ever.
        let there: Vec<(&str, &Path)> = (listing.videos.iter())
            .map(|video| (&*video.id, &*video.path))
            .chain((unread.iter().filter(|row| row.present)).map(|row| (&*row.id, &*row.path)))
            .collect();
        let candidates: Vec<&Row> = (vanished.iter().copied())
            .filter(|row| row.started && !files.contains_key(&*row.id))
            .collect();
        let works = same_works(&candidates, &there, &appeared);

        let change = Transaction::new_unchecked(&database, TransactionBehavior::Immediate)?;
        for row in &unmounted {
            if let Some(new) = files.get(&*row.id) {
                copy_position(&change, &row.id, new)?;
            }
        }
        let mut followed: HashMap<&str, &str> = files;
        followed.extend(works);
        vanished.retain(|row| row.present || followed.contains_key(&*row.id));
        for row in vanished {
            if let Some(new) = followed.get(&*row.id) {
                copy_position(&change, &row.id, new)?;
                forget(&change, &row.id)?;
            } else {
                change
                    .prepare_cached("UPDATE videos SET present = 0 WHERE id = ?1")?
                    .execute([&row.id])?;
            }
        }
        for video in &listing.videos {
            note(&change, video)?;
        }
        change.commit()?;
        Ok(())
    }

    /// Where the video was when last listed, relative to the media folder.
    pub fn path(&self, video_id: &str) -> Result<Option<PathBuf>, StoreError> {
        let found = self
            .database()
            .query_row(
                "SELECT path FROM videos WHERE id = ?1 AND present = 1",
                [video_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.map(path))
    }

    /// Merges the log into `flow.db`, which alone then holds everything: a thread that still
    /// has the store when the server stops keeps it from being closed, which would do it.
    pub fn checkpoint(&self) -> rusqlite::Result<()> {
        self.database()
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
    }

    fn cache(&self) -> MutexGuard<'_, works::Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Each use is one statement or one transaction: a panic elsewhere leaves nothing half done.
    fn database(&self) -> MutexGuard<'_, Connection> {
        self.database.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
