use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    thread,
    time::{Duration, SystemTime},
};

use flow_server::{
    document::{Category, Document},
    markers::Progress,
    store::{Store, is_permanent},
};
use rusqlite::Connection;

mod common;
use common::Folder;

fn at(position: f64) -> Progress {
    Progress {
        position,
        duration: 1000.0,
        age: 0,
    }
}

fn position(store: &Store) -> Option<f64> {
    store
        .all(&Default::default())
        .unwrap()
        .get("a")
        .map(|kept| kept.position)
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn what_is_kept_is_given_back_after_a_restart() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(100.0), SystemTime::now()).unwrap();
    store.keep("a", at(200.0), SystemTime::now()).unwrap();
    store.keep("b", at(30.0), SystemTime::now()).unwrap();
    drop(store);

    let kept = Store::open(&folder.0)
        .unwrap()
        .all(&Default::default())
        .unwrap();

    assert_eq!(kept.len(), 2);
    assert_eq!(kept["a"], at(200.0));
    assert_eq!(kept["b"], at(30.0));
}

#[test]
fn a_few_seconds_do_not_erase_what_was_kept() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(100.0), SystemTime::now()).unwrap();

    for position in [29.9, 0.0, -50.0, 1001.0, f64::NAN, f64::INFINITY] {
        store.keep("a", at(position), SystemTime::now()).unwrap();
    }
    for duration in [0.0, f64::NAN, f64::INFINITY] {
        let progress = Progress {
            position: 50.0,
            duration,
            age: 0,
        };
        store.keep("a", progress, SystemTime::now()).unwrap();
    }

    assert_eq!(store.all(&Default::default()).unwrap()["a"], at(100.0));
}

#[test]
fn a_position_read_before_the_one_kept_does_not_replace_it() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    let old = |position, age| Progress {
        age,
        ..at(position)
    };
    store.keep("a", old(100.0, 60), SystemTime::now()).unwrap();

    for age in [3600, u64::MAX] {
        store.keep("a", old(200.0, age), SystemTime::now()).unwrap();
        assert_eq!(position(&store), Some(100.0), "{age}");
    }

    store.keep("a", old(300.0, 30), SystemTime::now()).unwrap();
    assert_eq!(position(&store), Some(300.0));
    store.keep("a", at(400.0), SystemTime::now()).unwrap();
    assert_eq!(position(&store), Some(400.0));
}

#[test]
fn a_fresh_position_is_written_even_when_the_clock_was_set_back() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(100.0), SystemTime::now()).unwrap();
    Connection::open(folder.0.join("flow.db"))
        .unwrap()
        .execute("UPDATE progress SET updated_at = updated_at + 3600", [])
        .unwrap();

    let late = Progress {
        age: 1,
        ..at(200.0)
    };
    store.keep("a", late, SystemTime::now()).unwrap();
    assert_eq!(position(&store), Some(100.0));
    store.keep("a", at(300.0), SystemTime::now()).unwrap();

    assert_eq!(position(&store), Some(300.0));
}

#[test]
fn a_row_is_dated_from_the_arrival_and_not_from_the_write() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    let before = SystemTime::now() - Duration::from_secs(100);
    store.keep("a", at(100.0), before).unwrap();

    let late = Progress {
        age: 50,
        ..at(200.0)
    };
    store.keep("a", late, SystemTime::now()).unwrap();

    assert_eq!(position(&store), Some(200.0));
}

#[test]
fn a_damaged_database_is_refused_for_good() {
    let folder = Folder::new();
    let path = folder.0.join("flow.db");
    drop(Store::open(&folder.0).unwrap());
    // The header is left, and the list of the tables after it is not one any more.
    let mut damaged = fs::read(&path).unwrap();
    damaged[100..200].fill(0xff);
    fs::write(&path, damaged).unwrap();

    let refused = Store::open(&folder.0).err().unwrap();

    assert!(is_permanent(&refused), "{refused}");
}

#[test]
fn a_folder_that_cannot_be_made_may_be_another_day() {
    let folder = Folder::new();

    let refused = Store::open(&folder.file("data")).err().unwrap();

    assert!(!is_permanent(&refused), "{refused}");
}

#[test]
fn past_nine_tenths_it_is_no_longer_offered_but_still_there() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(900.0), SystemTime::now()).unwrap();
    assert_eq!(position(&store), Some(900.0));

    store.keep("a", at(901.0), SystemTime::now()).unwrap();

    assert_eq!(position(&store), None);
    let row: f64 = Connection::open(folder.0.join("flow.db"))
        .unwrap()
        .query_row("SELECT position FROM progress", [], |row| row.get(0))
        .unwrap();
    assert_eq!(row, 901.0);
}

#[test]
fn only_the_server_can_read_what_it_creates() {
    let folder = Folder::new();
    let data = folder.0.join("data");

    let store = Store::open(&data).unwrap();
    store.keep("a", at(100.0), SystemTime::now()).unwrap();

    assert_eq!(mode(&data), 0o700);
    for name in ["flow.db", "flow.db-wal", "flow.db-shm"] {
        assert_eq!(mode(&data.join(name)), 0o600, "{name}");
    }
}

/// A database as a server that was killed leaves it, its last writes still in the log, is
/// refused by `open` and not changed by a byte.
fn refused_with_its_log(sql: &str) -> String {
    let killed = Folder::new();
    let writer = Connection::open(killed.0.join("flow.db")).unwrap();
    writer
        .execute_batch(&format!("PRAGMA journal_mode = WAL; {sql}"))
        .unwrap();
    let folder = Folder::new();
    let files = ["flow.db", "flow.db-wal"].map(|name| {
        let path = folder.0.join(name);
        fs::copy(killed.0.join(name), &path).unwrap();
        (fs::read(&path).unwrap(), path)
    });

    let refused = Store::open(&folder.0).err().unwrap();

    for (before, path) in files {
        assert_eq!(fs::read(&path).unwrap(), before, "{path:?}");
    }
    assert_eq!(is_permanent(&refused), sql.contains("user_version"));
    refused.to_string()
}

#[test]
fn a_newer_database_is_refused_and_left_as_it_is() {
    let refused = refused_with_its_log("PRAGMA user_version = 4;");

    assert!(refused.contains("newer"), "{refused}");
}

#[test]
fn a_database_that_cannot_be_prepared_is_left_as_it_is() {
    // The name of the table is taken, so it cannot be made.
    let refused =
        refused_with_its_log("CREATE TABLE other (x); CREATE INDEX progress ON other (x);");

    assert!(refused.contains("progress"), "{refused}");
}

#[test]
fn a_version_written_while_it_was_opening_is_seen() {
    let folder = Folder::new();
    let writer = Connection::open(folder.0.join("flow.db")).unwrap();
    writer
        .execute_batch("PRAGMA journal_mode = WAL; BEGIN IMMEDIATE; PRAGMA user_version = 4;")
        .unwrap();
    let newer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(500));
        writer.execute_batch("COMMIT").unwrap();
    });

    let refused = Store::open(&folder.0).err().unwrap();

    newer.join().unwrap();
    assert!(refused.to_string().contains("newer"), "{refused}");
}

#[test]
fn a_file_that_is_not_a_database_is_refused_and_left_as_it_is() {
    let folder = Folder::new();
    let path = folder.file("flow.db");

    assert!(is_permanent(&Store::open(&folder.0).err().unwrap()));

    assert_eq!(fs::read(path).unwrap(), b"film");
}

/// A database of an earlier schema, one position in it, opened by this server.
fn taken_up(tables: &str, version: i64) {
    let folder = Folder::new();
    let old = Connection::open(folder.0.join("flow.db")).unwrap();
    old.execute_batch(&format!(
        "CREATE TABLE progress (profile_id INTEGER NOT NULL, video_id TEXT NOT NULL,
             position REAL NOT NULL, duration REAL NOT NULL, updated_at INTEGER NOT NULL,
             PRIMARY KEY (profile_id, video_id));
         {tables}
         INSERT INTO progress VALUES (1, 'a', 100, 1000, 0);
         PRAGMA user_version = {version};"
    ))
    .unwrap();
    drop(old);

    let store = Store::open(&folder.0).unwrap();

    assert_eq!(position(&store), Some(100.0));
    let now = Connection::open(folder.0.join("flow.db")).unwrap();
    let counted: i64 = now
        .query_row(
            "SELECT (SELECT COUNT(*) FROM matches) + (SELECT COUNT(*) FROM works)
                 + (SELECT COUNT(*) FROM videos) + (SELECT user_version FROM pragma_user_version)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(counted, 3 + i64::from(version == 2));
}

#[test]
fn a_database_of_the_first_schema_keeps_its_positions() {
    taken_up("", 1);
}

#[test]
fn a_database_of_the_second_schema_keeps_its_positions_and_videos() {
    taken_up(
        "CREATE TABLE videos (id TEXT PRIMARY KEY NOT NULL, path BLOB NOT NULL,
             size INTEGER NOT NULL, modified INTEGER NOT NULL, present INTEGER NOT NULL);
         INSERT INTO videos VALUES ('a', x'61', 1, 1, 1);",
        2,
    );
}

#[test]
fn a_checkpoint_leaves_everything_in_the_database_file_while_it_is_open() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(100.0), SystemTime::now()).unwrap();

    store.checkpoint().unwrap();

    // The file alone, as a copy of it would be.
    let copy = Folder::new();
    fs::copy(folder.0.join("flow.db"), copy.0.join("flow.db")).unwrap();
    assert_eq!(position(&Store::open(&copy.0).unwrap()), Some(100.0));
}

#[test]
fn a_work_says_whether_this_server_reads_as_much_of_it_as_what_kept_it() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    let document = Document {
        title: "Low Tide".into(),
        rating: Some(7.8),
        ..Document::default()
    };
    store
        .save_work("movie-7", Category::Films, &document, 0)
        .unwrap();

    let kept = store.work("movie-7").unwrap().unwrap();
    assert!(kept.is_current());
    assert_eq!(*kept.document, document);

    // As a server from before `version` left it.
    Connection::open(folder.0.join("flow.db"))
        .unwrap()
        .execute_batch(r#"UPDATE works SET document = '{"title": "Low Tide"}'"#)
        .unwrap();
    let kept = store.work("movie-7").unwrap().unwrap();
    assert_eq!(
        (&*kept.document.title, kept.is_current()),
        ("Low Tide", false)
    );

    // What is kept again, or dropped, is what is read from then on.
    let renamed = Document {
        title: "High Tide".into(),
        ..Document::default()
    };
    store
        .save_work("movie-7", Category::Films, &renamed, 1)
        .unwrap();
    let kept = store.work("movie-7").unwrap().unwrap();
    assert_eq!(*kept.document, renamed);
    store.drop_works_before(2).unwrap();
    assert!(store.work("movie-7").unwrap().is_none());
}
