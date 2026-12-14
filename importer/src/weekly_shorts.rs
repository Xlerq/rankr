//! Weekly board and sentiment use the same ISO weeks and archived observations.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;

use crate::{company_archive::ArchiveIndex, model::ShortsSnapshot, sentiment};

pub(crate) struct ShortTotal {
    pub fetched_at: DateTime<Utc>,
    /// KNF reports percentages, so 0.83 means 0.83%.
    pub total: Decimal,
}

pub(crate) fn group(
    totals: impl IntoIterator<Item = ShortTotal>,
) -> BTreeMap<NaiveDate, ShortTotal> {
    let mut weekly = BTreeMap::<NaiveDate, ShortTotal>::new();
    for reading in totals {
        let week = sentiment::week_start(reading.fetched_at.date_naive());
        if weekly
            .get(&week)
            .is_none_or(|old| reading.fetched_at >= old.fetched_at)
        {
            weekly.insert(week, reading);
        }
    }
    weekly
}

pub(crate) struct BoardRow {
    pub code: String,
    pub weekly: BTreeMap<NaiveDate, ShortTotal>,
    pub sentiment_score: Option<i8>,
    pub change: Option<WeeklyChange>,
}

pub(crate) struct WeeklyChange {
    pub previous_total: Decimal,
    pub absolute: Decimal,
    /// Ratio to the previous total. Undefined when that total is zero.
    pub relative: Option<Decimal>,
}

pub(crate) struct KnfBoard {
    pub weeks: Vec<NaiveDate>,
    pub rows: Vec<BoardRow>,
}

fn board_row(code: &str, snapshots: &[ShortsSnapshot], as_of: NaiveDate) -> BoardRow {
    let (newer, older) = sentiment::weekly_pair(snapshots.iter(), as_of);
    let sentiment_score = sentiment::score(older, newer);
    let change = older
        .zip(newer)
        .filter(|_| sentiment_score.is_some())
        .map(|(older, newer)| {
            let previous_total = sentiment::total(older);
            let absolute = sentiment::total(newer) - previous_total;
            WeeklyChange {
                previous_total,
                absolute,
                relative: absolute.checked_div(previous_total),
            }
        });
    let totals = snapshots
        .iter()
        .rev()
        .filter(|snapshot| snapshot.fetched_at.date_naive() <= as_of)
        .map(|snapshot| ShortTotal {
            fetched_at: snapshot.fetched_at,
            total: sentiment::total(snapshot),
        });
    BoardRow {
        code: code.to_owned(),
        weekly: group(totals),
        sentiment_score,
        change,
    }
}

pub(crate) fn board(index: &ArchiveIndex, codes: &[String], as_of: NaiveDate) -> KnfBoard {
    let mut weeks = BTreeSet::new();
    let mut rows = Vec::with_capacity(codes.len());
    for code in codes {
        let snapshots = index
            .company(code)
            .map(|files| files.shorts_snapshots(code, &mut Vec::new()))
            .unwrap_or_default();
        let row = board_row(code, &snapshots, as_of);
        weeks.extend(row.weekly.keys().copied());
        rows.push(row);
    }
    KnfBoard {
        weeks: weeks.into_iter().collect(),
        rows,
    }
}
