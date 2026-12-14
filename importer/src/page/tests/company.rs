use super::*;
use chrono::Duration;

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
fn before_calibration_financial_cards_show_only_equity() {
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
