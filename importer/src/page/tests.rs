mod company;
mod history;
mod seasonality;
mod weekly;

use super::*;
use crate::ranking::rank_directory;
use scraper::{Html as ParsedHtml, Selector};
use serde_json::{Value, json};
use std::{fs, path::Path as FsPath};

fn as_of() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 9, 19).unwrap()
}

fn write_json(root: &FsPath, relative: &str, value: &Value) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(value).unwrap()).unwrap();
}

fn report(code: &str) -> Value {
    let mut report: Value = serde_json::from_str(include_str!(
        "../../tests/fixtures/fundamental_company.json"
    ))
    .unwrap();
    report["instrument"]["code"] = json!(code);
    report
}

fn card(root: &FsPath, code: &str) -> CompanyCard {
    let index = ArchiveIndex::read(root).unwrap();
    scorecard::load(&index, code, as_of()).unwrap()
}

fn history_page(card: &CompanyCard) -> String {
    render_chart(card, std::slice::from_ref(&card.scores.row.code))
}

fn board_page(root: &FsPath) -> String {
    let index = ArchiveIndex::read(root).unwrap();
    render_shorts(
        &crate::weekly_shorts::board(&index, &["KGHM".into()], as_of()),
        as_of(),
    )
}

fn text(html: &ParsedHtml, selector: &str) -> Vec<String> {
    html.select(&Selector::parse(selector).unwrap())
        .map(|element| element.text().collect::<String>())
        .collect()
}

#[test]
fn ranking_preserves_order_and_fields_with_empty_null_and_numeric_zero() {
    let row = |code: &str, final_score| RankingRow {
        code: code.into(),
        gics_sector: "Materials".into(),
        fundamental_score: Some(1),
        technical_score: Some(-1),
        sentiment_score: Some(0),
        final_score,
    };
    let provisional = RankingRow {
        sentiment_score: None,
        ..row("KETY", None)
    };
    let html = ParsedHtml::parse_document(&render(
        &[row("PGE", None), row("KGHM", Some(0)), provisional],
        None,
    ));
    assert_eq!(text(&html, "tbody .company-name"), ["PGE", "KGHM", "KETY"]);
    assert_eq!(text(&html, "tbody .final-score .score"), ["", "0", "0"]);
    assert_eq!(text(&html, ".provisional-label"), ["wstępny"]);
    assert_eq!(text(&html, "tbody tr:last-child td:nth-child(5)"), [""]);
    assert!(text(&html, ".view-guide")[0].contains("poprzedniego tygodnia ISO"));
    assert_eq!(
        text(&html, "tbody tr:first-child .score"),
        ["1", "−1", "0", ""]
    );
    let links: Vec<_> = html
        .select(&Selector::parse("tbody a").unwrap())
        .map(|a| a.value().attr("href").unwrap())
        .collect();
    assert_eq!(links, ["/PGE", "/KGHM", "/KETY"]);
    assert!(text(&html, ".ranking .arrow").is_empty());
    for path in ["/sezonowosc", "/historia", "/shorty"] {
        let link = Selector::parse(&format!(".page-buttons a[href='{path}']")).unwrap();
        assert!(html.select(&link).next().is_some(), "{path}");
    }
}

#[tokio::test]
async fn axum_serves_ranking_card_and_polish_not_found() {
    let directory = tempfile::tempdir().unwrap();
    write_json(directory.path(), "fundamentals.json", &report("KGHM"));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = router(ArchiveIndex::read(directory.path()).unwrap(), None);
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let client = reqwest::Client::new();
    for (path, expected_status, expected_text) in [
        ("/", StatusCode::OK, "Ranking spółek"),
        ("/KGHM", StatusCode::OK, "Karta wyników"),
        ("/historia?spolka=KGHM", StatusCode::OK, "Historia punktów"),
        ("/historia", StatusCode::OK, "Historia punktów"),
        ("/sezonowosc?spolka=KGHM", StatusCode::OK, "Sezonowość"),
        ("/sezonowosc", StatusCode::OK, "Sezonowość"),
        ("/shorty", StatusCode::OK, "Shorty KNF"),
        (
            "/historia?spolka=UNKNOWN",
            StatusCode::NOT_FOUND,
            "Nie znaleziono spółki",
        ),
        (
            "/sezonowosc?spolka=UNKNOWN",
            StatusCode::NOT_FOUND,
            "Nie znaleziono spółki",
        ),
        (
            "/UNKNOWN",
            StatusCode::NOT_FOUND,
            "Nie znaleziono spółki o podanym kodzie.",
        ),
    ] {
        let response = client
            .get(format!("http://{address}{path}"))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected_status);
        assert!(response.text().await.unwrap().contains(expected_text));
    }
    let response = client
        .get(format!("http://{address}/historia?spolka=PGE"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = ParsedHtml::parse_document(&response.text().await.unwrap());
    assert_eq!(text(&html, "select option[selected]"), ["PGE"]);
    let link = html
        .select(&Selector::parse(".page-buttons a[href^='/sezonowosc']").unwrap())
        .next()
        .unwrap()
        .value()
        .attr("href")
        .unwrap();
    assert_eq!(link, "/sezonowosc?spolka=PGE");
    let response = client
        .get(format!("http://{address}{link}"))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let html = ParsedHtml::parse_document(&response.text().await.unwrap());
    assert_eq!(text(&html, "select option[selected]"), ["PGE"]);
    assert_eq!(
        text(&html, ".page-buttons a[href='/historia?spolka=PGE']"),
        ["Historia punktów"]
    );
    server.abort();
}

#[test]
fn ranking_table_distinguishes_empty_weeks_from_a_missing_week() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let mut input = report("KGHM");
    for (field, amount) in [
        ("net_income_parent", 200),
        ("operating_profit", 200),
        ("equity_parent", 550),
        ("operating_cash_flow", 200),
    ] {
        input["fundamentals"][field] = json!(amount);
    }
    write_json(root, "fundamentals.json", &input);
    write_json(
        root,
        "history.json",
        &json!({
            "instrument":{"code":"KGHM"}, "fetched_at":"2026-12-12T10:00:00Z",
            "candles":[{"date":"2025-11-28","close":100},{"date":"2025-12-30","close":103},{"date":"2026-12-11","close":100}]
        }),
    );
    for (folder, day) in [("previous", "06"), ("current", "12")] {
        write_json(
            root,
            &format!("{folder}/shorts.json"),
            &json!({
                "code":"KGHM","isin":"PLKGHM000017","fetched_at":format!("2026-12-{day}T10:00:00Z"),"positions":[]
            }),
        );
    }
    for (sentiment, total) in [(Some(0), Some(3)), (None, None)] {
        if sentiment.is_none() {
            fs::remove_file(root.join("previous/shorts.json")).unwrap();
        }
        let result = rank_directory(root, crate::gics_norms::FROZEN_ON).unwrap();
        let row = result.rows.into_iter().find(|r| r.code == "KGHM").unwrap();
        assert_eq!((row.sentiment_score, row.final_score), (sentiment, total));
        let html = ParsedHtml::parse_document(&render(&[row], None));
        let expected = if sentiment.is_some() { "0" } else { "" };
        assert_eq!(text(&html, "tbody .score"), ["2", "1", expected, "3"]);
        assert_eq!(
            text(&html, ".provisional-label"),
            if total.is_none() {
                vec!["wstępny"]
            } else {
                vec![]
            }
        );
    }
}
