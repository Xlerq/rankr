use super::*;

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
    let original = write("2026-10-29", "incompatible", Some(0));
    let original_contents = fs::read(&original).unwrap();
    write("2026-11-05", "incompatible", Some(0));
    write("2026-11-06", "incompatible", Some(0));
    write("2026-11-07", "incompatible", None);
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
    saved("2026-11-20", "incompatible", 5);
    saved("2026-12-10", "incompatible", 7);
    saved("2026-12-11", "incompatible", 7);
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
