use std::{
    ffi::OsStr,
    fs::{self, Permissions},
    io,
    os::unix::{
        ffi::OsStrExt,
        fs::{PermissionsExt, symlink},
    },
    path::{Path, PathBuf},
    process::Command,
};

mod common;

use common::Folder;
use flow_server::library::{Library, Listing};

impl Folder {
    fn library(&self) -> Library {
        Library::new(Some(self.0.clone()))
    }

    fn listing(&self) -> Listing {
        self.library().videos().unwrap()
    }
}

fn names(listing: &Listing) -> Vec<(&str, &str)> {
    listing
        .videos
        .iter()
        .map(|video| (video.folder.as_str(), video.name.as_str()))
        .collect()
}

#[test]
fn no_folder_given_is_an_empty_library() {
    let listing = Library::new(None).videos().unwrap();

    assert!(listing.videos.is_empty());
    assert!(listing.skipped.is_empty());
}

#[test]
fn videos_of_every_subfolder_are_listed_in_order() {
    let folder = Folder::new();
    folder.file("series/Show/Season 1/e2.mkv");
    folder.file("series/Show/Season 1/e1.mkv");
    folder.file("films/b.mp4");
    folder.file("z.mkv");

    let listing = folder.listing();

    assert_eq!(
        names(&listing),
        [
            ("", "z"),
            ("films", "b"),
            ("series/Show/Season 1", "e1"),
            ("series/Show/Season 1", "e2"),
        ]
    );
    assert_eq!(listing.videos[0].size, 4);
    assert_eq!(listing.videos[0].path, Path::new("z.mkv"));
    assert_eq!(listing.videos[1].path, Path::new("films/b.mp4"));
    assert!(listing.skipped.is_empty());
}

#[test]
fn what_is_not_a_video_is_left_out() {
    let folder = Folder::new();
    let videos = [
        "avi", "hevc", "m2ts", "m4v", "mkv", "mov", "mp4", "ts", "webm", "wmv",
    ];
    for extension in videos {
        folder.file(format!("{extension}.{}", extension.to_uppercase()));
    }
    for other in ["poster.jpg", "film.srt", "film.mkv.part", "mkv"] {
        folder.file(other);
    }

    assert_eq!(names(&folder.listing()), videos.map(|name| ("", name)));
}

#[test]
fn hidden_files_and_links_are_left_out() {
    let outside = Folder::new();
    let secret = outside.file("secret.mkv");
    let folder = Folder::new();
    folder.file(".trash/old.mkv");
    folder.file(".partial.mkv");
    folder.file("lost+found/a.mkv");
    folder.file("$RECYCLE.BIN/b.mkv");
    folder.file("films/$Recycle.Bin/c.mkv");
    symlink(&secret, folder.0.join("link.mkv")).unwrap();
    symlink(&outside.0, folder.0.join("linked")).unwrap();

    assert!(folder.listing().videos.is_empty());
}

#[test]
fn an_identifier_stays_the_same_from_one_reading_to_the_next() {
    let folder = Folder::new();
    folder.file("films/a.mkv");
    folder.file("a.mkv");

    let first = folder.listing().videos;
    let second = folder.listing().videos;

    // FNV-1a of the relative path: written out, so that a change of recipe is seen.
    assert_eq!(first[0].id, "44f961b5371f2a28");
    assert_eq!(first[0].id, second[0].id);
    assert_ne!(first[0].id, first[1].id);
    let found = folder.listing().find(&first[1].id).unwrap().unwrap();
    assert_eq!(found.path, first[1].path);
    assert!(folder.listing().find("../a.mkv").unwrap().is_none());
}

#[test]
fn a_name_that_is_not_utf8_is_still_listed_and_found() {
    let folder = Folder::new();
    let path = folder.file(OsStr::from_bytes(b"caf\xe9.mkv"));

    let video = folder.listing().videos.remove(0);

    assert_eq!(video.name, "caf\u{fffd}");
    let found = folder.listing().find(&video.id).unwrap().unwrap();
    assert_eq!(folder.library().file(&found.path).unwrap(), Some(path));
}

#[test]
fn a_folder_that_is_not_there_is_an_error() {
    let folder = Folder::new();
    let library = Library::new(Some(folder.0.join("gone")));

    let error = library.videos().unwrap_err();

    assert_eq!(error.kind(), io::ErrorKind::NotFound);
    assert!(library.file(Path::new("a.mkv")).unwrap().is_none());
}

#[test]
fn an_empty_root_is_an_error_not_an_empty_library() {
    let folder = Folder::new();

    let error = folder.library().videos().unwrap_err();

    assert_eq!(error.to_string(), "empty folder, or disk not mounted");
}

#[test]
fn a_subfolder_that_cannot_be_read_is_skipped() {
    let folder = Folder::new();
    folder.file("kept.mkv");
    folder.file("locked/inner/a.mkv");
    // Listed but not entered: the names are read, what they are is not.
    folder.file("shut\nforged/b.mkv");
    let locked = folder.0.join("locked/inner");
    let shut = folder.0.join("shut\nforged");
    let mode = |path: &Path, mode| fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
    mode(&locked, 0o000);
    mode(&shut, 0o444);
    // Root, as in a container, reads them all the same: nothing to see there.
    let root = fs::read_dir(&locked).is_ok();

    let listing = folder.library().videos();
    let again = [(); 2].map(|()| folder.library().videos());
    let closed = folder.library().file(Path::new("locked/inner/a.mkv"));
    mode(&locked, 0o755);
    mode(&shut, 0o755);

    if root {
        return;
    }
    let listing = listing.unwrap();
    assert_eq!(names(&listing), [("", "kept")]);
    assert_eq!(
        listing.skipped,
        ["locked/inner", "shut\nforged"].map(PathBuf::from)
    );
    assert_eq!(closed.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    // What was read is found all the same; what was not may be in what could not be.
    let [known, unknown] = again.map(Result::unwrap);
    let found = known.find(&listing.videos[0].id).unwrap();
    assert_eq!(found.unwrap().name, "kept");
    assert_eq!(
        unknown.find("0").unwrap_err().to_string(),
        r#"could not be looked into: ["locked/inner", "shut\nforged"]"#
    );
}

#[test]
fn only_an_ordinary_file_reached_through_no_link_is_given_to_open() {
    let outside = Folder::new();
    outside.file("a.mkv");
    let folder = Folder::new();
    let film = folder.file("films/a.mkv");
    fs::create_dir(folder.0.join("folder.mkv")).unwrap();
    symlink(&film, folder.0.join("link.mkv")).unwrap();
    symlink(&outside.0, folder.0.join("linked")).unwrap();
    let file = |path: &str| folder.library().file(Path::new(path)).unwrap();

    assert_eq!(file("films/a.mkv"), Some(film));
    for other in [
        "folder.mkv",
        "link.mkv",
        "linked/a.mkv",
        "gone.mkv",
        "films/a.mkv/b.mkv",
    ] {
        assert_eq!(file(other), None, "{other}");
    }
    // Even to an ordinary file: a path that is not below the root.
    for outside in [
        outside.0.join("a.mkv"),
        folder.0.join("films/../films/a.mkv"),
    ] {
        assert_eq!(folder.library().file(&outside).unwrap(), None);
    }
    let none = Library::new(None).file(Path::new("films/a.mkv"));
    assert_eq!(none.unwrap(), None);
}

#[test]
fn only_a_folder_with_nothing_at_all_in_it_is_empty() {
    let folder = Folder::new();
    folder.file("films/a.mkv");
    folder.file("other/.hidden");
    fs::create_dir_all(folder.0.join("disk/inner")).unwrap();

    let listing = folder.listing();

    assert_eq!(listing.empty, [PathBuf::from("disk/inner")]);
    assert!(listing.skipped.is_empty());
}

#[test]
fn a_pipe_named_like_a_film_is_left_out() {
    let folder = Folder::new();
    let made = Command::new("mkfifo")
        .arg(folder.0.join("x.mkv"))
        .status()
        .unwrap();
    assert!(made.success());

    assert!(folder.listing().videos.is_empty());
}

#[test]
fn only_a_video_is_looked_at_closer_than_its_type() {
    let folder = Folder::new();
    folder.file("poster.jpg");
    folder.file("films/a.mkv");
    let mode = |mode| fs::set_permissions(&folder.0, Permissions::from_mode(mode)).unwrap();
    // Names and types are read, nothing can be looked at: stands for a dead mount.
    mode(0o444);
    let root = fs::metadata(folder.0.join("poster.jpg")).is_ok();

    let listing = folder.library().videos();
    mode(0o755);

    if root {
        return;
    }
    assert_eq!(listing.unwrap().skipped, [PathBuf::from("films")]);
}

#[test]
fn folders_nested_very_deep_are_listed() {
    let folder = Folder::new();
    let mut film = folder.file(format!("{}a.mkv", "d/".repeat(1900)));

    let listing = folder.library().videos();
    // Taken down from the bottom: removing it all at once would open a file per level.
    fs::remove_file(&film).unwrap();
    while film.pop() && film != folder.0 {
        fs::remove_dir(&film).unwrap();
    }

    let listing = listing.unwrap();
    assert_eq!(names(&listing).len(), 1);
    assert!(listing.skipped.is_empty());
}

#[test]
fn a_root_that_is_a_link_is_listed_the_same() {
    let folder = Folder::new();
    folder.file("films/a.mkv");
    let elsewhere = Folder::new();
    let link = elsewhere.0.join("media");
    symlink(&folder.0, &link).unwrap();

    let direct = folder.listing().videos.remove(0);
    let linked = Library::new(Some(link)).videos().unwrap().videos.remove(0);

    assert_eq!(
        (linked.id, linked.folder, linked.name),
        (direct.id, direct.folder, direct.name)
    );
}
