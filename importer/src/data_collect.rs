//! Per-company fundamentals and daily history collection.

use std::{
    collections::BTreeMap,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};

use crate::{
    history::{YahooSymbolMap, parse_history_document},
    model::{DailyPriceHistory, Instrument, is_placeholder_candle},
    parser::parse_document,
    source::{GpwClient, YahooClient},
    storage::{archive_raw, replace_history},
};

pub async fn collect_fundamentals(
    client: &GpwClient,
    instrument: &Instrument,
    output: &Path,
) -> Result<()> {
    let raw = client.fetch_fundamentals(instrument).await?;
    let archived = archive_raw(output, &raw).context("archiving raw response")?;
    let parsed = match parse_document(&raw) {
        Ok(parsed) => parsed,
        Err(error) => {
            archived.save_error(&format!("{error:#}"))?;
            return Err(anyhow::Error::new(error)
                .context(format!("saved response: {}", archived.raw_path().display())));
        }
    };
    let path = archived.save_snapshot(&parsed)?;
    eprintln!(
        "{}: {} -> {}",
        instrument.code,
        parsed.fundamentals.report_period,
        path.display()
    );
    Ok(())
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
    let mut selected: BTreeMap<String, SavedHistory> = BTreeMap::new();
    // The file list is sorted: tied fetched_at values keep the first lexical path,
    // as in the ranking's existing history selection.
    for path in files {
        if path.file_name().is_none_or(|name| name != "history.json") {
            continue;
        }
        let history = match read_history(path) {
            Ok(history) => history,
            Err(error) => {
                eprintln!("{}: {error:#}", path.display());
                continue;
            }
        };
        let code = history.instrument.code.clone();
        if selected
            .get(&code)
            .is_some_and(|current| current.history.fetched_at >= history.fetched_at)
        {
            continue;
        }
        selected.insert(
            code,
            SavedHistory {
                path: path.clone(),
                history,
            },
        );
    }
    selected
}

fn read_history(path: &Path) -> Result<DailyPriceHistory> {
    let reader = BufReader::new(File::open(path)?);
    let mut history: DailyPriceHistory = serde_json::from_reader(reader)?;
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
        .and_then(|history| {
            if let Some(saved) = &saved {
                ensure!(
                    saved.history.candles.iter().all(|candle| history
                        .candles
                        .binary_search_by_key(&candle.date, |new| new.date)
                        .is_ok()),
                    "full Yahoo response is missing previously saved sessions"
                );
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
