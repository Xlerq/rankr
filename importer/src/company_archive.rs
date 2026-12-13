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
    ranking::SCORING_VERSION,
};

pub(crate) const RECALCULATED_SCORES: &str = include_str!("../../data/recalculated_scores.json");

#[derive(Clone, Debug)]
pub(crate) struct SavedScore {
    pub date: NaiveDate,
    pub score: Option<i8>,
    pub reconstructed: bool,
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
}

#[derive(Deserialize)]
struct RankingSnapshot {
    computed_at: DateTime<Utc>,
    #[serde(deserialize_with = "ranking_date")]
    as_of: NaiveDate,
    scoring_version: Option<String>,
    rows: Vec<RankingRowSnapshot>,
}

#[derive(Deserialize)]
struct RecalculatedHistory {
    scoring_version: String,
    through: NaiveDate,
    rankings: Vec<RecalculatedRanking>,
}

#[derive(Deserialize)]
struct RecalculatedRanking {
    as_of: NaiveDate,
    rows: Vec<RecalculatedScore>,
}

#[derive(Deserialize)]
struct RecalculatedScore {
    code: String,
    final_score: Option<i8>,
}

fn ranking_date<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NaiveDate, D::Error> {
    let value = String::deserialize(deserializer)?;
    // Accept date-only values and UTC timestamps when reading archived files.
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
        let _ = index.load_scores(rankings, None);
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

    pub fn load_scores(
        &mut self,
        mut paths: Vec<PathBuf>,
        recalculated_scores: Option<&str>,
    ) -> Option<NaiveDate> {
        paths.sort();
        let mut current = BTreeMap::new();
        let mut latest_date = None;
        for path in paths {
            let snapshot: RankingSnapshot = match read_json(&path) {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    self.skipped.push(SkippedFile {
                        source_file: path,
                        reason: format!("invalid ranking JSON: {error:#}"),
                    });
                    continue;
                }
            };
            latest_date = latest_date.max(Some(snapshot.as_of));
            if snapshot.scoring_version.as_deref() != Some(SCORING_VERSION)
                || snapshot.computed_at.date_naive() != snapshot.as_of
            {
                continue;
            }
            for row in snapshot.rows {
                // Multiple runs on one UTC day: display that day's latest saved observation.
                // A later null replaces an earlier score; it must not become a zero bar.
                let entry = current
                    .entry((row.code, snapshot.as_of))
                    .or_insert((snapshot.computed_at, row.final_score));
                if snapshot.computed_at > entry.0 {
                    *entry = (snapshot.computed_at, row.final_score);
                }
            }
        }
        let mut scores = BTreeMap::new();
        let history = recalculated_scores
            .map(|json| {
                serde_json::from_str::<RecalculatedHistory>(json)
                    .expect("valid recalculated score data")
            })
            .filter(|history| history.scoring_version == SCORING_VERSION);
        if let Some(history) = history {
            for ranking in history.rankings {
                if ranking.as_of > history.through {
                    continue;
                }
                for row in ranking.rows {
                    scores.insert((row.code, ranking.as_of), (row.final_score, true));
                }
            }
            latest_date = latest_date.max(scores.keys().map(|(_, date)| *date).max());
        }
        // Keep one observation per day. A same-day original, even a null, takes precedence.
        scores.extend(
            current
                .into_iter()
                .map(|(key, (_, score))| (key, (score, false))),
        );
        for ((code, date), (score, reconstructed)) in scores {
            if self.classifications.contains_key(&code) {
                self.companies
                    .entry(code)
                    .or_default()
                    .scores
                    .push(SavedScore {
                        date,
                        score,
                        reconstructed,
                    });
            }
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
