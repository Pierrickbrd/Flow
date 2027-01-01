//! The images of the works, on the disk in `images/`, under the names TMDB gives them.

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

use crate::tmdb::is_image_name;

#[derive(Clone)]
pub struct Images(PathBuf);

impl Images {
    /// `data` is the folder of the server.
    pub fn new(data: &Path) -> Self {
        Self(data.join("images"))
    }

    /// `None` for what is not the name of an image: nothing else becomes a path.
    pub fn path(&self, name: &str) -> Option<PathBuf> {
        is_image_name(name).then(|| self.0.join(name))
    }

    /// When it was fetched, if it is there.
    pub fn fetched_at(&self, name: &str) -> Option<i64> {
        let found = self.path(name)?.metadata().ok()?;
        found.is_file().then(|| found.mtime())
    }

    /// Whole or not at all: written apart, then renamed. One writer at a time. The file is
    /// dated `now`, which its age is counted from.
    pub fn save(&self, name: &str, bytes: &[u8], now: i64) -> io::Result<()> {
        let path = self.path(name).ok_or(io::ErrorKind::InvalidInput)?;
        fs::create_dir_all(&self.0)?;
        let part = self.0.join(format!(".{name}.part"));
        let mut file = File::create(&part)?;
        file.write_all(bytes)?;
        file.set_modified(UNIX_EPOCH + Duration::from_secs(now.try_into().unwrap_or(0)))?;
        // Without it a power cut may leave the new name on a file still empty.
        file.sync_all()?;
        fs::rename(part, path)
    }

    /// Removes the other images, those half written among them, and those fetched before
    /// `oldest`. What this never writes is left alone.
    pub fn keep_only(&self, wanted: &BTreeSet<&str>, oldest: i64) -> io::Result<()> {
        let entries = match fs::read_dir(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| is_written_here(name)) else {
                continue;
            };
            let found = entry.metadata()?;
            let kept = wanted.contains(name) && found.mtime() >= oldest;
            if !kept && !found.is_dir() {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }
}

/// An image, or one half written.
fn is_written_here(name: &str) -> bool {
    let part = name
        .strip_prefix('.')
        .and_then(|name| name.strip_suffix(".part"));
    is_image_name(part.unwrap_or(name))
}
