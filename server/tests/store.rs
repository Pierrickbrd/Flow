use std::{fs, os::unix::fs::PermissionsExt, path::Path, thread, time::Duration};

use flow_server::store::{Progress, Store};
use rusqlite::Connection;

mod common;
use common::Folder;

fn at(position: f64) -> Progress {
    Progress {
        position,
        duration: 1000.0,
    }
}

fn position(store: &Store) -> Option<f64> {
    store.all().unwrap().get("a").map(|kept| kept.position)
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn what_is_kept_is_given_back_after_a_restart() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(100.0)).unwrap();
    store.keep("a", at(200.0)).unwrap();
    store.keep("b", at(30.0)).unwrap();
    drop(store);

    let kept = Store::open(&folder.0).unwrap().all().unwrap();

    assert_eq!(kept.len(), 2);
    assert_eq!(kept["a"], at(200.0));
    assert_eq!(kept["b"], at(30.0));
}

#[test]
fn a_few_seconds_do_not_erase_what_was_kept() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(100.0)).unwrap();

    for position in [29.9, 0.0, -50.0, 1001.0, f64::NAN, f64::INFINITY] {
        store.keep("a", at(position)).unwrap();
    }
    for duration in [0.0, f64::NAN, f64::INFINITY] {
        let progress = Progress {
            position: 50.0,
            duration,
        };
        store.keep("a", progress).unwrap();
    }

    assert_eq!(store.all().unwrap()["a"], at(100.0));
}

#[test]
fn past_nine_tenths_it_is_no_longer_offered_but_still_there() {
    let folder = Folder::new();
    let store = Store::open(&folder.0).unwrap();
    store.keep("a", at(900.0)).unwrap();
    assert_eq!(position(&store), Some(900.0));

    store.keep("a", at(901.0)).unwrap();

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
    store.keep("a", at(100.0)).unwrap();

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
    refused.to_string()
}

#[test]
fn a_newer_database_is_refused_and_left_as_it_is() {
    let refused = refused_with_its_log("PRAGMA user_version = 2;");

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
        .execute_batch("PRAGMA journal_mode = WAL; BEGIN IMMEDIATE; PRAGMA user_version = 2;")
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

    assert!(Store::open(&folder.0).is_err());

    assert_eq!(fs::read(path).unwrap(), b"film");
}
