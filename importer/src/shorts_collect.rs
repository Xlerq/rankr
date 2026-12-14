//! Fetch, archive and parse each page of the KNF register once.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};

use crate::{
    model::{Instrument, RawDocument, ShortsSnapshot},
    shorts::{ShortsPage, latest_positions, parse_page},
    source::KnfClient,
    storage::{ArchivedFetch, archive_raw},
};

pub async fn collect(client: &KnfClient, instruments: &[Instrument], output: &Path) -> usize {
    collect_with(instruments, output, async |offset| {
        Ok(client.fetch_shorts(offset).await?)
    })
    .await
}

async fn collect_with(
    instruments: &[Instrument],
    output: &Path,
    fetch: impl AsyncFnMut(usize) -> Result<RawDocument>,
) -> usize {
    match collect_register(instruments, output, fetch).await {
        Ok(saved) => saved,
        Err(error) => {
            eprintln!("KNF: {error:#}");
            0
        }
    }
}

async fn collect_register(
    instruments: &[Instrument],
    output: &Path,
    mut fetch: impl AsyncFnMut(usize) -> Result<RawDocument>,
) -> Result<usize> {
    let mut raw = fetch(0).await.context("fetching KNF register")?;
    raw.instrument = None;
    let archived = archive_raw(output, &raw).context("archiving KNF response")?;
    let (mut register, fetched_at) = match read_register(raw, &archived, fetch).await {
        Ok(data) => data,
        Err(error) => {
            archived.save_error(&format!("{error:#}"))?;
            return Err(error.context(format!("saved response: {}", archived.raw_path().display())));
        }
    };
    let mut saved = 0;
    for instrument in instruments {
        let snapshot = ShortsSnapshot {
            code: instrument.code.clone(),
            isin: instrument.isin.clone(),
            fetched_at,
            positions: latest_positions(
                register
                    .positions
                    .remove(&instrument.isin)
                    .unwrap_or_default(),
            ),
        };
        match archived.save_company_shorts(&snapshot) {
            Ok(path) => {
                saved += 1;
                eprintln!("{}: {}", instrument.code, path.display());
            }
            Err(error) => eprintln!("{}: {error:#}", instrument.code),
        }
    }
    Ok(saved)
}

async fn read_register(
    first: RawDocument,
    archived: &ArchivedFetch,
    mut fetch: impl AsyncFnMut(usize) -> Result<RawDocument>,
) -> Result<(ShortsPage, DateTime<Utc>)> {
    let mut register = parse_page(&first)?;
    let mut fetched_at = first.fetched_at;
    let mut page_number = 2;
    while register.records_count < register.total {
        let mut raw = fetch(register.records_count).await?;
        raw.instrument = None;
        archived.save_raw_page(page_number, &raw)?;
        let page = parse_page(&raw)?;
        ensure!(
            page.total == register.total,
            "KNF total changed during pagination; retry collection"
        );
        ensure!(
            page.records_count <= register.total - register.records_count,
            "KNF returned more rows than its total"
        );
        register.records_count += page.records_count;
        for (isin, mut rows) in page.positions {
            register
                .positions
                .entry(isin)
                .or_default()
                .append(&mut rows);
        }
        fetched_at = fetched_at.max(raw.fetched_at);
        page_number += 1;
    }
    Ok((register, fetched_at))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use chrono::TimeZone;
    use serde_json::Value;

    use super::*;
    use crate::model::Source;

    const POSITIONS: &str = include_str!("../tests/fixtures/knf_shorts.json");
    const EMPTY: &str = include_str!("../tests/fixtures/knf_empty.json");

    fn read_raw(path: &Path) -> serde_json::Result<RawDocument> {
        serde_json::from_slice(&fs::read(path).unwrap())
    }

    fn raw(instrument: &Instrument, body: &str) -> RawDocument {
        RawDocument {
            source: Source::KnfShorts,
            instrument: Some(instrument.clone()),
            fetched_at: Utc.with_ymd_and_hms(2026, 10, 21, 12, 0, 0).unwrap(),
            url: "https://rss.knf.gov.pl/rss_pub/JSON".into(),
            http_status: 200,
            body: body.into(),
        }
    }

    fn budimex() -> Instrument {
        crate::history::YahooSymbolMap::bundled()
            .unwrap()
            .instrument("BUDIMEX")
            .unwrap()
    }

    fn snapshot(directory: &Path) -> ShortsSnapshot {
        serde_json::from_slice(&fs::read(directory.join("shorts.json")).unwrap()).unwrap()
    }

    fn page(offset: usize) -> String {
        let mut json: Value = serde_json::from_str(POSITIONS).unwrap();
        let records = json["records"].as_array().unwrap();
        json["records"] = Value::Array(records[offset..offset + 2].to_vec());
        json.to_string()
    }

    #[tokio::test]
    async fn fetches_each_register_page_once_and_filters_companies_locally() {
        let root = tempfile::tempdir().unwrap();
        let companies = [
            crate::history::YahooSymbolMap::bundled()
                .unwrap()
                .instrument("KGHM")
                .unwrap(),
            budimex(),
        ];
        let mut offsets = Vec::new();
        let saved = collect_with(&companies, root.path(), async |offset| {
            offsets.push(offset);
            let mut response = raw(&companies[1], &page(offset));
            response.instrument = None;
            Ok(response)
        })
        .await;
        assert_eq!(saved, 2);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        assert_eq!(
            crate::archive::find_files(root.path(), "raw.json", &mut Vec::new())
                .unwrap()
                .len(),
            1
        );
        assert_eq!(offsets, [0, 2]);
        let kghm = root.path().join("2026-10-21_shorts/KGHM");
        let budimex = root.path().join("2026-10-21_shorts");
        assert!(snapshot(&kghm).positions.is_empty());
        assert_eq!(snapshot(&budimex.join("BUDIMEX")).positions.len(), 2);
        assert_eq!(read_raw(&budimex.join("raw.json")).unwrap().body, page(0));
        assert_eq!(
            read_raw(&budimex.join("raw_page_2.json")).unwrap().body,
            page(2)
        );
    }

    #[tokio::test]
    async fn a_shared_network_failure_is_not_repeated_and_preserves_existing_snapshots() {
        let root = tempfile::tempdir().unwrap();
        let company = budimex();
        let mut previous = raw(&company, EMPTY);
        previous.fetched_at -= chrono::Duration::days(1);
        let archived = archive_raw(root.path(), &previous).unwrap();
        let old_path = archived
            .save_shorts(&ShortsSnapshot {
                code: company.code.clone(),
                isin: company.isin.clone(),
                fetched_at: previous.fetched_at,
                positions: Vec::new(),
            })
            .unwrap();
        let before = fs::read(&old_path).unwrap();
        let mut requests = 0;
        let companies = [
            company,
            crate::history::YahooSymbolMap::bundled()
                .unwrap()
                .instrument("KGHM")
                .unwrap(),
        ];
        let saved = collect_with(&companies, root.path(), async |_| {
            requests += 1;
            anyhow::bail!("KNF request timed out");
        })
        .await;
        assert_eq!(saved, 0);
        assert_eq!(requests, 1);
        assert_eq!(fs::read(old_path).unwrap(), before);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn invalid_json_is_archived_before_parsing_and_never_published_as_empty() {
        let root = tempfile::tempdir().unwrap();
        let company = budimex();
        let fetch = async |_| Ok(raw(&company, "{broken JSON"));
        assert!(
            collect_register(std::slice::from_ref(&company), root.path(), fetch)
                .await
                .is_err()
        );
        let directory = root.path().join("2026-10-21_shorts");
        assert_eq!(
            read_raw(&directory.join("raw.json")).unwrap().body,
            "{broken JSON"
        );
        assert!(directory.join("error.json").exists());
        assert!(!directory.join("BUDIMEX/shorts.json").exists());
    }

    #[tokio::test]
    async fn archives_pages_before_parsing_and_deduplicates_across_pages() {
        let root = tempfile::tempdir().unwrap();
        let company = budimex();
        let directory = root.path().join("2026-10-21_shorts");
        let mut offsets = Vec::new();
        let fetch = async |offset| {
            offsets.push(offset);
            if offset > 0 {
                assert_eq!(read_raw(&directory.join("raw.json")).unwrap().body, page(0));
                assert!(!directory.join("BUDIMEX/shorts.json").exists());
            }
            let mut response = raw(&company, &page(offset));
            response.fetched_at += chrono::Duration::seconds(offset as i64);
            Ok(response)
        };
        collect_register(std::slice::from_ref(&company), root.path(), fetch)
            .await
            .unwrap();
        assert_eq!(offsets, [0, 2]);
        assert_eq!(
            read_raw(&directory.join("raw_page_2.json")).unwrap().body,
            page(2)
        );
        let snapshot = snapshot(&directory.join("BUDIMEX"));
        assert_eq!(
            snapshot.fetched_at,
            Utc.with_ymd_and_hms(2026, 10, 21, 12, 0, 2).unwrap()
        );
        assert_eq!(
            snapshot.positions,
            latest_positions(
                parse_page(&raw(&company, POSITIONS))
                    .unwrap()
                    .positions
                    .remove(&company.isin)
                    .unwrap()
            )
        );
        assert_eq!(snapshot.positions.len(), 2);
    }

    #[tokio::test]
    async fn a_failed_or_inconsistent_later_page_does_not_publish_a_partial_snapshot() {
        let company = budimex();
        for failure in ["http", "network", "json", "changed_total", "empty_page"] {
            let root = tempfile::tempdir().unwrap();
            let fetch = async |offset| {
                let mut response = raw(&company, &page(offset));
                if offset > 0 {
                    match failure {
                        "http" => response.http_status = 503,
                        "network" => anyhow::bail!("connection lost"),
                        "json" => response.body = "{broken JSON".into(),
                        "changed_total" => {
                            response.body = response.body.replace("\"total\":4", "\"total\":5")
                        }
                        "empty_page" => {
                            response.body = r#"{"status":"success","total":4,"records":[]}"#.into()
                        }
                        _ => unreachable!(),
                    }
                }
                Ok(response)
            };
            assert!(
                collect_register(std::slice::from_ref(&company), root.path(), fetch)
                    .await
                    .is_err(),
                "{failure}"
            );
            let directory = root.path().join("2026-10-21_shorts");
            assert!(directory.join("raw.json").exists());
            assert_eq!(
                directory.join("raw_page_2.json").exists(),
                failure != "network"
            );
            assert!(directory.join("error.json").exists());
            assert!(!directory.join("BUDIMEX/shorts.json").exists());
        }
    }

    #[tokio::test]
    async fn repeated_collections_preserve_both_snapshots() {
        let root = tempfile::tempdir().unwrap();
        let company = budimex();
        let fetch = async |_| Ok(raw(&company, POSITIONS));
        collect_register(std::slice::from_ref(&company), root.path(), fetch)
            .await
            .unwrap();
        let first = root.path().join("2026-10-21_shorts");
        let first_bytes = fs::read(first.join("BUDIMEX/shorts.json")).unwrap();
        let fetch = async |_| Ok(raw(&company, EMPTY));
        collect_register(std::slice::from_ref(&company), root.path(), fetch)
            .await
            .unwrap();
        let second = root.path().join("2026-10-21_shorts_2/BUDIMEX");
        assert_eq!(
            fs::read(first.join("BUDIMEX/shorts.json")).unwrap(),
            first_bytes
        );
        assert_eq!(snapshot(&first.join("BUDIMEX")).positions.len(), 2);
        assert!(snapshot(&second).positions.is_empty());
    }

    #[tokio::test]
    async fn an_intraday_register_change_updates_sentiment_against_the_previous_iso_week() {
        let root = tempfile::tempdir().unwrap();
        let company = crate::history::YahooSymbolMap::bundled()
            .unwrap()
            .instrument("KRUK")
            .unwrap();
        let companies = [company.clone()];
        let mut requests = 0;
        for (timestamp, total, expected) in [
            ("2026-11-06T20:00:00Z", "2.81", None),
            ("2026-11-11T10:00:00Z", "2.81", Some(0)),
            ("2026-11-11T16:00:00Z", "2.75", Some(1)),
        ] {
            let body = serde_json::json!({"status":"success", "total":1, "records":[{
                "ISIN":company.isin, "HOLDER_FULL_NAME":"Holder", "NET_SHORT_POSITION_O":total,
                "POSITION_DATE":"2026-11-05", "MODIFY_DATE":&timestamp[..10]
            }]})
            .to_string();
            let fetched_at = timestamp.parse().unwrap();
            let saved = collect_with(&companies, root.path(), async |_| {
                requests += 1;
                let mut response = raw(&company, &body);
                response.fetched_at = fetched_at;
                Ok(response)
            })
            .await;
            assert_eq!(saved, 1);
            let ranking =
                crate::ranking::rank_directory(root.path(), fetched_at.date_naive()).unwrap();
            assert_eq!(ranking.rows[0].code, "KRUK");
            assert_eq!(ranking.rows[0].sentiment_score, expected);
        }
        assert_eq!(requests, 3);
        assert_eq!(
            snapshot(&root.path().join("2026-11-11_shorts/KRUK")).positions[0]
                .net_short_position_percent
                .to_string(),
            "2.81"
        );
        assert_eq!(
            snapshot(&root.path().join("2026-11-11_shorts_2/KRUK")).positions[0]
                .net_short_position_percent
                .to_string(),
            "2.75"
        );
    }
}
