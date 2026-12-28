use super::*;

fn seasonal_history(years: i32) -> Value {
    let mut candles = Vec::new();
    for year in (2026 - years)..2026 {
        let weekday = |month, day| {
            let mut date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
            while !crate::charts::is_weekday(date) {
                date = date.pred_opt().unwrap();
            }
            date
        };
        candles.extend([
            json!({"date":weekday(8, 31), "close":100}),
            json!({"date":weekday(9, 3), "close":100}),
            json!({"date":weekday(9, 28), "close":if year == 2026 - years { 120 } else { 110 }}),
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
    assert_eq!(data.current[&1], Decimal::ZERO);
    assert_eq!(data.current[&18], Decimal::new(5, 2));
    assert_eq!(data.current.len(), 2);
    assert_eq!(data.five.as_ref().unwrap()[&28], Decimal::new(1, 1));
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
    assert!(text(&html, "svg")[0].contains("Dzień miesiąca"));
    assert_eq!(&data.days[..6], &[1, 2, 3, 4, 7, 8]);
    assert!(text(&html, "circle[data-day='5'], circle[data-day='6']").is_empty());
    assert_eq!(
        text(&html, ".season-current circle[data-day='18']").len(),
        1
    );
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
        assert_eq!(data.current.values().next(), Some(&Decimal::ZERO));
        if years > 0 {
            assert_eq!(data.all.values().next(), Some(&Decimal::ZERO));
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
    assert_eq!(data.all[&29], Decimal::ZERO);
    assert_eq!(data.all[&30], Decimal::new(1, 1));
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
    assert_eq!(data.current[&2], Decimal::ZERO);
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
