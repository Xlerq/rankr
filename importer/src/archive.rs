use std::{
    collections::BTreeMap,
    fs,
    io::{self, BufReader},
    path::{Path, PathBuf},
};

use anyhow::Context;
use chrono::{DateTime, Utc};

#[derive(Clone, Debug)]
pub struct SkippedFile {
    pub source_file: PathBuf,
    pub reason: String,
}

impl SkippedFile {
    pub(crate) fn new(path: impl Into<PathBuf>, error: impl std::fmt::Display) -> Self {
        Self {
            source_file: path.into(),
            reason: format!("{error:#}"),
        }
    }
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let file = fs::File::open(path).context("opening archive file")?;
    serde_json::from_reader(BufReader::new(file)).context("decoding JSON")
}

/// Return matching files in path order. An unreadable root is fatal, while
/// individual file and subdirectory errors are reported in `skipped`.
pub fn find_files(
    directory: &Path,
    name: &str,
    skipped: &mut Vec<SkippedFile>,
) -> io::Result<Vec<PathBuf>> {
    let mut paths = files(directory, skipped)?;
    paths.retain(|path| path.file_name().is_some_and(|filename| filename == name));
    Ok(paths)
}

pub(crate) fn files(directory: &Path, skipped: &mut Vec<SkippedFile>) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    scan(directory, &mut paths, skipped)?;
    paths.sort();
    Ok(paths)
}

fn scan(
    directory: &Path,
    paths: &mut Vec<PathBuf>,
    skipped: &mut Vec<SkippedFile>,
) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                skipped.push(SkippedFile::new(directory, error));
                continue;
            }
        };
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_file() => paths.push(path),
            Ok(kind) if kind.is_dir() => {
                if let Err(error) = scan(&path, paths, skipped) {
                    skipped.push(SkippedFile::new(path, error));
                }
            }
            Ok(_) => {} // Do not follow symlinks outside the archive.
            Err(error) => skipped.push(SkippedFile::new(path, error)),
        }
    }
    Ok(())
}

/// Paths are sorted, so equal fetch timestamps keep the first lexical path.
pub(crate) fn latest_by_company<T>(
    paths: impl IntoIterator<Item = PathBuf>,
    skipped: &mut Vec<SkippedFile>,
    read: impl Fn(&Path) -> anyhow::Result<T>,
    identity: impl Fn(&T) -> (&str, DateTime<Utc>),
) -> BTreeMap<String, (PathBuf, T)> {
    let mut selected = BTreeMap::<String, (PathBuf, T)>::new();
    for path in paths {
        let value = match read(&path) {
            Ok(value) => value,
            Err(error) => {
                skipped.push(SkippedFile::new(path, error));
                continue;
            }
        };
        let (code, fetched_at) = identity(&value);
        if selected
            .get(code)
            .is_none_or(|(_, current)| fetched_at > identity(current).1)
        {
            selected.insert(code.to_owned(), (path, value));
        }
    }
    selected
}
