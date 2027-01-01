//! The videos of the one folder the server is given, read from the disk at each request.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::Serialize;

use crate::store::Progress;

/// What the player opens: `desktop/src/player.cpp`.
const EXTENSIONS: [&str; 10] = [
    "avi", "hevc", "m2ts", "m4v", "mkv", "mov", "mp4", "ts", "webm", "wmv",
];

#[derive(Debug, Serialize)]
pub struct Video {
    /// Made from the relative path, so it survives a restart.
    pub id: String,
    pub name: String,
    /// Relative to the root, empty at the root.
    pub folder: String,
    pub size: u64,
    /// Where it was left: not on the disk, filled in by the route that lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub progress: Option<Progress>,
    /// Never sent: the application has no business with the disk.
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Debug, Default, Serialize)]
pub struct Listing {
    /// Sorted by folder then name.
    pub videos: Vec<Video>,
    /// The subfolders that could not be read, relative to the root, sorted.
    pub skipped: Vec<String>,
}

pub struct Library {
    root: Option<PathBuf>,
}

impl Library {
    pub fn new(root: Option<PathBuf>) -> Self {
        Self { root }
    }

    /// No root: nothing. A root that cannot be read, or holds nothing at all, is an error:
    /// an empty answer would read as every film gone.
    pub fn videos(&self) -> io::Result<Listing> {
        let mut listing = Listing::default();
        let Some(root) = &self.root else {
            return Ok(listing);
        };
        if fs::read_dir(root)?.next().is_none() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "empty folder, or disk not mounted",
            ));
        }
        let mut folders = Vec::new();
        read_folder(root, fs::read_dir(root)?, &mut listing, &mut folders)?;
        walk(root, folders, &mut listing);
        listing
            .videos
            .sort_by(|a, b| (&a.folder, &a.name, &a.path).cmp(&(&b.folder, &b.name, &b.path)));
        listing.skipped.sort();
        Ok(listing)
    }

    /// An identifier is only ever compared with those listed: it never becomes a path.
    /// `None` only when every folder was read: otherwise the video may be in one that could not
    /// be, and that is an error, not an absence.
    pub fn find(&self, id: &str) -> io::Result<Option<Video>> {
        let listing = self.videos()?;
        match listing.videos.into_iter().find(|video| video.id == id) {
            // Quoted: this is logged, and a name may hold a newline.
            None if !listing.skipped.is_empty() => Err(io::Error::other(format!(
                "could not be looked into: {:?}",
                listing.skipped
            ))),
            found => Ok(found),
        }
    }
}

/// A list of folders to visit rather than recursion: deep nesting would overflow the stack.
fn walk(root: &Path, mut folders: Vec<PathBuf>, listing: &mut Listing) {
    while let Some(folder) = folders.pop() {
        let read = fs::read_dir(&folder)
            .and_then(|entries| read_folder(root, entries, listing, &mut folders));
        match read {
            Ok(()) => {}
            // Renamed or removed since its parent was read.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => listing.skipped.push(text(relative(root, &folder))),
        }
    }
}

/// Links are not followed, so nothing outside the root is listed. Only ordinary files are
/// taken: opening a pipe would block.
fn read_folder(
    root: &Path,
    entries: impl IntoIterator<Item = io::Result<fs::DirEntry>>,
    listing: &mut Listing,
    subfolders: &mut Vec<PathBuf>,
) -> io::Result<()> {
    for entry in entries {
        match add(root, &entry?, listing, subfolders) {
            // Renamed or removed since its folder was read: the others still count.
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            added => added?,
        }
    }
    Ok(())
}

fn add(
    root: &Path,
    entry: &fs::DirEntry,
    listing: &mut Listing,
    subfolders: &mut Vec<PathBuf>,
) -> io::Result<()> {
    if is_hidden(entry.file_name().as_encoded_bytes()) {
        return Ok(());
    }
    // Read with the folder, without a stat: a dead mount cannot fail its parent here.
    let kind = entry.file_type()?;
    let path = entry.path();
    if kind.is_dir() {
        subfolders.push(path);
    } else if kind.is_file() && is_video(&path) {
        let relative = relative(root, &path);
        listing.videos.push(Video {
            id: identifier(relative),
            name: text(Path::new(relative.file_stem().unwrap_or_default())),
            folder: text(relative.parent().unwrap_or(Path::new(""))),
            size: entry.metadata()?.len(),
            progress: None,
            path,
        });
    }
    Ok(())
}

/// Dot files, and what a disk keeps for itself: `lost+found`, closed to all but root, and the
/// recycle bin of NTFS.
fn is_hidden(name: &[u8]) -> bool {
    name.starts_with(b".") || name == b"lost+found" || name.eq_ignore_ascii_case(b"$RECYCLE.BIN")
}

fn relative<'a>(root: &Path, path: &'a Path) -> &'a Path {
    path.strip_prefix(root).unwrap_or(path)
}

fn is_video(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        EXTENSIONS
            .iter()
            .any(|known| extension.eq_ignore_ascii_case(known))
    })
}

/// For display only: what is not UTF-8 is replaced, and the file is still opened by `path`.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Whether this has the shape `identifier` gives: nothing else can name a video.
pub fn is_identifier(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|byte| b"0123456789abcdef".contains(&byte))
}

/// FNV-1a, 64 bits, of the path's bytes: stable across runs and builds, which the standard
/// hasher does not promise.
fn identifier(relative: &Path) -> String {
    let hash = relative
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Here and not in tests/: only from inside can a folder vanish between the two readings.
    #[test]
    fn a_folder_gone_since_its_parent_was_read_is_not_reported() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut listing = Listing::default();

        walk(root, vec![root.join("gone")], &mut listing);

        assert!(listing.skipped.is_empty());
    }

    // Nor can a file be made to vanish between its name and its size.
    #[test]
    fn a_file_gone_since_its_folder_was_read_leaves_the_others_listed() {
        let folder = std::env::temp_dir().join(format!("flow-test-gone-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        for name in ["a.mkv", "b.mkv", "c.mkv"] {
            fs::write(folder.join(name), "film").unwrap();
        }
        let entries: Vec<_> = fs::read_dir(&folder).unwrap().collect();
        // The first one read, whichever it is: the others come after it.
        let gone = entries[0].as_ref().unwrap().path();
        fs::remove_file(&gone).unwrap();
        let mut listing = Listing::default();

        let read = read_folder(&folder, entries, &mut listing, &mut Vec::new());

        fs::remove_dir_all(&folder).unwrap();
        read.unwrap();
        assert_eq!(listing.videos.len(), 2);
        assert!(listing.videos.iter().all(|video| video.path != gone));
    }
}
