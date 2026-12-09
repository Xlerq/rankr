//! Offline combination of the existing three family scores.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;

use crate::{
    archive::SkippedFile,
    company_archive::{ArchiveIndex, read_json},
    gics_norms::FROZEN_ON,
    history::CALIBRATION_ONLY_CODES,
    model::ShortsSnapshot,
    scorecard, sentiment, storage,
};

/// Increment when scoring formulas, observation periods, thresholds or family weights change.
pub const SCORING_VERSION: &str = "v9-financials-four-metrics";

pub(crate) fn scoring_version(as_of: NaiveDate) -> &'static str {
    if as_of >= FROZEN_ON {
        SCORING_VERSION
    } else {
        "v3-bank-fundamentals"
    }
}

#[derive(Debug, Serialize)]
pub struct RankingRow {
    pub code: String,
    pub gics_sector: String,
    pub fundamental_score: Option<i8>,
    pub technical_score: Option<i8>,
    pub sentiment_score: Option<i8>,
    pub final_score: Option<i8>,
}

impl RankingRow {
    pub(crate) fn provisional_score(&self) -> Option<i8> {
        if self.sentiment_score.is_some() {
            return None;
        }
        Some(self.fundamental_score? + self.technical_score?)
    }
}

#[derive(Debug)]
pub struct Ranking {
    pub rows: Vec<RankingRow>,
    pub skipped: Vec<SkippedFile>,
}

/// Calculate and archive a ranking for the supplied UTC timestamp.
pub fn archive_snapshot(directory: &Path, computed_at: DateTime<Utc>) -> Result<Option<PathBuf>> {
    let (index, _) = ArchiveIndex::scan(directory)?;
    archive_index(directory, &index, computed_at)
}

pub(crate) fn archive_index(
    directory: &Path,
    index: &ArchiveIndex,
    computed_at: DateTime<Utc>,
) -> Result<Option<PathBuf>> {
    let ranking = rank_index(index, computed_at.date_naive());
    storage::save_ranking(directory, computed_at, &ranking.rows)
        .context("saving the ranking snapshot")
}

/// Join family scores by code. Sentiment uses the two ISO weeks ending at as_of;
/// the technical calculation uses only candles before as_of.
pub fn rank_directory(directory: &Path, as_of: NaiveDate) -> Result<Ranking> {
    let (index, _) = ArchiveIndex::scan(directory)?;
    Ok(rank_index(&index, as_of))
}

pub(crate) fn rank_index(index: &ArchiveIndex, as_of: NaiveDate) -> Ranking {
    let mut banks = index.banks.scores(as_of);
    let mut skipped = index.skipped.clone();
    let mut rows = Vec::new();
    for (code, files) in index.companies() {
        let Some(gics) = index.classifications.get(code) else {
            if CALIBRATION_ONLY_CODES.contains(&code.as_str()) {
                continue;
            }
            if let Some(source_file) = files
                .fundamentals
                .first()
                .or_else(|| files.histories.first())
                .or_else(|| files.shorts.first())
            {
                skipped.push(SkippedFile {
                    source_file: source_file.clone(),
                    reason: format!("missing GICS mapping for {code}"),
                });
            }
            continue;
        };
        if let Some(row) =
            scorecard::ranking_row(files, code, gics, banks.remove(code), as_of, &mut skipped)
        {
            rows.push(row);
        }
    }
    rows.sort_by(|left, right| {
        right
            .final_score
            .cmp(&left.final_score)
            .then_with(|| right.provisional_score().cmp(&left.provisional_score()))
            .then_with(|| left.code.cmp(&right.code))
    });
    Ranking { rows, skipped }
}

pub(crate) fn combine_scores(
    fundamental: Option<i8>,
    technical: Option<i8>,
    sentiment: Option<i8>,
) -> Option<i8> {
    Some(fundamental? + technical? + sentiment?)
}

/// Select the latest observation from each of the two scoring weeks.
pub(crate) fn shorts_pair(
    shorts: &[ShortsSnapshot],
    as_of: NaiveDate,
) -> (Option<ShortsSnapshot>, Option<ShortsSnapshot>) {
    let (newer, older) = sentiment::weekly_pair(shorts.iter(), as_of);
    (newer.cloned(), older.cloned())
}

/// Newest first, resolving equal fetch timestamps by lexical path.
pub(crate) fn read_shorts_files(
    files: &[PathBuf],
    code: &str,
    skipped: &mut Vec<SkippedFile>,
) -> Vec<ShortsSnapshot> {
    let mut snapshots = Vec::new();
    for path in files {
        let parsed = (|| {
            let snapshot: ShortsSnapshot = read_json(path).context("invalid shorts JSON")?;
            ensure!(
                snapshot.code == code && !snapshot.isin.trim().is_empty(),
                "unexpected company code or missing ISIN in shorts snapshot"
            );
            Ok::<_, anyhow::Error>(snapshot)
        })();
        match parsed {
            Ok(snapshot) => snapshots.push(snapshot),
            Err(error) => skipped.push(SkippedFile {
                source_file: path.clone(),
                reason: format!("{error:#}"),
            }),
        }
    }
    snapshots.sort_by_key(|snapshot| std::cmp::Reverse(snapshot.fetched_at));
    snapshots
}
