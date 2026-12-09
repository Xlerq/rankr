//! Index archive paths once, so a company request opens only its own source files.

use std::{
    collections::BTreeMap,
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
};

use anyhow::Context;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Deserializer, de::Error};

use crate::{
    archive::{self, SkippedFile},
    bank_fundamentals::BankReports,
    history::{GicsEntry, gics_map},
    ranking::combine_scores,
};

#[derive(Clone, Debug)]
pub(crate) struct SavedScore {
    pub date: NaiveDate,
    pub score: Option<i8>,
}

#[derive(Default)]
pub(crate) struct CompanyFiles {
    pub fundamentals: Vec<PathBuf>,
    pub histories: Vec<PathBuf>,
    pub shorts: Vec<PathBuf>,
    pub scores: Vec<SavedScore>,
}

pub(crate) struct ArchiveIndex {
    companies: BTreeMap<String, CompanyFiles>,
    pub banks: BankReports,
    pub classifications: &'static BTreeMap<String, GicsEntry>,
    pub skipped: Vec<SkippedFile>,
}

#[derive(Deserialize)]
pub(crate) struct CompanyCode {
    pub code: String,
}

#[derive(Deserialize)]
struct Identity {
    code: Option<String>,
    instrument: Option<CompanyCode>,
}

#[derive(Deserialize)]
struct RankingRowSnapshot {
    code: String,
    final_score: Option<i8>,
    technical_score: Option<i8>,
    sentiment_score: Option<i8>,
}

#[derive(Deserialize)]
pub(crate) struct RankingSnapshot {
    computed_at: DateTime<Utc>,
    #[serde(deserialize_with = "ranking_date")]
    as_of: NaiveDate,
    scoring_version: Option<String>,
    rows: Vec<RankingRowSnapshot>,
}

fn ranking_date<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NaiveDate, D::Error> {
    let value = String::deserialize(deserializer)?;
    // SurrealDB can return a date-only JSON string as a UTC timestamp.
    value
        .parse()
        .or_else(|_| {
            value
                .parse::<DateTime<Utc>>()
                .map(|timestamp| timestamp.date_naive())
        })
        .map_err(D::Error::custom)
}

impl ArchiveIndex {
    #[cfg(test)]
    pub fn read(directory: &Path) -> io::Result<Self> {
        let (mut index, rankings) = Self::scan(directory)?;
        let _ = index.load_scores(rankings);
        Ok(index)
    }

    pub fn scan(directory: &Path) -> io::Result<(Self, Vec<PathBuf>)> {
        let classifications = gics_map().map_err(io::Error::other)?;
        let mut index = Self {
            companies: BTreeMap::new(),
            banks: BankReports::load(directory, classifications).map_err(io::Error::other)?,
            classifications,
            skipped: Vec::new(),
        };
        let mut rankings = Vec::new();
        for path in archive::files(directory, &mut index.skipped)? {
            let name = match path.file_name().and_then(|name| name.to_str()) {
                Some("ranking.json") => {
                    rankings.push(path);
                    continue;
                }
                Some(name @ ("fundamentals.json" | "history.json" | "shorts.json")) => name,
                _ => continue,
            };
            let code = match named_code(&path) {
                Some(code) => code,
                None => match read_json::<Identity>(&path) {
                    Ok(identity) => match identity
                        .code
                        .or_else(|| identity.instrument.map(|i| i.code))
                    {
                        Some(code) if !code.trim().is_empty() => code,
                        _ => {
                            index.skipped.push(SkippedFile {
                                reason: "missing company code".into(),
                                source_file: path,
                            });
                            continue;
                        }
                    },
                    Err(error) => {
                        index.skipped.push(SkippedFile {
                            reason: format!(
                                "invalid {} JSON: {error:#}",
                                name.trim_end_matches(".json")
                            ),
                            source_file: path,
                        });
                        continue;
                    }
                },
            };
            let company = index.companies.entry(code).or_default();
            match name {
                "fundamentals.json" => company.fundamentals.push(path),
                "history.json" => company.histories.push(path),
                _ => company.shorts.push(path),
            }
        }
        Ok((index, rankings))
    }

    pub fn company(&self, code: &str) -> Option<&CompanyFiles> {
        self.companies.get(code)
    }

    pub fn companies(&self) -> impl Iterator<Item = (&String, &CompanyFiles)> {
        self.companies.iter()
    }

    pub fn load_scores(&mut self, mut paths: Vec<PathBuf>) -> Option<NaiveDate> {
        paths.sort();
        let mut snapshots = Vec::new();
        for path in paths {
            match read_json(&path) {
                Ok(snapshot) => snapshots.push(snapshot),
                Err(error) => self.skipped.push(SkippedFile {
                    source_file: path,
                    reason: format!("invalid ranking JSON: {error:#}"),
                }),
            }
        }
        self.load_snapshots(snapshots)
    }

    pub fn load_snapshots(&mut self, snapshots: Vec<RankingSnapshot>) -> Option<NaiveDate> {
        let mut daily = BTreeMap::<(String, NaiveDate), (DateTime<Utc>, Option<i8>)>::new();
        let mut bank_scores = BTreeMap::new();
        let mut latest_date = None;
        for snapshot in snapshots {
            latest_date = latest_date.max(Some(snapshot.as_of));
            let reconstructed = if matches!(
                snapshot.scoring_version.as_deref(),
                Some("v1" | "v2-weekly-sentiment")
            ) {
                Some(
                    bank_scores
                        .entry(snapshot.as_of)
                        .or_insert_with(|| self.banks.scores(snapshot.as_of)),
                )
            } else {
                None
            };
            for row in snapshot.rows {
                // Reuse the two historical family scores. The original snapshots stay intact.
                let score = if let Some(bank) = reconstructed
                    .as_ref()
                    .and_then(|banks| banks.get(&row.code))
                {
                    combine_scores(Some(bank.total()), row.technical_score, row.sentiment_score)
                } else {
                    row.final_score
                };
                let entry = daily
                    .entry((row.code, snapshot.as_of))
                    .or_insert((snapshot.computed_at, score));
                // Multiple runs on one UTC day: display that day's latest saved observation.
                // A later null replaces an earlier score; it must not become a zero bar.
                if snapshot.computed_at > entry.0 {
                    *entry = (snapshot.computed_at, score);
                }
            }
        }
        for ((code, date), (_, score)) in daily {
            self.companies
                .entry(code)
                .or_default()
                .scores
                .push(SavedScore { date, score });
        }
        latest_date
    }
}

fn named_code(path: &Path) -> Option<String> {
    let parent = path.parent()?;
    let name = parent.file_name()?.to_str()?;
    let kind = path.file_stem()?.to_str()?;
    if kind == "shorts"
        && let Some(batch) = parent
            .parent()
            .and_then(Path::file_name)
            .and_then(|name| name.to_str())
        && let Some((date, suffix)) = batch.split_once('_')
        && (suffix == "shorts" || suffix.starts_with("shorts_"))
        && NaiveDate::parse_from_str(date, "%Y-%m-%d").is_ok()
    {
        return Some(name.to_owned());
    }
    let (date, rest) = name.split_once('_')?;
    NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
    let (code, archive_kind) = rest.split_once('_')?;
    if code.is_empty() || archive_kind.split('_').next()? != kind {
        return None;
    }
    Some(code.to_owned())
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> anyhow::Result<T> {
    let file = File::open(path).context("opening archive file")?;
    serde_json::from_reader(BufReader::new(file)).context("decoding JSON")
}
