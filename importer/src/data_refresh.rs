//! Refresh each mapped company using UTC check dates.

use std::{fs, path::Path};

use anyhow::Result;
use chrono::{NaiveDate, Utc};

use crate::{
    archive, bank_collect,
    company_archive::read_json,
    data_collect,
    history::{FUNDAMENTAL_PEERS, YahooSymbolMap},
    shorts_collect,
    source::{GpwClient, KnfClient, YahooClient},
};

pub async fn refresh(directory: &Path) -> Result<()> {
    fs::create_dir_all(directory)?;
    let (market, banks) = tokio::join!(
        refresh_market_data(directory),
        bank_collect::refresh(directory, Utc::now().date_naive()),
    );
    if let Err(error) = banks {
        eprintln!("Bank fundamentals refresh: {error:#}");
    }
    market
}

async fn refresh_market_data(directory: &Path) -> Result<()> {
    let symbols = YahooSymbolMap::bundled()?;
    let gpw = GpwClient::new()?;
    let yahoo = YahooClient::new()?;
    let knf = KnfClient::new()?;
    let today = Utc::now().date_naive();
    let mut warnings = Vec::new();
    let files = archive::files(directory, &mut warnings)?;
    for warning in warnings {
        eprintln!("{}: {}", warning.source_file.display(), warning.reason);
    }
    let fundamentals = data_collect::latest_fundamentals(&files);
    let mut histories = data_collect::latest_histories(&files);
    let mut refreshed = 0;
    let mut failed = 0;
    let mut skipped = 0;
    let mut record = |code: &str, name: &str, result: Result<()>| match result {
        Ok(()) => refreshed += 1,
        Err(error) => {
            failed += 1;
            eprintln!("{code}: {name}: {error:#}");
        }
    };
    let instruments = symbols.instruments();
    let peers: Vec<_> = FUNDAMENTAL_PEERS
        .iter()
        .map(|peer| peer.instrument())
        .collect();
    for (instrument, ranked) in instruments
        .iter()
        .map(|instrument| (instrument, true))
        .chain(peers.iter().map(|instrument| (instrument, false)))
    {
        let previous = fundamentals
            .get(&instrument.code)
            .map(|(_, snapshot)| snapshot);
        let path = data_collect::fundamentals_check_path(directory, instrument);
        let last_check = match read_json::<NaiveDate>(&path) {
            Ok(date) => Some(date),
            Err(error) => {
                if !error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                {
                    eprintln!("{}: {error:#}", path.display());
                }
                None
            }
        };
        let report_day = previous.map(|snapshot| snapshot.fetched_at.date_naive());
        if (previous.is_some() && last_check == Some(today)) || report_day == Some(today) {
            skipped += 1;
        } else {
            eprintln!("{}: downloading fundamentals.json", instrument.code);
            record(
                &instrument.code,
                "fundamentals.json",
                data_collect::collect_fundamentals(&gpw, instrument, directory, previous).await,
            );
        }

        if !ranked {
            continue;
        }
        let saved = histories.remove(&instrument.code);
        if saved
            .as_ref()
            .and_then(data_collect::SavedHistory::full_fetch_day)
            == Some(today)
        {
            skipped += 1;
        } else {
            eprintln!("{}: downloading history.json", instrument.code);
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            record(
                &instrument.code,
                "history.json",
                data_collect::collect_history(
                    &yahoo,
                    symbols,
                    instrument,
                    directory,
                    saved,
                    Utc::now(),
                )
                .await,
            );
        }
    }
    if !instruments.is_empty() {
        eprintln!(
            "KNF: downloading the current register for {} companies",
            instruments.len()
        );
        let saved = shorts_collect::collect(&knf, &instruments, directory).await;
        refreshed += saved;
        failed += instruments.len() - saved;
    }
    eprintln!("Refresh finished: {refreshed} refreshed, {skipped} current, {failed} failed");
    Ok(())
}
