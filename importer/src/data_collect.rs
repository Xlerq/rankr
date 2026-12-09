//! Per-company fundamentals and daily history collection.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};

use crate::{
    archive::{SkippedFile, latest_by_company},
    company_archive::read_json,
    history::{YahooSymbolMap, parse_history_document},
    model::{
        DailyPriceHistory, FundamentalSnapshot, Instrument, RawDocument, is_placeholder_candle,
    },
    parser::parse_document,
    price_repairs::verified_pzu_candles,
    source::{GpwClient, YahooClient},
    storage::{archive_raw, replace_history, replace_json},
};

pub(crate) async fn collect_fundamentals(
    client: &GpwClient,
    instrument: &Instrument,
    output: &Path,
    previous: Option<&FundamentalSnapshot>,
) -> Result<()> {
    let raw = client.fetch_fundamentals(instrument).await?;
    save_fundamentals(output, &raw, previous)
}

fn save_fundamentals(
    output: &Path,
    raw: &RawDocument,
    previous: Option<&FundamentalSnapshot>,
) -> Result<()> {
    let parsed = match parse_document(raw) {
        Ok(parsed) => parsed,
        Err(error) => {
            let archived = archive_raw(output, raw).context("archiving raw response")?;
            archived.save_error(&format!("{error:#}"))?;
            return Err(anyhow::Error::new(error)
                .context(format!("saved response: {}", archived.raw_path().display())));
        }
    };
    if previous.is_some_and(|snapshot| {
        snapshot.instrument.isin == parsed.instrument.isin
            && snapshot.fundamentals == parsed.fundamentals
    }) {
        let path = fundamentals_check_path(output, &parsed.instrument);
        fs::create_dir_all(path.parent().expect("check directory"))?;
        replace_json(&path, &parsed.fetched_at.date_naive())?;
        eprintln!("{}: fundamentals unchanged", parsed.instrument.code);
        return Ok(());
    }

    let path = archive_raw(output, raw)?.save_snapshot(&parsed)?;
    eprintln!(
        "{}: {} -> {}",
        parsed.instrument.code,
        parsed.fundamentals.report_period,
        path.display()
    );
    Ok(())
}

pub(crate) fn fundamentals_check_path(output: &Path, instrument: &Instrument) -> PathBuf {
    output
        .join("fundamentals_checks")
        .join(format!("{}.json", instrument.code))
}

pub(crate) fn latest_fundamentals(
    files: &[PathBuf],
) -> BTreeMap<String, (PathBuf, FundamentalSnapshot)> {
    latest_archives(
        files,
        "fundamentals.json",
        read_json,
        |snapshot: &FundamentalSnapshot| (&snapshot.instrument.code, snapshot.fetched_at),
    )
}

pub(crate) struct SavedHistory {
    pub path: PathBuf,
    pub history: DailyPriceHistory,
}

impl SavedHistory {
    pub fn full_fetch_day(&self) -> Option<chrono::NaiveDate> {
        // Older versions also stored a fetch date for incremental responses.
        let url = reqwest::Url::parse(&self.history.source_url).ok()?;
        url.query_pairs()
            .any(|(key, value)| key == "period1" && value == "0")
            .then(|| self.history.fetched_at.date_naive())
    }
}

pub(crate) fn latest_histories(files: &[PathBuf]) -> BTreeMap<String, SavedHistory> {
    latest_archives(
        files,
        "history.json",
        read_history,
        |history: &DailyPriceHistory| (&history.instrument.code, history.fetched_at),
    )
    .into_iter()
    .map(|(code, (path, history))| (code, SavedHistory { path, history }))
    .collect()
}

fn latest_archives<T>(
    files: &[PathBuf],
    name: &str,
    read: impl Fn(&Path) -> Result<T>,
    identity: impl Fn(&T) -> (&str, DateTime<Utc>),
) -> BTreeMap<String, (PathBuf, T)> {
    let paths = files
        .iter()
        .filter(|path| path.file_name().is_some_and(|filename| filename == name))
        .cloned();
    let mut skipped: Vec<SkippedFile> = Vec::new();
    let result = latest_by_company(paths, &mut skipped, read, identity);
    for skipped in skipped {
        eprintln!("{}: {}", skipped.source_file.display(), skipped.reason);
    }
    result
}

fn read_history(path: &Path) -> Result<DailyPriceHistory> {
    let mut history: DailyPriceHistory = read_json(path)?;
    // Compare coverage using actual sessions from legacy archives.
    history.candles.retain(|candle| {
        !is_placeholder_candle(
            [candle.open, candle.high, candle.low, candle.close].map(Some),
            Some(candle.volume),
        )
    });
    Ok(history)
}

pub(crate) async fn collect_history(
    client: &YahooClient,
    symbols: &YahooSymbolMap,
    instrument: &Instrument,
    output: &Path,
    saved: Option<SavedHistory>,
    now: DateTime<Utc>,
) -> Result<()> {
    let symbol = symbols.symbol_for(instrument)?;
    if let Some(saved) = &saved {
        ensure!(
            saved.history.instrument.isin == instrument.isin && saved.history.symbol == symbol,
            "stored history does not match {} ({})",
            instrument.code,
            instrument.isin
        );
    }

    let raw = client.fetch_history(instrument, symbol, now).await?;
    let parsed = parse_history_document(&raw)
        .map_err(anyhow::Error::new)
        .and_then(|mut history| {
            if let Some(saved) = &saved {
                let missing: Vec<_> = saved
                    .history
                    .candles
                    .iter()
                    .filter(|candle| {
                        history
                            .candles
                            .binary_search_by_key(&candle.date, |new| new.date)
                            .is_err()
                    })
                    .collect();
                if !missing.is_empty() {
                    // Keep original Yahoo candles for the dates affected by the verified feed issue.
                    ensure!(
                        instrument.code == "PZU"
                            && history.currency == "PLN"
                            && saved.history.currency == "PLN",
                        "full Yahoo response is missing previously saved sessions"
                    );
                    ensure!(
                        missing.iter().all(|candle| verified_pzu_candles()
                            .binary_search_by_key(&candle.date, |repair| repair.date)
                            .is_ok()),
                        "full Yahoo response is missing previously saved sessions"
                    );
                    history.candles.extend(missing.into_iter().cloned());
                    history.candles.sort_unstable_by_key(|candle| candle.date);
                }
            }
            Ok(history)
        });
    let history = match parsed {
        Ok(history) => history,
        Err(error) => {
            let archived = archive_raw(output, &raw)?;
            archived.save_error(&error.to_string())?;
            return Err(error.context(format!("saved response: {}", archived.raw_path().display())));
        }
    };
    let path = if let Some(saved) = saved {
        replace_history(&saved.path, &history)?;
        saved.path
    } else {
        archive_raw(output, &raw)?.save_history(&history)?
    };
    eprintln!(
        "{}: refreshed {} daily candles -> {}",
        instrument.code,
        history.candles.len(),
        path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{archive::files, model::Source};
    use chrono::Duration;

    #[test]
    fn unchanged_fundamentals_record_the_check_without_copying_the_report() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let instrument = YahooSymbolMap::bundled()
            .unwrap()
            .instrument("KGHM")
            .unwrap();
        let mut raw = RawDocument {
            source: Source::GpwNotoria,
            instrument: Some(instrument.clone()),
            fetched_at: "2026-10-28T12:00:00Z".parse().unwrap(),
            url: "https://example.invalid".into(),
            http_status: 200,
            body: include_str!("../tests/fixtures/kghm.html").into(),
        };
        save_fundamentals(root, &raw, None).unwrap();

        let original = parse_document(&raw).unwrap();
        raw.fetched_at += Duration::days(1);
        save_fundamentals(root, &raw, Some(&original)).unwrap();
        let check: chrono::NaiveDate =
            read_json(&fundamentals_check_path(root, &instrument)).unwrap();
        assert_eq!(check, raw.fetched_at.date_naive());
        assert_eq!(files(root, &mut Vec::new()).unwrap().len(), 3); // raw, report, check

        raw.fetched_at += Duration::days(1);
        raw.body = include_str!("../tests/fixtures/11bit_gpw_notoria_sample.html").into();
        save_fundamentals(root, &raw, Some(&original)).unwrap();
        let paths = files(root, &mut Vec::new()).unwrap();
        assert_eq!(paths.len(), 5);
        assert_eq!(
            latest_fundamentals(&paths)["KGHM"].1.fetched_at,
            raw.fetched_at
        );
    }
}
