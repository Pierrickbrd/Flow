use std::{
    ffi::OsStr,
    fs::{self, File, Permissions},
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use flow_server::{
    library::{Library, Listing},
    markers::Progress,
    store::Store,
};
use rusqlite::Connection;

mod common;
use common::Folder;

/// A media folder, and what the store knows of it.
struct Shelf {
    media: Folder,
    data: Folder,
    store: Store,
}

impl Shelf {
    fn new() -> Self {
        let data = Folder::new();
        let shelf = Self {
            media: Folder::new(),
            store: Store::open(&data.0).unwrap(),
            data,
        };
        // So that the media folder is never empty.
        shelf.file("other.mkv", 1, 1);
        shelf
    }

    /// A video of this size, in bytes, and of this date, in seconds.
    fn file(&self, path: &str, size: usize, modified: u64) {
        let path = self.media.file(path);
        fs::write(&path, vec![0; size]).unwrap();
        let date = UNIX_EPOCH + Duration::from_secs(modified);
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(date)
            .unwrap();
    }

    fn remove(&self, path: &str) {
        fs::remove_file(self.media.0.join(path)).unwrap();
    }

    fn rename(&self, from: &str, to: &str) {
        fs::rename(self.media.0.join(from), self.media.0.join(to)).unwrap();
    }

    /// Reads the folder, and has the store take note of it.
    fn read(&self) -> Listing {
        let library = Library::new(Some(self.media.0.clone()));
        let mut listing = library.videos().unwrap();
        self.store.remember(&mut listing).unwrap();
        listing
    }

    fn keep(&self, id: &str, position: f64, arrived: SystemTime) {
        let progress = Progress {
            position,
            duration: 1000.0,
            age: 0,
        };
        self.store.keep(id, progress, arrived).unwrap();
    }

    /// Reads the folder, and leaves this video there.
    fn leave(&self, path: &str, position: f64) {
        self.keep(&id(&self.read(), path), position, SystemTime::now());
    }

    /// Reads the folder, and says where this video was left.
    fn left(&self, path: &str) -> Option<f64> {
        let id = id(&self.read(), path);
        Some(
            self.store
                .all(&Default::default())
                .unwrap()
                .get(&id)?
                .position,
        )
    }

    /// Has the table refuse this, as a full disk would.
    fn refuse(&self, what: &str) {
        Connection::open(self.data.0.join("flow.db"))
            .unwrap()
            .execute_batch(&format!(
                "CREATE TRIGGER refused BEFORE {what} ON videos
                 BEGIN SELECT RAISE(ABORT, 'refused'); END"
            ))
            .unwrap();
    }

    /// The paths of the table, with whether each is there.
    fn rows(&self) -> Vec<(String, bool)> {
        let database = Connection::open(self.data.0.join("flow.db")).unwrap();
        let mut query = database
            .prepare("SELECT CAST(path AS TEXT), present FROM videos ORDER BY path")
            .unwrap();
        let rows = query.query_map((), |row| Ok((row.get(0)?, row.get(1)?)));
        rows.unwrap().map(Result::unwrap).collect()
    }
}

fn id(listing: &Listing, path: &str) -> String {
    let mut videos = listing.videos.iter();
    let video = videos.find(|video| video.path == Path::new(path));
    video.expect(path).id.clone()
}

fn row(path: &str, present: bool) -> (String, bool) {
    (path.to_owned(), present)
}

#[test]
fn a_database_of_the_first_schema_keeps_its_positions() {
    let shelf = Shelf::new();
    let id = id(&shelf.read(), "other.mkv");
    let data = Folder::new();
    Connection::open(data.0.join("flow.db"))
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE progress (
                 profile_id INTEGER NOT NULL,
                 video_id TEXT NOT NULL,
                 position REAL NOT NULL,
                 duration REAL NOT NULL,
                 updated_at INTEGER NOT NULL,
                 PRIMARY KEY (profile_id, video_id)
             );
             INSERT INTO progress VALUES (1, '{id}', 100, 1000, 5), (1, 'gone', 200, 1000, 5);
             PRAGMA user_version = 1;"
        ))
        .unwrap();

    // Twice: what was migrated is opened as it is.
    for _ in 0..2 {
        let store = Store::open(&data.0).unwrap();
        let library = Library::new(Some(shelf.media.0.clone()));
        store.remember(&mut library.videos().unwrap()).unwrap();

        let kept = store.all(&Default::default()).unwrap();
        assert_eq!((kept[&id].position, kept["gone"].position), (100.0, 200.0));
        assert_eq!(store.path(&id).unwrap(), Some(PathBuf::from("other.mkv")));
    }
}

#[test]
fn a_video_that_is_gone_is_remembered_and_taken_up_when_it_comes_back() {
    let shelf = Shelf::new();
    shelf.file("films/a.mkv", 10, 100);
    shelf.leave("films/a.mkv", 300.0);
    let gone = id(&shelf.read(), "films/a.mkv");

    // The folder too: it was removed on purpose.
    fs::remove_dir_all(shelf.media.0.join("films")).unwrap();
    let listing = shelf.read();

    assert_eq!(listing.videos.len(), 1);
    assert!(listing.skipped.is_empty());
    // Made again with nothing in it yet, it is no disk unmounted.
    fs::create_dir(shelf.media.0.join("films")).unwrap();
    assert!(shelf.read().skipped.is_empty());
    assert_eq!(shelf.store.path(&gone).unwrap(), None);
    assert_eq!(
        shelf.rows(),
        [row("films/a.mkv", false), row("other.mkv", true)]
    );
    shelf.file("films/a.mkv", 20, 200);
    assert_eq!(shelf.left("films/a.mkv"), Some(300.0));
    assert_eq!(
        shelf.rows(),
        [row("films/a.mkv", true), row("other.mkv", true)]
    );
}

#[test]
fn the_position_follows_a_file_renamed_there_and_back() {
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    shelf.leave("a.mkv", 300.0);

    for (from, to) in [("a.mkv", "b.mkv"), ("b.mkv", "a.mkv")] {
        shelf.rename(from, to);
        assert_eq!(shelf.left(to), Some(300.0), "{to}");
        assert_eq!(shelf.rows(), [row(to, true), row("other.mkv", true)]);
    }
}

#[test]
fn a_file_renamed_is_found_after_a_reading_that_did_not_see_it() {
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    shelf.leave("a.mkv", 300.0);
    shelf.remove("a.mkv");
    shelf.read();

    shelf.file("b.mkv", 10, 100);

    assert_eq!(shelf.left("b.mkv"), Some(300.0));
}

#[test]
fn a_size_or_a_date_alone_does_not_make_the_same_file() {
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    shelf.leave("a.mkv", 300.0);
    shelf.remove("a.mkv");

    shelf.file("b.mkv", 10, 101);
    shelf.file("c.mkv", 11, 100);

    assert_eq!(shelf.left("b.mkv"), None);
    assert_eq!(shelf.left("c.mkv"), None);
}

#[test]
fn two_files_alike_keep_the_position_where_it_was() {
    // Two new ones for one gone.
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    shelf.leave("a.mkv", 300.0);
    shelf.rename("a.mkv", "b.mkv");
    shelf.file("c.mkv", 10, 100);
    assert_eq!(shelf.left("b.mkv"), None);
    assert_eq!(shelf.left("c.mkv"), None);

    // Two gone for one new.
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    shelf.file("b.mkv", 10, 100);
    shelf.leave("a.mkv", 300.0);
    shelf.remove("a.mkv");
    shelf.rename("b.mkv", "c.mkv");
    assert_eq!(shelf.left("c.mkv"), None);

    // The one gone is still there to take up.
    shelf.file("a.mkv", 10, 100);
    assert_eq!(shelf.left("a.mkv"), Some(300.0));
}

#[test]
fn the_position_follows_a_film_or_an_episode_replaced_again_and_again() {
    for versions in [
        [
            "Lost Kite (2003) 720p.mkv",
            "Lost Kite (2003) 1080p.mkv",
            "Lost.Kite.2003.2160p.mkv",
        ],
        [
            "Blue Harbour S01E02 720p.mkv",
            "Blue Harbour - S01E02 - Tide.mkv",
            "Blue.Harbour.S01E02-E03.mkv",
        ],
    ] {
        let shelf = Shelf::new();
        shelf.file(versions[0], 10, 100);
        shelf.leave(versions[0], 300.0);
        for (size, pair) in (20..).zip(versions.windows(2)) {
            shelf.remove(pair[0]);
            shelf.file(pair[1], size, 200);

            assert_eq!(shelf.left(pair[1]), Some(300.0), "{pair:?}");
        }
    }
}

#[test]
fn another_film_episode_or_unknown_name_does_not_take_the_position() {
    for (old, new) in [
        ("Lost Kite (2003).mkv", "Lost Kite (2014).mkv"),
        ("Blue Harbour S01E02.mkv", "Blue Harbour S01E03.mkv"),
        ("Blue Harbour S01E02.mkv", "Blue Harbour S02E02.mkv"),
        ("Blue Harbour S01E02.mkv", "Green Harbour S01E02.mkv"),
        ("holidays.mkv", "holidays 2.mkv"),
    ] {
        let shelf = Shelf::new();
        shelf.file(old, 10, 100);
        shelf.leave(old, 300.0);
        shelf.remove(old);
        shelf.file(new, 20, 200);

        assert_eq!(shelf.left(new), None, "{new}");
    }
}

#[test]
fn two_versions_of_a_film_do_not_take_the_position() {
    let shelf = Shelf::new();
    shelf.file("Lost Kite (2003).mkv", 10, 100);
    shelf.leave("Lost Kite (2003).mkv", 300.0);
    shelf.remove("Lost Kite (2003).mkv");
    shelf.file("Lost Kite (2003) 720p.mkv", 20, 200);
    shelf.file("Lost Kite (2003) 1080p.mkv", 30, 200);

    assert_eq!(shelf.left("Lost Kite (2003) 720p.mkv"), None);
    assert_eq!(shelf.left("Lost Kite (2003) 1080p.mkv"), None);
}

#[test]
fn the_same_file_comes_before_the_same_film() {
    let shelf = Shelf::new();
    shelf.file("Lost Kite (2003) 720p.mkv", 10, 100);
    shelf.file("Lost Kite (2003) 1080p.mkv", 20, 100);
    shelf.leave("Lost Kite (2003) 720p.mkv", 300.0);
    shelf.leave("Lost Kite (2003) 1080p.mkv", 400.0);
    shelf.rename("Lost Kite (2003) 720p.mkv", "Lost Kite (2003) small.mkv");
    shelf.remove("Lost Kite (2003) 1080p.mkv");

    assert_eq!(shelf.left("Lost Kite (2003) small.mkv"), Some(300.0));

    // Even under a name that says nothing.
    let shelf = Shelf::new();
    shelf.file("Lost Kite (2003) 720p.mkv", 10, 100);
    shelf.leave("Lost Kite (2003) 720p.mkv", 300.0);
    shelf.rename("Lost Kite (2003) 720p.mkv", "a.mkv");
    shelf.file("Lost Kite (2003) 2160p.mkv", 30, 200);
    assert_eq!(shelf.left("a.mkv"), Some(300.0));
    assert_eq!(shelf.left("Lost Kite (2003) 2160p.mkv"), None);
}

/// Replaces `old`, left at 300 s, by `new`, and says where that one was left.
fn replaced(shelf: &Shelf, old: &str, new: &str) -> Option<f64> {
    shelf.file(old, 10, 100);
    shelf.leave(old, 300.0);
    shelf.remove(old);
    shelf.file(new, 20, 200);
    shelf.left(new)
}

#[test]
fn a_version_still_there_keeps_the_position_from_following() {
    let shelf = Shelf::new();
    shelf.file("Lost Kite (2003) 720p.mkv", 30, 300);
    let (old, new) = ("Lost Kite (2003) 1080p.mkv", "Lost Kite (2003) 2160p.mkv");
    assert_eq!(replaced(&shelf, old, new), None);

    // Nor does that version take it: it is not new.
    assert_eq!(shelf.left("Lost Kite (2003) 720p.mkv"), None);
    shelf.remove(new);
    shelf.file("c.mkv", 40, 400);
    assert_eq!(shelf.left("Lost Kite (2003) 720p.mkv"), None);

    // In a folder that cannot be read it is still there.
    let shelf = Shelf::new();
    shelf.file("locked/Lost Kite (2003) 720p.mkv", 30, 300);
    shelf.read();
    let locked = shelf.media.0.join("locked");
    fs::set_permissions(&locked, Permissions::from_mode(0o000)).unwrap();
    // Root, as in a container, sees it there all the same.
    let left = replaced(&shelf, old, new);
    fs::set_permissions(&locked, Permissions::from_mode(0o755)).unwrap();
    assert_eq!(left, None);
}

#[test]
fn a_file_renamed_is_followed_though_a_copy_of_it_is_there() {
    let shelf = Shelf::new();
    shelf.file("dl/a.mkv", 10, 100);
    shelf.file("films/a.mkv", 10, 100);
    shelf.leave("films/a.mkv", 300.0);

    shelf.rename("films/a.mkv", "films/b.mkv");

    assert_eq!(shelf.left("films/b.mkv"), Some(300.0));
    assert_eq!(shelf.left("dl/a.mkv"), None);
}

#[test]
fn a_file_moved_out_of_a_folder_left_empty_is_followed_from_then_on() {
    let shelf = Shelf::new();
    shelf.file("dl/Lost Kite (2003).mkv", 10, 100);
    shelf.leave("dl/Lost Kite (2003).mkv", 300.0);
    shelf.file("films/b.mkv", 20, 200);
    shelf.rename("dl/Lost Kite (2003).mkv", "films/Lost Kite (2003).mkv");
    shelf.leave("films/Lost Kite (2003).mkv", 600.0);

    shelf.rename(
        "films/Lost Kite (2003).mkv",
        "films/Lost Kite (2003) 720p.mkv",
    );
    assert_eq!(shelf.left("films/Lost Kite (2003) 720p.mkv"), Some(600.0));

    // And when another file replaces it, more than once.
    for (size, [old, new]) in (30..).zip([["720p", "1080p"], ["1080p", "2160p"]]) {
        shelf.remove(&format!("films/Lost Kite (2003) {old}.mkv"));
        let new = format!("films/Lost Kite (2003) {new}.mkv");
        shelf.file(&new, size, 300);
        assert_eq!(shelf.left(&new), Some(600.0), "{new}");
    }
    assert_eq!(shelf.read().skipped, [PathBuf::from("dl")]);
}

#[test]
fn two_series_of_one_name_are_told_apart_by_their_years() {
    for (old, new, expected) in [
        ("2003", "2014", None),
        ("2003", "2003", Some(300.0)),
        ("2003", "", Some(300.0)),
        ("", "2003", Some(300.0)),
    ] {
        let name = |year: &str, rest| format!("Blue Harbour {year} S01E02 {rest}.mkv");
        let shelf = Shelf::new();
        let left = replaced(&shelf, &name(old, "720p"), &name(new, "1080p"));
        assert_eq!(left, expected, "{old} {new}");
    }

    // Nor does the other series stand in the way.
    let shelf = Shelf::new();
    shelf.file("Blue Harbour 2014 S01E02.mkv", 30, 300);
    let (old, new) = (
        "Blue Harbour 2003 S01E02 720p.mkv",
        "Blue Harbour 2003 S01E02 1080p.mkv",
    );
    assert_eq!(replaced(&shelf, old, new), Some(300.0));
}

#[test]
fn a_file_that_holds_fewer_episodes_does_not_take_the_position() {
    for (old, new, expected) in [
        ("S01E02-E03", "S01E02", None),
        ("S01E02-E03", "S01E02-E03", Some(300.0)),
        ("S01E02-E03", "S01E02-E04", Some(300.0)),
        ("S01E02-E03", "S01E03", None),
    ] {
        let name = |episodes, rest| format!("Blue Harbour {episodes} {rest}.mkv");
        let shelf = Shelf::new();
        let left = replaced(&shelf, &name(old, "720p"), &name(new, "1080p"));
        assert_eq!(left, expected, "{old} {new}");
    }
}

#[test]
fn a_version_never_started_does_not_stand_in_the_way() {
    let versions = ["480p", "720p"].map(|size| format!("Lost Kite (2003) {size}.mkv"));
    for (started, expected) in [(1, Some(300.0)), (2, None)] {
        let shelf = Shelf::new();
        for (size, version) in (10..).zip(&versions) {
            shelf.file(version, size, 100);
        }
        for version in &versions[..started] {
            shelf.leave(version, 300.0);
        }
        for version in &versions {
            shelf.remove(version);
        }
        shelf.file("Lost Kite (2003) 1080p.mkv", 30, 200);

        let left = shelf.left("Lost Kite (2003) 1080p.mkv");

        assert_eq!(left, expected, "{started}");
    }
}

#[test]
fn a_copy_listed_before_the_first_is_removed_takes_the_position() {
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    shelf.leave("a.mkv", 300.0);
    shelf.file("b.mkv", 10, 100);
    assert_eq!(shelf.left("b.mkv"), None);

    shelf.remove("a.mkv");

    assert_eq!(shelf.left("b.mkv"), Some(300.0));
    assert_eq!(shelf.rows(), [row("b.mkv", true), row("other.mkv", true)]);
}

#[test]
fn a_copy_taken_further_or_one_of_two_keeps_what_it_has() {
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    let ago = SystemTime::now() - Duration::from_secs(100);
    shelf.keep(&id(&shelf.read(), "a.mkv"), 300.0, ago);
    shelf.file("b.mkv", 10, 100);
    shelf.leave("b.mkv", 400.0);
    shelf.remove("a.mkv");
    assert_eq!(shelf.left("b.mkv"), Some(400.0));

    let shelf = Shelf::new();
    for copy in ["a.mkv", "b.mkv", "c.mkv"] {
        shelf.file(copy, 10, 100);
    }
    shelf.leave("a.mkv", 300.0);
    shelf.remove("a.mkv");
    assert_eq!(shelf.left("b.mkv"), None);
    assert_eq!(shelf.left("c.mkv"), None);
}

#[test]
fn under_an_emptied_folder_only_the_very_file_gives_its_position() {
    let shelf = Shelf::new();
    shelf.file("disk/Lost Kite (2003) 720p.mkv", 10, 100);
    shelf.leave("disk/Lost Kite (2003) 720p.mkv", 300.0);
    shelf.remove("disk/Lost Kite (2003) 720p.mkv");
    // The same film is not enough.
    shelf.file("Lost Kite (2003) 1080p.mkv", 20, 200);
    assert_eq!(shelf.left("Lost Kite (2003) 1080p.mkv"), None);
    shelf.file("a.mkv", 10, 100);
    assert_eq!(shelf.left("a.mkv"), Some(300.0));

    // The folder goes too: what was left there is not lost, nor kept twice.
    fs::remove_dir(shelf.media.0.join("disk")).unwrap();
    assert_eq!(shelf.left("a.mkv"), Some(300.0));
    assert_eq!(shelf.store.all(&Default::default()).unwrap().len(), 1);
}

#[test]
fn a_video_seen_to_its_end_stays_seen_under_its_new_name() {
    let shelf = Shelf::new();
    shelf.file("a.mkv", 10, 100);
    shelf.leave("a.mkv", 950.0);
    shelf.rename("a.mkv", "b.mkv");
    let new = id(&shelf.read(), "b.mkv");

    let database = Connection::open(shelf.data.0.join("flow.db")).unwrap();
    let kept: (String, f64) = database
        .query_row("SELECT video_id, position FROM progress", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();

    assert_eq!(kept, (new, 950.0));
}

#[test]
fn of_two_positions_the_newer_stays() {
    let ago = |seconds| SystemTime::now() - Duration::from_secs(seconds);
    for (theirs, expected) in [(ago(50), 400.0), (ago(200), 300.0)] {
        let shelf = Shelf::new();
        shelf.file("b.mkv", 20, 200);
        shelf.keep(&id(&shelf.read(), "b.mkv"), 400.0, theirs);
        shelf.remove("b.mkv");
        shelf.file("a.mkv", 10, 100);
        shelf.keep(&id(&shelf.read(), "a.mkv"), 300.0, ago(100));

        shelf.rename("a.mkv", "b.mkv");

        assert_eq!(shelf.left("b.mkv"), Some(expected));
        assert_eq!(shelf.store.all(&Default::default()).unwrap().len(), 1);
    }
}

#[test]
fn a_disk_unmounted_is_said_and_nothing_under_it_is_forgotten() {
    let shelf = Shelf::new();
    shelf.file("disk/films/a.mkv", 10, 100);
    shelf.file("disk/b.mkv", 20, 100);
    shelf.leave("disk/films/a.mkv", 300.0);
    // Never held a video: not worth a word.
    fs::create_dir(shelf.media.0.join("bare")).unwrap();
    fs::remove_dir_all(shelf.media.0.join("disk")).unwrap();
    fs::create_dir(shelf.media.0.join("disk")).unwrap();
    // The same file elsewhere: moved there, or a copy. It takes the position, the other keeps it.
    shelf.file("copy.mkv", 10, 100);

    // Each time, not only the first.
    for _ in 0..2 {
        let listing = shelf.read();
        assert_eq!(listing.skipped, [PathBuf::from("disk")]);
        assert_eq!(listing.videos.len(), 2);
        assert!(listing.find("0").is_err());
    }
    assert_eq!(shelf.left("copy.mkv"), Some(300.0));
    shelf.leave("copy.mkv", 500.0);
    assert_eq!(shelf.left("copy.mkv"), Some(500.0));
    let there = ["copy.mkv", "disk/b.mkv", "disk/films/a.mkv", "other.mkv"];
    assert_eq!(shelf.rows(), there.map(|path| row(path, true)));

    shelf.file("disk/films/a.mkv", 10, 100);
    assert_eq!(shelf.left("disk/films/a.mkv"), Some(300.0));
    assert!(shelf.read().skipped.is_empty());
}

#[test]
fn nothing_changes_under_a_folder_that_cannot_be_read() {
    let shelf = Shelf::new();
    let locked = shelf.media.0.join("locked");
    shelf.file("locked/inner/a.mkv", 10, 100);
    shelf.leave("locked/inner/a.mkv", 300.0);
    shelf.file("copy.mkv", 10, 100);
    let mode = |mode| fs::set_permissions(&locked, Permissions::from_mode(mode)).unwrap();
    mode(0o000);
    // Root, as in a container, reads it all the same: nothing to see there.
    let root = fs::read_dir(&locked).is_ok();

    let listing = shelf.read();
    mode(0o755);

    if root {
        return;
    }
    assert_eq!(listing.skipped, [PathBuf::from("locked")]);
    let there = ["copy.mkv", "locked/inner/a.mkv", "other.mkv"];
    assert_eq!(shelf.rows(), there.map(|path| row(path, true)));
    assert_eq!(shelf.left("copy.mkv"), None);
    assert_eq!(shelf.left("locked/inner/a.mkv"), Some(300.0));
}

#[test]
fn a_path_that_is_not_utf8_is_given_back_byte_for_byte() {
    let shelf = Shelf::new();
    let name = OsStr::from_bytes(b"caf\xe9.mkv");
    shelf.media.file(name);

    let listing = shelf.read();
    let video = listing.videos.iter().find(|video| video.path == name);

    let kept = shelf.store.path(&video.unwrap().id).unwrap();
    assert_eq!(kept.unwrap(), name);
}

#[test]
fn a_list_that_has_not_changed_writes_nothing() {
    let shelf = Shelf::new();
    shelf.read();
    shelf.refuse("UPDATE");

    // It would fail, were anything written.
    shelf.read();
}

#[test]
fn a_table_that_cannot_be_written_still_says_which_disk_is_unmounted() {
    let shelf = Shelf::new();
    shelf.file("disk/a.mkv", 10, 100);
    shelf.leave("disk/a.mkv", 300.0);
    shelf.remove("disk/a.mkv");
    shelf.file("b.mkv", 10, 100);
    shelf.refuse("INSERT");
    let mut listing = Library::new(Some(shelf.media.0.clone())).videos().unwrap();

    let error = shelf.store.remember(&mut listing).unwrap_err();

    assert_eq!(error.to_string(), "refused");
    assert_eq!(listing.skipped, [PathBuf::from("disk")]);
    assert_eq!(listing.videos.len(), 2);
    // All of it or nothing.
    assert_eq!(shelf.store.all(&Default::default()).unwrap().len(), 1);
}
