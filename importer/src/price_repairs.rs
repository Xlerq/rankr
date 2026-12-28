use std::{collections::BTreeSet, sync::OnceLock};

use anyhow::{Result, ensure};
use chrono::NaiveDate;
use chrono_tz::Europe::Warsaw;
use rust_decimal::Decimal;
use scraper::{Html, Selector};

use crate::model::{DailyCandle, DailyPriceHistory, SkippedCandleReason};

/// Yahoo supplied flat, zero-volume placeholders for these PZU sessions.
/// OHLC was checked against BiznesRadar and Stock Analysis. For 9 December,
/// the cross-check was the valid Yahoo candle. Adjusted close and volume come
/// from Stock Analysis. All rows are in PLN and follow the September dividend.
pub fn verified_pzu_candles() -> &'static [DailyCandle] {
    static REPAIRS: OnceLock<Vec<DailyCandle>> = OnceLock::new();
    REPAIRS.get_or_init(|| {
        csv::Reader::from_reader(include_bytes!("../../data/raw/pzu_price_repairs.csv").as_slice())
            .deserialize()
            .map(|row| row.expect("valid verified PZU candle"))
            .collect()
    })
}

const PZU_HISTORY: &str = "https://www.biznesradar.pl/notowania-historyczne/PZU";

pub(crate) async fn fill_recent_gaps(history: &mut DailyPriceHistory) -> Result<()> {
    let today = history.fetched_at.with_timezone(&Warsaw).date_naive();
    let last_verified = verified_pzu_candles().last().unwrap().date;
    let gaps: BTreeSet<_> = history
        .skipped_candles
        .iter()
        .filter(|row| {
            row.reason == SkippedCandleReason::NoTrading
                && row.date > last_verified
                && row.date < today
                && history
                    .candles
                    .binary_search_by_key(&row.date, |c| c.date)
                    .is_err()
        })
        .map(|row| row.date)
        .collect();
    if gaps.is_empty() {
        return Ok(());
    }

    let body = crate::http::client()?
        .get(PZU_HISTORY)
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    let repairs = parse_pzu_prices(&body, &gaps)?;
    eprintln!(
        "PZU: recovered {} of {} sessions from BiznesRadar",
        repairs.len(),
        gaps.len()
    );
    history
        .biznesradar_dates
        .extend(repairs.iter().map(|c| c.date));
    history.biznesradar_dates.sort_unstable();
    history.candles.extend(repairs);
    history.candles.sort_unstable_by_key(|c| c.date);
    Ok(())
}

fn parse_pzu_prices(body: &str, gaps: &BTreeSet<NaiveDate>) -> Result<Vec<DailyCandle>> {
    let html = Html::parse_document(body);
    let isin = Selector::parse("table.profileSummary td").unwrap();
    ensure!(
        html.select(&isin)
            .any(|cell| cell.text().any(|t| t.trim() == "PLPZU0000011")),
        "missing PZU identifier"
    );
    let rows = Selector::parse("table.qTableFull tr").unwrap();
    let cells = Selector::parse("th, td").unwrap();
    let mut rows = html.select(&rows).map(|row| {
        row.select(&cells)
            .map(|cell| cell.text().collect::<String>().trim().to_owned())
            .collect::<Vec<_>>()
    });
    ensure!(
        rows.next().is_some_and(|header| header
            == [
                "Data",
                "Otwarcie",
                "Max",
                "Min",
                "Zamknięcie",
                "Wolumen",
                "Obrót"
            ]),
        "unexpected PZU history columns"
    );
    let mut prices = Vec::new();
    for row in rows {
        let [date, open, high, low, close, volume, _] = row.as_slice() else {
            continue;
        };
        let date = NaiveDate::parse_from_str(date, "%d.%m.%Y")?;
        if !gaps.contains(&date) {
            continue;
        }
        let open: Decimal = open.parse()?;
        let high: Decimal = high.parse()?;
        let low: Decimal = low.parse()?;
        let close: Decimal = close.parse()?;
        let volume: Decimal = volume.replace(char::is_whitespace, "").parse()?;
        ensure!(
            volume > Decimal::ZERO
                && low > Decimal::ZERO
                && low <= open.min(close)
                && high >= open.max(close),
            "invalid PZU candle for {date}"
        );
        prices.push(DailyCandle {
            date,
            open,
            high,
            low,
            close,
            volume,
            adjusted_close: None,
        });
    }
    prices.sort_unstable_by_key(|c| c.date);
    ensure!(
        !prices.windows(2).any(|pair| pair[0].date == pair[1].date),
        "duplicate PZU date"
    );
    Ok(prices)
}

#[test]
fn biznesradar_fills_only_requested_pzu_dates_with_traded_prices() {
    let body = r#"<table class="profileSummary"><tr><td>PLPZU0000011</td></tr></table>
        <table class="qTableFull">
        <tr><th>Data</th><th>Otwarcie</th><th>Max</th><th>Min</th><th>Zamknięcie</th><th>Wolumen</th><th>Obrót</th></tr>
        <tr><td>23.12.2026</td><td>67.20</td><td>67.70</td><td>66.98</td><td>67.56</td><td>640 502</td><td>43 212 542</td></tr>
        <tr><td>22.12.2026</td><td>66.48</td><td>67.26</td><td>66.10</td><td>67.02</td><td>1 456 097</td><td>97 429 066</td></tr>
        </table>"#;
    let date = "2026-12-23".parse().unwrap();
    let gaps = BTreeSet::from([date]);
    let prices = parse_pzu_prices(body, &gaps).unwrap();
    assert_eq!(prices.len(), 1);
    assert_eq!(prices[0].date, date);
    assert_eq!(prices[0].close, Decimal::new(6756, 2));
    assert_eq!(prices[0].volume, Decimal::from(640502));
    assert_eq!(prices[0].adjusted_close, None);
    assert!(parse_pzu_prices(&body.replace("640 502", "0"), &gaps).is_err());
    assert!(parse_pzu_prices(&body.replace("PLPZU0000011", "other"), &gaps).is_err());
}
