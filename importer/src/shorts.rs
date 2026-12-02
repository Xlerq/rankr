//! Pure parsing of the current KNF register. No network, storage or scoring.

use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use scraper::Html;
use serde::Deserialize;

use crate::model::{RawDocument, ShortPosition, Source};

#[derive(Debug)]
pub struct ShortsPage {
    pub total: usize,
    pub records_count: usize,
    pub positions: BTreeMap<String, Vec<ShortPosition>>,
}

#[derive(Deserialize)]
struct Response {
    status: String,
    total: usize,
    records: Vec<Record>,
}

#[derive(Deserialize)]
struct Record {
    #[serde(rename = "ISIN")]
    isin: String,
    #[serde(rename = "HOLDER_FULL_NAME")]
    holder: String,
    #[serde(rename = "NET_SHORT_POSITION_O")]
    percent: Decimal,
    #[serde(rename = "POSITION_DATE")]
    position_date: NaiveDate,
    #[serde(rename = "MODIFY_DATE")]
    modify_date: NaiveDate,
}

/// Parse one page, retaining its row count for pagination before deduplication.
pub fn parse_page(raw: &RawDocument) -> Result<ShortsPage> {
    ensure!(
        (200..300).contains(&raw.http_status),
        "HTTP {}; response does not contain a successful KNF page",
        raw.http_status
    );
    ensure!(
        raw.source == Source::KnfShorts,
        "expected a KNF short-position response"
    );
    let response: Response = serde_json::from_str(&raw.body).context("invalid KNF JSON")?;
    ensure!(response.status == "success", "KNF status is not success");
    let records_count = response.records.len();
    ensure!(
        records_count <= response.total && (response.total == 0 || records_count > 0),
        "inconsistent KNF total and records"
    );

    let mut positions = BTreeMap::<String, Vec<ShortPosition>>::new();
    for record in response.records {
        // KNF returns HTML entities such as &amp; in holder names.
        let holder = Html::parse_fragment(&record.holder)
            .root_element()
            .text()
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let isin = record.isin.trim();
        ensure!(
            !isin.is_empty() && !holder.is_empty() && record.percent >= Decimal::ZERO,
            "empty ISIN or holder, or negative KNF position"
        );
        positions
            .entry(isin.to_owned())
            .or_default()
            .push(ShortPosition {
                holder,
                net_short_position_percent: record.percent,
                position_date: record.position_date,
                modify_date: record.modify_date,
            });
    }
    Ok(ShortsPage {
        total: response.total,
        records_count,
        positions,
    })
}

/// Select the latest position per holder, then the latest correction of that date.
/// Older reports of the same position must never be added together.
pub fn latest_positions(positions: Vec<ShortPosition>) -> Vec<ShortPosition> {
    let mut latest: BTreeMap<String, ShortPosition> = BTreeMap::new();
    for position in positions {
        let key = position.holder.to_uppercase();
        if let Some(previous) = latest.get(&key)
            && (previous.position_date, previous.modify_date)
                >= (position.position_date, position.modify_date)
        {
            continue;
        }
        latest.insert(key, position);
    }
    latest.into_values().collect()
}
