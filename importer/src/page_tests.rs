use super::*;
use crate::ranking::rank_directory;
use chrono::Duration;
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
    let mut report: Value =
        serde_json::from_str(include_str!("../tests/fixtures/fundamental_company.json")).unwrap();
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

#[test]
fn null_on_card_never_becomes_zero_an_arrow_or_a_state_color() {
    let directory = tempfile::tempdir().unwrap();
    let mut input = report("KGHM");
    for field in [
        "revenue",
        "net_income_parent",
        "operating_profit",
        "equity_parent",
        "assets",
        "long_term_liabilities",
        "short_term_liabilities",
        "operating_cash_flow",
    ] {
        input["fundamentals"][field] = Value::Null;
    }
    write_json(directory.path(), "fundamentals.json", &input);
    let html = ParsedHtml::parse_document(&render_company(&card(directory.path(), "KGHM")));
    let scores: Vec<_> = html.select(&Selector::parse(".score").unwrap()).collect();
    assert_eq!(scores.len(), 9); // final, three families, five fundamental metrics
    for score in scores {
        assert_eq!(score.text().collect::<String>(), "Brak danych");
        assert_eq!(score.value().attr("class"), Some("score unavailable"));
        assert!(
            score
                .select(&Selector::parse(".arrow").unwrap())
                .next()
                .is_none()
        );
    }
}

#[test]
fn financials_only_shows_equity_even_when_report_contains_positive_margins() {
    for code in ["PZU", "KRUK"] {
        let directory = tempfile::tempdir().unwrap();
        write_json(directory.path(), "fundamentals.json", &report(code));
        let html = ParsedHtml::parse_document(&render_company(&card(directory.path(), code)));
        assert_eq!(text(&html, ".metric h3"), ["Kapitał"]);
        assert!(text(&html, ".metric dt").contains(&"Wskaźnik".into()));
        assert_eq!(text(&html, ".metric .score"), ["+1"]);
    }
}

#[test]
fn bank_card_and_ranking_use_the_same_four_indicators() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_json(root, "fundamentals.json", &report("ALIOR"));
    let company = card(root, "ALIOR");
    let ranking = rank_directory(root, as_of()).unwrap();
    assert_eq!(ranking.rows[0].fundamental_score, Some(-2));
    assert_eq!(
        company.scores.row.fundamental_score,
        ranking.rows[0].fundamental_score
    );
    let html = ParsedHtml::parse_document(&render_company(&company));
    assert_eq!(
        text(&html, ".metric h3"),
        [
            "Zwrot z kapitału (ROE)",
            "Kredyty niepracujące (NPL)",
            "Nadwyżka kapitału CET1",
            "Koszty do dochodów (C/I)"
        ]
    );
    assert_eq!(text(&html, ".metric .score"), ["−1", "−1", "+1", "−1"]);
    assert!(text(&html, ".metric dt").contains(&"Mediana banków".into()));

    let index = ArchiveIndex::read(root).unwrap();
    let december = "2026-12-02".parse().unwrap();
    let erste = scorecard::load(&index, "ERSTEPL", december).unwrap();
    let html = ParsedHtml::parse_document(&render_company(&erste));
    assert_eq!(
        text(&html, "[data-metric=roe_ttm] .fundamental-comparison dd"),
        ["16,68%", "18,23%"]
    );
    assert_eq!(
        erste.scores.bank.unwrap().report.quarter_end,
        "2026-09-30".parse().unwrap()
    );
    assert_eq!(
        text(
            &html,
            "[data-metric=cet1_headroom] .fundamental-comparison dd"
        ),
        ["8,07 p.p.", "4,76 p.p."]
    );
    assert_eq!(
        text(&html, "button[aria-describedby='help-cet1_headroom']"),
        ["i"]
    );
    assert!(text(&html, "#help-cet1_headroom[role=tooltip]")[0].contains("pokrywania strat"));

    let current = scorecard::load(&index, "ERSTEPL", crate::gics_norms::FROZEN_ON).unwrap();
    let html = ParsedHtml::parse_document(&render_company(&current));
    assert_eq!(
        text(&html, "[data-metric=roe_ttm] .fundamental-comparison dd"),
        ["16,68%", "19,54%"]
    );
    assert!(text(&html, ".report-summary, .metric-rule").is_empty());
    assert_eq!(text(&html, "[data-metric=roe_ttm] .score"), ["−1"]);
    assert_eq!(
        text(&html, "[data-metric=roe_ttm] .fundamental-comparison dt"),
        ["Wskaźnik", "Mediana w branży"]
    );
    assert!(
        !text(&html, ".band dt")
            .iter()
            .any(|label| matches!(label.as_str(), "Koniec kwartału" | "Data publikacji"))
    );

    let before_reports = "2026-07-26".parse().unwrap();
    let card = scorecard::load(&index, "ALIOR", before_reports).unwrap();
    assert_eq!(card.scores.row.fundamental_score, None);
}

#[test]
fn bank_history_ignores_outdated_scores_and_keeps_original_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let write = |date: &str, version: &str, sentiment: Option<i8>| {
        let relative = format!("rankings/{date}/ranking.json");
        write_json(
            root,
            &relative,
            &json!({
                "computed_at": format!("{date}T22:00:00Z"),
                "as_of": date,
                "scoring_version": version,
                "rows": [
                    {"code": "MBANK", "final_score": 2, "technical_score": 2, "sentiment_score": sentiment},
                    {"code": "KGHM", "final_score": 4, "technical_score": 1, "sentiment_score": 0}
                ]
            }),
        );
        root.join(relative)
    };
    let original = write("2026-10-29", "v1", Some(0));
    let original_contents = fs::read(&original).unwrap();
    write("2026-11-05", "v2-weekly-sentiment", Some(0));
    write("2026-11-06", "v2-weekly-sentiment", Some(0));
    write("2026-11-07", "v2-weekly-sentiment", None);
    write("2026-11-08", crate::ranking::SCORING_VERSION, Some(1));
    let index = ArchiveIndex::read(root).unwrap();
    let values = |code| {
        index
            .company(code)
            .unwrap()
            .scores
            .iter()
            .map(|saved| saved.score)
            .collect::<Vec<_>>()
    };
    assert_eq!(values("MBANK"), [Some(2)]);
    assert_eq!(values("KGHM"), [Some(4)]);
    assert_eq!(fs::read(original).unwrap(), original_contents);
}

#[test]
fn card_exposes_report_units_amounts_ratios_and_technical_explanation() {
    let directory = tempfile::tempdir().unwrap();
    write_json(directory.path(), "fundamentals.json", &report("KGHM"));
    let mut candles = vec![
        json!({"date":"2025-08-29", "close":100}),
        json!({"date":"2025-09-30", "close":103}),
    ];
    for days in (1..=200).rev() {
        candles.push(json!({"date":as_of() - Duration::days(days), "close":if days == 1 { 110 } else { 100 }}));
    }
    write_json(
        directory.path(),
        "history.json",
        &json!({
            "instrument":{"code":"KGHM"}, "fetched_at":"2026-09-19T10:00:00Z", "candles":candles
        }),
    );
    let company = card(directory.path(), "KGHM");
    let technical = company.scores.technical.as_ref().unwrap();
    assert_eq!(
        technical.technical_score,
        company.scores.row.technical_score
    );
    let html = ParsedHtml::parse_document(&render_company(&company));
    assert_eq!(
        text(&html, "[data-metric=net_margin] dd"),
        ["100", "1000", "10%", "Progi stałe"]
    );
    assert_eq!(
        text(&html, "[data-metric=debt_to_equity] dd"),
        ["200", "100", "400", "0,75", "Progi stałe"]
    );
    assert_eq!(
        text(&html, "[data-metric=seasonality_points] dd"),
        ["3%", "1"]
    );
    assert_eq!(
        text(&html, "[data-metric=trend_points] dd"),
        ["110", "18.09.2026", "100,05", "9,95%"]
    );
    assert_eq!(text(&html, ".total .score"), ["5"]);
    assert_eq!(text(&html, ".total .provisional-label"), ["wstępny"]);
    assert_eq!(text(&html, ".metric-help-button").len(), 8);
    assert!(
        text(&html, ".metric dt")
            .iter()
            .any(|s| s.contains("PLN × 1000"))
    );
    for path in [
        "/sezonowosc?spolka=KGHM",
        "/historia?spolka=KGHM",
        "/shorty",
    ] {
        let link = Selector::parse(&format!(".view-links a[href='{path}']")).unwrap();
        assert!(html.select(&link).next().is_some(), "{path}");
    }
}

#[test]
fn frozen_gics_medians_match_ranking_and_ignore_new_peer_reports() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let write = |path: &str, code: &str, income| {
        let mut input = report(code);
        input["fundamentals"]["net_income_parent"] = json!(income);
        input["fetched_at"] = json!("2026-12-08T17:00:00Z");
        write_json(root, path, &input);
    };
    write("CDR/fundamentals.json", "CDPROJEKT", 500);
    let date = crate::gics_norms::FROZEN_ON;
    let load = || scorecard::load(&ArchiveIndex::read(root).unwrap(), "CDPROJEKT", date).unwrap();
    let before = load();
    let points = &before.scores.fundamental.as_ref().unwrap().0;
    assert_eq!(points.net_margin_points, Some(1));
    let html = ParsedHtml::parse_document(&render_company(&before));
    assert_eq!(
        text(&html, "[data-metric=net_margin] dd"),
        ["500", "1000", "50%", "40,72%"]
    );
    assert_eq!(
        text(&html, "[data-metric=net_margin] .fundamental-comparison dt"),
        ["Wskaźnik", "Mediana w branży"]
    );
    let fundamental_panel = text(&html, ".band:first-of-type").join(" ");
    assert!(fundamental_panel.contains("Mediana marży netto spółki z lat 2023–2025"));
    assert!(fundamental_panel.contains("55,49%"));
    assert!(fundamental_panel.contains("wraz z cyklem premier"));
    for label in ["Okres raportu", "Grupa GICS", "Data odczytu UTC"] {
        assert!(!fundamental_panel.contains(label));
    }
    assert_eq!(text(&html, "[data-metric=net_margin] .score"), ["+1"]);
    assert_eq!(text(&html, ".total > span"), ["Wynik"]);

    write("calibration/PLAYWAY/fundamentals.json", "PLAYWAY", 100_000);
    write("calibration/TSGAMES/fundamentals.json", "TSGAMES", -100_000);
    let mut after = load();
    assert_eq!(after.scores.fundamental.as_ref().unwrap().0, *points);
    let ranking = rank_directory(root, date).unwrap();
    assert!(ranking.skipped.is_empty());
    assert_eq!(ranking.rows.len(), 1);
    assert_eq!(
        ranking.rows[0].fundamental_score,
        after.scores.row.fundamental_score
    );
    after.is_game_publisher = false;
    let html = ParsedHtml::parse_document(&render_company(&after));
    let fundamental_panel = text(&html, ".band:first-of-type").join(" ");
    assert!(fundamental_panel.contains("Mediana marży netto spółki z lat 2023–2025"));
    assert!(!fundamental_panel.contains("wraz z cyklem premier"));

    for (income, expected, label) in [(420, 0, "0"), (350, -1, "−1")] {
        write("CDR/fundamentals.json", "CDPROJEKT", income);
        let scored = load();
        assert_eq!(
            scored
                .scores
                .fundamental
                .as_ref()
                .unwrap()
                .0
                .net_margin_points,
            Some(expected)
        );
        let html = ParsedHtml::parse_document(&render_company(&scored));
        assert_eq!(text(&html, "[data-metric=net_margin] .score"), [label]);
    }
}

#[test]
fn groups_with_wide_spreads_score_all_available_metrics() {
    let directory = tempfile::tempdir().unwrap();
    let mut input = report("DINOPL");
    input["fetched_at"] = json!("2026-12-08T17:00:00Z");
    write_json(directory.path(), "fundamentals.json", &input);
    let index = ArchiveIndex::read(directory.path()).unwrap();
    let company = scorecard::load(&index, "DINOPL", crate::gics_norms::FROZEN_ON).unwrap();
    let html = ParsedHtml::parse_document(&render_company(&company));
    let points = &company.scores.fundamental.as_ref().unwrap().0;
    assert_eq!(points.net_margin_points, Some(1));
    assert_eq!(points.equity_ratio_points, Some(1));
    assert_eq!(points.debt_to_equity_points, Some(1));
    assert_eq!(points.ocf_to_net_income_points, Some(-1));
    assert_eq!(
        text(
            &html,
            "[data-metric=debt_to_equity] .fundamental-comparison dd"
        ),
        ["0,75", "12,7772"]
    );
    assert_eq!(text(&html, "[data-metric=debt_to_equity] .score"), ["+1"]);

    input["fundamentals"]["equity_parent"] = json!(-400);
    write_json(directory.path(), "fundamentals.json", &input);
    let index = ArchiveIndex::read(directory.path()).unwrap();
    let company = scorecard::load(&index, "DINOPL", crate::gics_norms::FROZEN_ON).unwrap();
    let html = ParsedHtml::parse_document(&render_company(&company));
    assert_eq!(
        text(
            &html,
            "[data-metric=debt_to_equity] .fundamental-comparison dd"
        ),
        ["-0,75", "12,7772"]
    );
    assert_eq!(text(&html, "[data-metric=debt_to_equity] .score"), ["−1"]);
}

#[test]
fn non_bank_financials_can_score_four_points_in_either_direction() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let date = crate::gics_norms::FROZEN_ON;
    for code in ["PZU", "KRUK"] {
        let mut input = report(code);
        input["fetched_at"] = json!("2026-12-08T17:00:00Z");
        let metrics = &mut input["fundamentals"];
        metrics["report_period"] = json!("I-III kw. 2026");
        metrics["assets"] = json!(1000);
        metrics["equity_parent"] = json!(800);
        metrics["net_income_parent"] = json!(150);
        metrics["operating_profit"] = json!(300);
        metrics["operating_cash_flow"] = json!(1000);
        let path = format!("{code}/fundamentals.json");
        write_json(root, &path, &input);

        let index = ArchiveIndex::read(root).unwrap();
        let company = scorecard::load(&index, code, date).unwrap();
        assert_eq!(company.scores.row.fundamental_score, Some(4));
        let html = ParsedHtml::parse_document(&render_company(&company));
        for metric in [
            "equity_ratio",
            "net_return_on_assets",
            "operating_return_on_assets",
            "ocf_to_net_income",
        ] {
            assert_eq!(
                text(&html, &format!("[data-metric={metric}] .score")),
                ["+1"]
            );
            assert_eq!(
                text(
                    &html,
                    &format!("[data-metric={metric}] .fundamental-comparison dt")
                ),
                ["Wskaźnik", "Mediana w branży"],
            );
        }
        assert!(text(&html, "[data-metric=debt_to_equity] .score").is_empty());
        assert_eq!(
            text(
                &html,
                "[data-metric=net_return_on_assets] .fundamental-comparison dd"
            )[0],
            "20%"
        );

        let metrics = &mut input["fundamentals"];
        metrics["equity_parent"] = json!(0);
        metrics["net_income_parent"] = json!(1);
        metrics["operating_profit"] = json!(0);
        metrics["operating_cash_flow"] = json!(-10);
        write_json(root, &path, &input);
        let ranking = rank_directory(root, date).unwrap();
        let row = ranking.rows.iter().find(|row| row.code == code).unwrap();
        assert_eq!(row.fundamental_score, Some(-4));
    }
}

#[test]
fn sentiment_details_use_the_rankings_pair() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let snapshot = |fetched_at: &str, percent| {
        json!({
            "code":"KGHM", "isin":"PLKGHM000017", "fetched_at":fetched_at,
            "positions":[{"holder":"A <script> & B", "net_short_position_percent":percent,
                "position_date":"2026-09-17", "modify_date":"2026-09-18"}]
        })
    };
    write_json(
        root,
        "old/shorts.json",
        &snapshot("2026-09-11T18:00:13.123456789Z", "1.5"),
    );
    write_json(
        root,
        "same-day/shorts.json",
        &snapshot("2026-09-19T08:00:00Z", "5"),
    );
    write_json(
        root,
        "new/shorts.json",
        &snapshot("2026-09-19T12:00:49.987654321Z", "1.23456"),
    );
    let company = card(root, "KGHM");
    assert_eq!(company.scores.row.sentiment_score, Some(1));
    let rendered = render_company(&company);
    let html = ParsedHtml::parse_document(&rendered);
    assert_eq!(
        text(&html, ".short-totals dd"),
        ["1,23%", "19.09.2026, 12:00", "1,5%", "11.09.2026, 18:00"]
    );
}

#[test]
fn empty_register_yields_a_real_zero() {
    let directory = tempfile::tempdir().unwrap();
    for (path, date) in [
        ("old/shorts.json", "2026-09-11T12:00:00Z"),
        ("new/shorts.json", "2026-09-19T12:00:00Z"),
    ] {
        write_json(
            directory.path(),
            path,
            &json!({"code":"KGHM", "isin":"PLKGHM000017", "fetched_at":date, "positions":[]}),
        );
    }
    let company = card(directory.path(), "KGHM");
    assert_eq!(company.scores.row.sentiment_score, Some(0));
    let html = ParsedHtml::parse_document(&render_company(&company));
    assert_eq!(text(&html, ".short-totals dd")[0], "0%");
    assert_eq!(
        text(&html, ".band:last-of-type .band-heading .score"),
        ["0"]
    );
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

fn ohlc_history(code: &str) -> Value {
    json!({
        "instrument":{"code":code}, "currency":"PLN", "fetched_at":"2026-09-19T12:00:00Z",
        "candles":[
            {"date":"2020-01-02", "open":10, "high":13, "low":9, "close":12},
            {"date":"2026-09-18", "open":12, "high":13, "low":10, "close":11}
        ]
    })
}

fn saved_ranking(root: &FsPath, name: &str, date: &str, time: &str, value: Value) {
    write_json(
        root,
        &format!("rankings/{name}/ranking.json"),
        &json!({
            "as_of":date, "computed_at":time,
            "scoring_version": crate::ranking::SCORING_VERSION,
            "rows":[{"code":"KGHM", "final_score":value}, {"code":"PGE", "final_score":9}]
        }),
    );
}

#[test]
fn company_without_saved_rankings_gets_real_candles_and_empty_score_panel() {
    let directory = tempfile::tempdir().unwrap();
    write_json(
        directory.path(),
        "2026-09-19_KGHM_history/history.json",
        &ohlc_history("KGHM"),
    );
    let company = card(directory.path(), "KGHM");
    assert!(company.saved_scores.is_empty());
    let html = ParsedHtml::parse_document(&history_page(&company));
    assert_eq!(
        text(&html, ".price-chart .candle title"),
        [
            "2020-01-02: O 10.00 · H 13.00 · L 9.00 · C 12.00",
            "2026-09-18: O 12.00 · H 13.00 · L 10.00 · C 11.00"
        ]
    );
    assert_eq!(text(&html, ".price-chart .positive").len(), 1);
    assert_eq!(text(&html, ".price-chart .negative").len(), 1);
    assert_eq!(text(&html, ".score-chart"), [""]);
    assert_eq!(text(&html, ".chart-panel svg").len(), 1);
    assert_eq!(
        text(&html, ".price-score-chart .price-chart .candle").len(),
        2
    );
    assert!(
        html.select(&Selector::parse(".price-score-chart .score-chart *").unwrap())
            .next()
            .is_none()
    );
}

#[test]
fn score_bars_use_saved_company_values_only_preserving_null_zero_and_date_gaps() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_json(root, "history.json", &ohlc_history("KGHM"));
    saved_ranking(
        root,
        "positive",
        "2026-09-10",
        "2026-09-10T12:00:00Z",
        json!(3),
    );
    saved_ranking(
        root,
        "negative",
        "2026-09-13",
        "2026-09-13T12:00:00Z",
        json!(-2),
    );
    saved_ranking(root, "zero", "2026-09-16", "2026-09-16T12:00:00Z", json!(0));
    saved_ranking(
        root,
        "early",
        "2026-09-18",
        "2026-09-18T08:00:00Z",
        json!(5),
    );
    saved_ranking(
        root,
        "late",
        "2026-09-18",
        "2026-09-18T12:00:00Z",
        Value::Null,
    );
    let company = card(root, "KGHM");
    assert_eq!(company.saved_scores.len(), 4);
    assert!(company.saved_scores.last().unwrap().score.is_none());
    let html = ParsedHtml::parse_document(&history_page(&company));
    assert_eq!(
        text(&html, ".score-chart .score-bar title"),
        ["2026-09-10: 3 · oryginalny", "2026-09-13: -2 · oryginalny"]
    );
    assert_eq!(
        text(&html, ".score-chart .score-zero title"),
        ["2026-09-16: 0 · oryginalny"]
    );
    let marks: Vec<_> = html
        .select(&Selector::parse(".score-chart [data-score]").unwrap())
        .collect();
    assert_eq!(marks.len(), 3);
    let positions: Vec<f64> = marks
        .iter()
        .map(|mark| mark.value().attr("data-x").unwrap().parse().unwrap())
        .collect();
    assert!((positions[1] - positions[0] - (positions[2] - positions[1])).abs() < 0.02);
    assert!(
        html.select(&Selector::parse(".score-chart [data-date='2026-09-18']").unwrap())
            .next()
            .is_none()
    );
    assert_eq!(text(&html, ".chart-panel svg").len(), 1);
    assert!(
        marks
            .iter()
            .all(|mark| mark.value().attr("data-date").unwrap() >= "2026-09-10")
    );
    assert!(
        !text(&html, ".score-chart title")
            .iter()
            .any(|s| s.contains(": 9"))
    );
}

#[test]
fn company_loading_is_independent_of_other_company_archives_and_matches_ranking() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_json(
        root,
        "2026-09-19_KGHM_fundamentals/fundamentals.json",
        &report("KGHM"),
    );
    let mut history = ohlc_history("KGHM");
    history["candles"].as_array_mut().unwrap().extend([
        json!({"date":"2025-08-29", "open":100, "high":101, "low":99, "close":100}),
        json!({"date":"2025-09-30", "open":100, "high":104, "low":99, "close":103}),
    ]);
    write_json(root, "2026-09-19_KGHM_history/history.json", &history);
    write_json(
        root,
        "2026-09-19_PGE_fundamentals/fundamentals.json",
        &report("PGE"),
    );
    write_json(
        root,
        "2026-09-19_PGE_history/history.json",
        &ohlc_history("PGE"),
    );
    for (name, date, percent) in [
        ("older", "2026-09-11T12:00:00Z", "1.5"),
        ("newer", "2026-09-19T12:00:00Z", "1.2"),
    ] {
        write_json(
            root,
            &format!("{name}/shorts.json"),
            &json!({
                "code":"KGHM", "isin":"PLKGHM000017", "fetched_at":date,
                "positions":[{"holder":"Holder", "net_short_position_percent":percent,
                    "position_date":"2026-09-17", "modify_date":"2026-09-18"}]
            }),
        );
    }
    let expected = rank_directory(root, as_of())
        .unwrap()
        .rows
        .into_iter()
        .find(|row| row.code == "KGHM")
        .unwrap();
    assert_eq!(expected.final_score, Some(5));
    let index = ArchiveIndex::read(root).unwrap();
    assert_eq!(index.company("KGHM").unwrap().histories.len(), 1);
    // The indexed card needs no walk of the collection directory and no foreign sources.
    fs::remove_dir_all(root.join("2026-09-19_PGE_fundamentals")).unwrap();
    fs::remove_dir_all(root.join("2026-09-19_PGE_history")).unwrap();
    let company = scorecard::load(&index, "KGHM", as_of()).unwrap();
    assert_eq!(
        serde_json::to_value(company.scores.row).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
}

#[test]
fn archived_placeholders_do_not_keep_an_old_price_fresh() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_json(
        root,
        "history.json",
        &json!({
            "instrument": {"code": "PZU"}, "fetched_at": "2026-09-19T15:00:00Z",
            "candles": [
                {"date": "2025-08-29", "close": 100},
                {"date": "2025-09-30", "close": 103},
                {"date": "2026-09-08", "open": 100, "high": 104, "low": 99, "close": 102, "volume": 10},
                {"date": "2026-09-18", "open": 102, "high": 102, "low": 102, "close": 102, "volume": 0}
            ]
        }),
    );
    let company = card(root, "PZU");
    assert_eq!(company.closes.len(), 3);
    assert_eq!(company.candles.len(), 1);
    assert_eq!(
        company
            .scores
            .technical
            .as_ref()
            .unwrap()
            .explanation
            .last_session,
        Some("2026-09-08".parse().unwrap())
    );
    assert_eq!(company.scores.row.technical_score, None);
    let html = ParsedHtml::parse_document(&render_company(&company));
    for metric in ["seasonality_points", "trend_points"] {
        assert_eq!(
            text(&html, &format!("[data-metric={metric}] .score")),
            ["Brak danych"]
        );
    }
    assert!(
        text(&html, ".missing")
            .iter()
            .any(|message| message.contains("10 dni"))
    );
    assert_eq!(
        rank_directory(root, as_of()).unwrap().rows[0].technical_score,
        None
    );
}

#[test]
fn pzu_chart_uses_verified_prices_for_missing_sessions() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_json(
        root,
        "history.json",
        &json!({
            "instrument": {"code": "PZU"},
            "fetched_at": "2026-10-07T18:00:00Z",
            "currency": "PLN",
            "candles": [
                {"date": "2026-10-05", "open": 73.68, "high": 73.68, "low": 73.68, "close": 73.68, "volume": 0},
                {"date": "2026-10-06", "open": 71, "high": 72.6, "low": 70.8, "close": 72, "volume": 100}
            ]
        }),
    );
    let as_of = "2026-10-07".parse().unwrap();
    let index = ArchiveIndex::read(root).unwrap();
    let company = scorecard::load(&index, "PZU", as_of).unwrap();
    let html = ParsedHtml::parse_document(&history_page(&company));
    let prices: Vec<_> = html
        .select(&Selector::parse(".candle").unwrap())
        .map(|candle| {
            let node = candle.value();
            (
                node.attr("data-date").unwrap(),
                node.attr("data-close").unwrap(),
            )
        })
        .collect();
    assert_eq!(
        prices,
        [
            ("2026-10-05", "71.4"),
            ("2026-10-06", "72"),
            ("2026-10-07", "71.5")
        ]
    );
    assert_eq!(company.closes.len(), 3);
}

#[test]
fn candles_and_scores_share_a_compressed_axis_and_keep_score_only_dates() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    write_json(root, "history.json", &ohlc_history("KGHM"));
    saved_ranking(
        root,
        "friday",
        "2026-09-18",
        "2026-09-18T12:00:00Z",
        json!(3),
    );
    // A saved Saturday ranking has its own calendar position even without a candle.
    saved_ranking(
        root,
        "saturday",
        "2026-09-19",
        "2026-09-19T12:00:00Z",
        json!(-1),
    );
    let html = ParsedHtml::parse_document(&history_page(&card(root, "KGHM")));
    assert_eq!(text(&html, ".chart-panel svg").len(), 1);
    assert_eq!(text(&html, ".price-score-chart .candle").len(), 2);
    assert_eq!(text(&html, ".price-score-chart .score-bar").len(), 2);
    let candle = html
        .select(&Selector::parse(".candle[data-date='2026-09-18']").unwrap())
        .next()
        .unwrap();
    let friday = html
        .select(&Selector::parse(".score-bar[data-date='2026-09-18']").unwrap())
        .next()
        .unwrap();
    let saturday = html
        .select(&Selector::parse(".score-bar[data-date='2026-09-19']").unwrap())
        .next()
        .unwrap();
    assert_eq!(candle.value().attr("data-x"), friday.value().attr("data-x"));
    let x = |element: scraper::ElementRef<'_>| {
        element
            .value()
            .attr("data-x")
            .unwrap()
            .parse::<f64>()
            .unwrap()
    };
    assert!(x(saturday) > x(friday));
    let first = html
        .select(&Selector::parse(".candle[data-date='2020-01-02']").unwrap())
        .next()
        .unwrap();
    // Six years and a one-day gap each take exactly one observed-date step.
    assert!(((x(friday) - x(first)) - (x(saturday) - x(friday))).abs() < 0.00001);
}

#[test]
fn missing_prices_show_an_explanation_while_saved_scores_remain_visible() {
    let directory = tempfile::tempdir().unwrap();
    saved_ranking(
        directory.path(),
        "saved",
        "2026-09-18",
        "2026-09-18T12:00:00Z",
        json!(2),
    );
    let html = ParsedHtml::parse_document(&history_page(&card(directory.path(), "KGHM")));
    assert!(text(&html, ".candle").is_empty());
    assert_eq!(
        text(&html, ".price-score-chart .score-bar title"),
        ["2026-09-18: 2 · oryginalny"]
    );
    assert_eq!(
        text(&html, ".chart-panel .missing"),
        ["Brak zapisanej historii OHLC."]
    );
}

#[test]
fn company_without_short_files_has_a_message_without_a_zero_chart() {
    let directory = tempfile::tempdir().unwrap();
    write_json(directory.path(), "history.json", &ohlc_history("KGHM"));
    let html = ParsedHtml::parse_document(&board_page(directory.path()));
    assert_eq!(
        text(&html, ".missing"),
        ["brak zapisanych odczytów rejestru"]
    );
}

#[test]
fn weekly_grouping_handles_iso_year_boundaries_and_missing_weeks() {
    use crate::charts::ShortTotal;
    let observation = |at: &str, total| ShortTotal {
        fetched_at: at.parse().unwrap(),
        total: Decimal::from(total),
    };
    let readings = [
        observation("2021-01-18T10:00:00Z", 6),
        observation("2021-01-04T10:00:00Z", 4),
        observation("2020-12-31T10:00:00Z", 2),
        observation("2021-01-01T10:00:00Z", 3),
    ];
    let weeks = crate::weekly_shorts::group(&readings);
    assert_eq!(
        weeks
            .iter()
            .map(|week| week.week.to_string())
            .collect::<Vec<_>>(),
        ["2020-12-28", "2021-01-04", "2021-01-18"]
    );
    assert_eq!(weeks[0].total, Decimal::from(3));
    assert_eq!(weeks[1].total, Decimal::from(4));
    assert_eq!(weeks[2].total, Decimal::from(6));
}

fn seasonal_history(years: i32) -> Value {
    let mut candles = Vec::new();
    for year in (2026 - years)..2026 {
        candles.extend([
            json!({"date":format!("{year}-08-31"), "close":100}),
            json!({"date":format!("{year}-09-02"), "close":100}),
            json!({"date":format!("{year}-09-28"), "close":if year == 2026 - years { 120 } else { 110 }}),
        ]);
    }
    candles.extend([
        json!({"date":"2026-09-01", "close":100}),
        json!({"date":"2026-09-18", "close":105}),
        json!({"date":"2026-09-30", "close":1000}),
    ]);
    json!({"instrument":{"code":"KGHM"}, "fetched_at":"2026-09-19T10:00:00Z", "candles":candles})
}

#[test]
fn six_years_show_the_full_mean_and_five_year_path_without_ten_years() {
    let directory = tempfile::tempdir().unwrap();
    write_json(directory.path(), "history.json", &seasonal_history(6));
    let company = card(directory.path(), "KGHM");
    let data = crate::seasonality::calculate(&company.closes, as_of()).unwrap();
    assert_eq!(data.years, 6);
    assert_eq!(
        data.mean,
        company.scores.technical.as_ref().unwrap().explanation.r
    );
    assert_eq!(data.current, [Decimal::ZERO, Decimal::new(5, 2)]);
    assert_eq!(
        data.five.as_ref().unwrap(),
        &[Decimal::ZERO, Decimal::new(1, 1)]
    );
    assert!(data.ten.is_none());
    let html = ParsedHtml::parse_document(
        &render_seasonality(&company, as_of(), &["KGHM".into(), "PGE".into()]).unwrap(),
    );
    assert_eq!(text(&html, ".season-summary strong"), ["11.6667%"]);
    assert_eq!(years_label(2), "2 lata");
    assert!(text(&html, ".season-summary h2")[0].contains("Wrzesień 2026"));
    for kind in ["current", "all", "five"] {
        assert_eq!(text(&html, &format!("svg [data-series={kind}]")).len(), 1);
    }
    assert!(text(&html, "svg [data-series=ten]").is_empty());
    assert_eq!(text(&html, ".seasonality-chart").len(), 1);
    assert!(text(&html, "svg")[0].contains("Sesja miesiąca"));
    assert_eq!(text(&html, "select option[selected]"), ["KGHM"]);
}

#[test]
fn seasonal_path_thresholds_use_completed_years_only_and_start_at_zero() {
    for years in [0, 4, 5, 9, 10] {
        let candles: Vec<crate::technical::CloseCandle> =
            serde_json::from_value(seasonal_history(years)["candles"].take()).unwrap();
        let data = crate::seasonality::calculate(&candles, as_of()).unwrap();
        assert_eq!(data.years, years as usize);
        assert_eq!(data.five.is_some(), years >= 5);
        assert_eq!(data.ten.is_some(), years >= 10);
        assert_eq!(data.current.first(), Some(&Decimal::ZERO));
        if years > 0 {
            assert_eq!(data.all.first(), Some(&Decimal::ZERO));
        } else {
            assert!(data.all.is_empty());
            assert!(data.mean.is_none());
        }
    }
}

#[test]
fn seasonal_mean_preserves_the_scorers_adjusted_price_and_skips_missing_previous_months() {
    let candles: Vec<crate::technical::CloseCandle> = serde_json::from_value(json!([
        {"date":"2024-09-02", "close":100}, {"date":"2024-09-30", "close":500},
        {"date":"2025-08-29", "close":100, "adjusted_close":100},
        {"date":"2025-09-02", "close":100, "adjusted_close":100},
        {"date":"2025-09-30", "close":80, "adjusted_close":110}
    ]))
    .unwrap();
    let data = crate::seasonality::calculate(&candles, as_of()).unwrap();
    assert_eq!(data.mean, Some(Decimal::new(1, 1)));
    assert_eq!(data.years, 1);
    assert_eq!(data.all, [Decimal::ZERO, Decimal::new(1, 1)]);
    assert!(data.current.is_empty());
}

#[test]
fn seasonality_in_january_uses_december_of_the_preceding_year() {
    let candles: Vec<crate::technical::CloseCandle> = serde_json::from_value(json!([
        {"date":"2024-12-31", "close":100}, {"date":"2025-01-02", "close":100},
        {"date":"2025-01-31", "close":110}, {"date":"2026-01-02", "close":200}
    ]))
    .unwrap();
    let data =
        crate::seasonality::calculate(&candles, NaiveDate::from_ymd_opt(2026, 1, 5).unwrap())
            .unwrap();
    assert_eq!(data.mean, Some(Decimal::new(1, 1)));
    assert_eq!(data.years, 1);
    assert_eq!(data.current, [Decimal::ZERO]);
}

#[test]
fn knf_board_has_multiple_companies_and_keeps_missing_observations_blank() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for (code, name, at, value) in [
        ("KGHM", "old", "2026-09-08T12:00:00Z", Some("1.5")),
        ("KGHM", "new", "2026-09-18T12:00:00Z", None),
        ("PGE", "old", "2026-09-08T12:00:00Z", Some("0.7")),
    ] {
        let positions = value
            .map(|value| {
                json!([{"holder":"Holder", "net_short_position_percent":value,
            "position_date":"2026-09-07", "modify_date":"2026-09-07"}])
            })
            .unwrap_or(json!([]));
        write_json(
            root,
            &format!("{code}/{name}/shorts.json"),
            &json!({"code":code, "isin":format!("fixture-{code}"), "fetched_at":at, "positions":positions}),
        );
    }
    let index = ArchiveIndex::read(root).unwrap();
    let board = crate::weekly_shorts::board(
        &index,
        &["KGHM".into(), "PGE".into(), "PKOBP".into()],
        as_of(),
    );
    let html = ParsedHtml::parse_document(&render_shorts(&board, as_of()));
    assert_eq!(
        text(&html, ".knf-history tbody th"),
        ["KGHM", "PGE", "PKOBP"]
    );
    assert_eq!(
        text(&html, ".knf-board thead .weekly-heading"),
        ["2026-W37", "2026-W38"]
    );
    assert_eq!(
        text(&html, ".knf-board tbody .weekly-total"),
        ["1.5", "0", "0.7", "", "", ""]
    );
}

#[test]
fn a_known_company_without_archives_has_one_short_seasonality_message() {
    let directory = tempfile::tempdir().unwrap();
    let company = card(directory.path(), "KGHM");
    let html = ParsedHtml::parse_document(
        &render_seasonality(&company, as_of(), &["KGHM".into()]).unwrap(),
    );
    assert!(text(&html, "svg, .season-summary").is_empty());
}

#[test]
fn knf_points_follow_weekly_changes_in_both_the_ranking_and_board() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    for (code, observations) in [
        ("KRUK", ["2.34", "2.30", "2.81", "2.75"]),
        ("ALLEGRO", ["0.76", "0.66", "0.66", "0.66"]),
        ("PGE", ["0", "0.6", "0.6", "0.6"]),
    ] {
        for (index, (at, total)) in [
            "2026-11-06T10:00:00Z",
            "2026-11-09T19:00:00Z",
            "2026-11-10T20:00:00Z",
            "2026-11-11T16:00:00Z",
        ]
        .into_iter()
        .zip(observations)
        .enumerate()
        {
            let positions = if total == "0" {
                json!([])
            } else {
                json!([{"holder":"Holder", "net_short_position_percent":total, "position_date":"2026-11-05", "modify_date":"2026-11-06"}])
            };
            write_json(
                root,
                &format!("{code}/{index}/shorts.json"),
                &json!({
                    "code":code, "isin":format!("fixture-{code}"), "fetched_at":at,
                    "positions":positions
                }),
            );
        }
    }
    write_json(
        root,
        "KRUK/future/shorts.json",
        &json!({
            "code":"KRUK", "isin":"fixture-KRUK", "fetched_at":"2026-11-16T10:00:00Z", "positions":[]
        }),
    );
    let index = ArchiveIndex::read(root).unwrap();
    let date = NaiveDate::from_ymd_opt(2026, 11, 11).unwrap();
    let board = crate::weekly_shorts::board(
        &index,
        &["KRUK".into(), "ALLEGRO".into(), "PGE".into()],
        date,
    );
    let ranking = rank_directory(root, date).unwrap();
    for row in &board.rows {
        let company = scorecard::load(&index, &row.code, date).unwrap();
        assert_eq!(company.scores.row.sentiment_score, row.sentiment_score);
        assert_eq!(
            company.scores.newer_shorts.unwrap().fetched_at.date_naive(),
            date
        );
        assert_eq!(
            company.scores.older_shorts.unwrap().fetched_at.date_naive(),
            NaiveDate::from_ymd_opt(2026, 11, 6).unwrap()
        );
        assert_eq!(
            row.sentiment_score,
            ranking
                .rows
                .iter()
                .find(|ranked| ranked.code == row.code)
                .unwrap()
                .sentiment_score
        );
    }
    let html = ParsedHtml::parse_document(&render_shorts(&board, date));
    assert_eq!(text(&html, "tr[data-code=KRUK] .sentiment-point"), ["−1"]);
    assert_eq!(
        text(&html, "tr[data-code=KRUK] .weekly-total"),
        ["2.34", "2.75"]
    );
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .sentiment-point"),
        ["+1"]
    );
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .weekly-total"),
        ["0.76", "0.66"]
    );
    let weekly = html
        .select(&Selector::parse("tr[data-code=KRUK] .weekly-total").unwrap())
        .last()
        .unwrap();
    assert_eq!(
        weekly.value().attr("title"),
        Some("Ostatni odczyt: 2026-11-11 16:00 UTC")
    );
    assert_eq!(text(&html, "tr[data-code=KRUK] .knf-delta"), ["+0,41 p.p."]);
    assert_eq!(text(&html, "tr[data-code=KRUK] .knf-relative"), ["+17,52%"]);
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .knf-delta"),
        ["−0,10 p.p."]
    );
    assert_eq!(
        text(&html, "tr[data-code=ALLEGRO] .knf-relative"),
        ["−13,16%"]
    );
    assert_eq!(text(&html, "tr[data-code=PGE] .knf-delta"), ["+0,60 p.p."]);
    assert_eq!(text(&html, "tr[data-code=PGE] .knf-relative"), ["—"]);
    assert_eq!(text(&html, "tr[data-code=PGE] .sentiment-point"), ["−1"]);
}

#[test]
fn missing_comparison_does_not_become_a_zero_point_on_the_knf_board() {
    let directory = tempfile::tempdir().unwrap();
    write_json(
        directory.path(),
        "shorts.json",
        &json!({
            "code":"KGHM", "isin":"PLKGHM000017", "fetched_at":"2026-09-19T12:00:00Z", "positions":[]
        }),
    );
    let html = ParsedHtml::parse_document(&board_page(directory.path()));
    assert_eq!(text(&html, ".sentiment-point"), ["—"]);
    assert_eq!(text(&html, ".knf-delta, .knf-relative"), ["—", "—"]);
    assert_eq!(text(&html, ".weekly-total"), ["0"]);
}

#[test]
fn history_shows_only_recalculations_and_rankings_of_the_current_version() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let saved = |day: &str, version: &str, score: i8| {
        write_json(
            root,
            &format!("rankings/{day}/ranking.json"),
            &json!({
                "computed_at": format!("{day}T12:00:00Z"),
                "as_of": day,
                "scoring_version": version,
                "rows": [{"code":"ALLEGRO", "final_score":score}]
            }),
        );
    };
    saved("2026-11-20", "v2-weekly-sentiment", 5);
    saved("2026-12-10", "v9-financials-four-metrics", 7);
    saved("2026-12-11", "v9-financials-four-metrics", 7);
    saved("2026-12-12", crate::ranking::SCORING_VERSION, 2);
    let (mut archive, rankings) = ArchiveIndex::scan(root).unwrap();
    archive.load_scores(rankings, Some(RECALCULATED_SCORES));
    let company = scorecard::load(&archive, "ALLEGRO", "2026-12-12".parse().unwrap()).unwrap();
    let html = ParsedHtml::parse_document(&history_page(&company));
    let bars = Selector::parse(".score-chart [data-score]").unwrap();
    let points: Vec<_> = html
        .select(&bars)
        .map(|bar| bar.value().attr("data-score").unwrap())
        .collect();
    assert!(points.len() > 5);
    assert_eq!(
        text(&html, ".score-chart [data-origin=oryginalny] title"),
        ["2026-12-12: 2 · oryginalny"]
    );
    assert_eq!(
        html.select(&Selector::parse(".score-chart [data-origin=odtworzony]").unwrap())
            .count(),
        points.len() - 1
    );
    for (date, score) in [
        ("2026-11-20", "4"),
        ("2026-12-09", "6"),
        ("2026-12-10", "6"),
        ("2026-12-12", "2"),
    ] {
        let point = Selector::parse(&format!(".score-chart [data-date='{date}']")).unwrap();
        assert_eq!(
            html.select(&point)
                .next()
                .unwrap()
                .value()
                .attr("data-score"),
            Some(score)
        );
    }
    let outdated = Selector::parse(".score-chart [data-date='2026-12-11']").unwrap();
    assert!(html.select(&outdated).next().is_none());
}

#[test]
fn history_uses_a_three_month_window_and_fixed_score_scale() {
    let directory = tempfile::tempdir().unwrap();
    write_json(directory.path(), "history.json", &ohlc_history("KGHM"));
    let mut company = card(directory.path(), "KGHM");
    company.saved_scores = [("2026-09-04", None), ("2026-09-05", Some(1))]
        .into_iter()
        .map(|(date, score)| crate::company_archive::SavedScore {
            date: date.parse().unwrap(),
            score,
            reconstructed: true,
        })
        .collect();
    let html = ParsedHtml::parse_document(&history_page(&company));
    let panel = html
        .select(&Selector::parse("[data-history-chart]").unwrap())
        .next()
        .unwrap();
    assert_eq!(panel.value().attr("data-first-score"), Some("2026-09-05"));
    let svg = panel
        .select(&Selector::parse("svg").unwrap())
        .next()
        .unwrap();
    assert_eq!(svg.value().attr("data-quarter-start"), Some("2026-06-18"));
    assert_eq!(
        text(&html, ".score-chart .axis-label"),
        ["−7", "−7", "0", "0", "+7", "+7"]
    );
}

#[test]
fn pepco_card_scores_negative_debt_and_distinguishes_zero_from_missing_inputs() {
    let root =
        FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../research/return-validation/replay/data");
    let archive = ArchiveIndex::read(&root).unwrap();
    let company = scorecard::load(&archive, "PEPCO", crate::gics_norms::FROZEN_ON).unwrap();
    let html = ParsedHtml::parse_document(&render_company(&company));
    assert!(text(&html, ".report-summary, .metric-rule").is_empty());
    assert_eq!(
        text(&html, ".band:first-of-type .metric .score"),
        ["+1", "+1", "−1", "−1", "0"]
    );
    assert_eq!(
        text(
            &html,
            "[data-metric=debt_to_equity] .fundamental-comparison dd"
        ),
        ["-35,21", "2,0616"]
    );
    assert_eq!(company.scores.row.fundamental_score, Some(0));
    assert_eq!(company.scores.row.final_score, Some(2));
    let mut input: Value =
        serde_json::from_slice(&fs::read(root.join("PEPCO/fundamentals.json")).unwrap()).unwrap();
    input["fundamentals"]["long_term_liabilities"] = Value::Null;
    let tmp = tempfile::tempdir().unwrap();
    write_json(tmp.path(), "fundamentals.json", &input);
    let company = scorecard::load(
        &ArchiveIndex::read(tmp.path()).unwrap(),
        "PEPCO",
        crate::gics_norms::FROZEN_ON,
    )
    .unwrap();
    let html = ParsedHtml::parse_document(&render_company(&company));
    assert_eq!(
        text(&html, "[data-metric=debt_to_equity] .score"),
        ["Brak danych"]
    );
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
