use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};

#[derive(Clone, Debug)]
pub struct SkippedFile {
    pub source_file: PathBuf,
    pub reason: String,
}

pub fn find_files(
    directory: &Path,
    name: &str,
    skipped: &mut Vec<SkippedFile>,
) -> io::Result<Vec<PathBuf>> {
    Ok(files(directory, skipped)?
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|filename| filename == name))
        .collect())
}

pub(crate) fn files(directory: &Path, skipped: &mut Vec<SkippedFile>) -> io::Result<Vec<PathBuf>> {
    let mut files = scan(directory, skipped)?;
    files.sort();
    Ok(files)
}

fn scan(directory: &Path, skipped: &mut Vec<SkippedFile>) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                skipped.push(SkippedFile {
                    source_file: directory.to_path_buf(),
                    reason: error.to_string(),
                });
                continue;
            }
        };
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(error) => {
                skipped.push(SkippedFile {
                    source_file: path,
                    reason: error.to_string(),
                });
                continue;
            }
        };
        if file_type.is_dir() {
            match scan(&path, skipped) {
                Ok(found) => files.extend(found),
                Err(error) => skipped.push(SkippedFile {
                    source_file: path,
                    reason: error.to_string(),
                }),
            }
        } else if file_type.is_file() {
            files.push(path);
        }
    }
    Ok(files)
}

/// Paths are sorted, so equal fetch timestamps keep the first lexical path.
pub(crate) fn latest_by_company<T>(
    paths: impl IntoIterator<Item = PathBuf>,
    skipped: &mut Vec<SkippedFile>,
    read: impl Fn(&Path) -> anyhow::Result<T>,
    identity: impl Fn(&T) -> (&str, DateTime<Utc>),
) -> BTreeMap<String, (PathBuf, T)> {
    latest_eligible_by_company(paths, skipped, read, identity, |_| true)
}

pub(crate) fn latest_eligible_by_company<T>(
    paths: impl IntoIterator<Item = PathBuf>,
    skipped: &mut Vec<SkippedFile>,
    read: impl Fn(&Path) -> anyhow::Result<T>,
    identity: impl Fn(&T) -> (&str, DateTime<Utc>),
    eligible: impl Fn(&T) -> bool,
) -> BTreeMap<String, (PathBuf, T)> {
    let mut selected = BTreeMap::<String, (PathBuf, T)>::new();
    for path in paths {
        let value = match read(&path) {
            Ok(value) => value,
            Err(error) => {
                skipped.push(SkippedFile {
                    source_file: path,
                    reason: format!("{error:#}"),
                });
                continue;
            }
        };
        if !eligible(&value) {
            continue;
        }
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
