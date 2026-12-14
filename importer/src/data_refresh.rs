//! Refresh each mapped company using UTC check dates.

use std::{fs, path::Path};

use anyhow::Result;
use chrono::{NaiveDate, Utc};

use crate::{
    archive, bank_collect, data_collect,
    history::YahooSymbolMap,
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
    refresh_instruments(directory, symbols, gpw, yahoo, knf).await
}

fn last_report_check(path: &Path) -> Option<NaiveDate> {
    match archive::read_json::<NaiveDate>(path) {
        Ok(date) => Some(date),
        Err(error) => {
            if error
                .downcast_ref::<std::io::Error>()
                .is_none_or(|error| error.kind() != std::io::ErrorKind::NotFound)
            {
                eprintln!("{}: {error:#}", path.display());
            }
            None
        }
    }
}

async fn refresh_instruments(
    directory: &Path,
    symbols: &YahooSymbolMap,
    gpw: GpwClient,
    yahoo: YahooClient,
    knf: KnfClient,
) -> Result<()> {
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
    for instrument in &instruments {
        let previous = fundamentals
            .get(&instrument.code)
            .map(|(_, snapshot)| snapshot);
        let path = data_collect::fundamentals_check_path(directory, instrument);
        let last_check = last_report_check(&path);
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

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, Mutex},
    };

    use axum::{
        Router,
        extract::{Path, Query},
        http::StatusCode,
        routing::{get, post},
    };
    use tokio::net::TcpListener;

    use super::*;
    use crate::{company_archive::ArchiveIndex, page, source::local_clients};

    #[tokio::test]
    async fn failed_report_does_not_block_second_company_or_ranking_page() {
        let symbols = YahooSymbolMap::from_csv(concat!(
            "gpw_code,isin,name,yahoo_symbol\n",
            "PGE,PLPGER000010,PGE,PGE.WA\n",
            "KGHM,PLKGHM000017,KGHM,KGH.WA\n",
        ))
        .unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = requests.clone();
        let reports = get(
            move |Query(params): Query<HashMap<String, String>>| async move {
                let code = &params["code"];
                log.lock().unwrap().push(code.clone());
                match code.as_str() {
                    "KGHM" => (StatusCode::OK, include_str!("../tests/fixtures/kghm.html")),
                    _ => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
                }
            },
        );
        let prices = get(|Path(symbol): Path<String>| async move {
            include_str!("../tests/fixtures/yahoo_daily.json").replace("KGH.WA", &symbol)
        });
        let source = Router::new()
            .route("/reports", reports)
            .route("/prices/{symbol}", prices)
            .route(
                "/register",
                post(|| async { include_str!("../tests/fixtures/knf_empty.json") }),
            );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (gpw, yahoo, knf) =
            local_clients(&format!("http://{}", listener.local_addr().unwrap()));
        let mock = tokio::spawn(async move { axum::serve(listener, source).await.unwrap() });
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        refresh_instruments(root, &symbols, gpw, yahoo, knf)
            .await
            .unwrap();
        mock.abort();
        assert_eq!(*requests.lock().unwrap(), ["PGE", "PGE", "PGE", "KGHM"]);
        let errors = archive::find_files(root, "error.json", &mut vec![]).unwrap();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].to_string_lossy().contains("_PGE_fundamentals"));
        assert!(fs::read_to_string(&errors[0]).unwrap().contains("HTTP 503"));
        let (index, _) = ArchiveIndex::scan(root).unwrap();
        assert!(index.company("PGE").unwrap().fundamentals.is_empty());
        assert_eq!(index.company("KGHM").unwrap().fundamentals.len(), 1);
        let app = page::prepare_app(root.to_owned(), false).await.unwrap();
        assert_eq!(
            archive::find_files(root, "ranking.json", &mut vec![])
                .unwrap()
                .len(),
            1
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/KGHM", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let reply = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(url)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
        assert!(reply.text().await.unwrap().contains("24711000"));
        server.abort();
    }
}
