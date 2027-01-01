use std::{collections::BTreeSet, fs};

use flow_server::images::Images;

mod common;
use common::Folder;

#[test]
fn only_the_name_of_an_image_is_a_path() {
    let data = Folder::new();
    let images = Images::new(&data.0);

    assert_eq!(images.path("a1.jpg"), Some(data.0.join("images/a1.jpg")));
    for name in [
        "",
        ".jpg",
        "..",
        "../flow.db",
        "a/b.png",
        "a.svg",
        "a.JPG",
        ".a.jpg.part",
        "a.jpg\0",
    ] {
        assert_eq!(images.path(name), None, "{name:?}");
    }
    assert!(images.save("../a.jpg", b"x", 0).is_err());
    assert!(!data.0.join("a.jpg").exists());
}

const THEN: i64 = 1_800_000_000;

#[test]
fn what_is_saved_is_whole_dated_and_only_what_is_wanted_stays() {
    let data = Folder::new();
    let images = Images::new(&data.0);
    // Nothing was ever saved.
    images.keep_only(&BTreeSet::new(), 0).unwrap();

    images.save("a.jpg", b"old", THEN - 1).unwrap();
    images.save("a.jpg", b"new", THEN).unwrap();
    images.save("b.png", b"other", THEN).unwrap();
    fs::write(data.0.join("images/.c.jpg.part"), "half").unwrap();
    fs::write(data.0.join("images/notes.txt"), "mine").unwrap();

    assert_eq!(fs::read(data.0.join("images/a.jpg")).unwrap(), b"new");
    assert_eq!(images.fetched_at("a.jpg"), Some(THEN));
    images.keep_only(&BTreeSet::from(["a.jpg"]), THEN).unwrap();
    assert_eq!(images.fetched_at("b.png"), None);
    assert_eq!(images.fetched_at("../a.jpg"), None);
    assert_eq!(fs::read_dir(data.0.join("images")).unwrap().count(), 2);
    images
        .keep_only(&BTreeSet::from(["a.jpg"]), THEN + 1)
        .unwrap();
    assert_eq!(images.fetched_at("a.jpg"), None);
}
