//! Read the scoring table embedded at build time. Calibration is an offline step.

use std::{collections::BTreeMap, sync::OnceLock};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;

pub(crate) const FROZEN_ON: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();

#[derive(Clone, Copy, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Metric {
    NetMargin,
    OperatingMargin,
    EquityRatio,
    DebtToEquity,
    OcfToNetIncome,
    Roe,
    Npl,
    Cet1Headroom,
    CostIncome,
}

pub(crate) const COMPANIES: [Metric; 5] = [
    Metric::NetMargin,
    Metric::OperatingMargin,
    Metric::EquityRatio,
    Metric::DebtToEquity,
    Metric::OcfToNetIncome,
];
pub(crate) const BANKS: [Metric; 4] = [
    Metric::Roe,
    Metric::Npl,
    Metric::Cet1Headroom,
    Metric::CostIncome,
];

#[derive(Deserialize)]
struct Row {
    group: u16,
    metric: Metric,
    period_start: NaiveDate,
    period_end: NaiveDate,
    frozen_on: NaiveDate,
    companies: usize,
    observations: usize,
    average: Decimal,
}

pub(crate) fn average(group: u16, metric: Metric, as_of: NaiveDate) -> Option<Decimal> {
    if as_of < FROZEN_ON {
        return None;
    }
    static AVERAGES: OnceLock<BTreeMap<(u16, Metric), Decimal>> = OnceLock::new();
    let rows = AVERAGES.get_or_init(|| {
        let mut reader =
            csv::Reader::from_reader(include_bytes!("../../data/raw/gics_norms.csv").as_slice());
        let mut rows = BTreeMap::new();
        for row in reader.deserialize::<Row>() {
            let row = row.expect("valid bundled GICS average");
            assert!(
                row.companies >= 3
                    && row.observations > row.companies
                    && row.period_start < row.period_end
                    && row.period_end < row.frozen_on
                    && row.frozen_on == FROZEN_ON
            );
            assert!(rows.insert((row.group, row.metric), row.average).is_none());
        }
        rows
    });
    rows.get(&(group, metric)).copied()
}

pub(crate) fn tolerance(average: Decimal) -> Decimal {
    average.abs() / Decimal::TEN
}

// Used with a consistent direction across the company and bank templates.
pub(crate) fn points(value: Decimal, low: Decimal, high: Decimal) -> i8 {
    i8::from(value > high) - i8::from(value < low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_norms_cover_every_ranked_group() {
        for gics in crate::history::gics_map().unwrap().values() {
            let metrics: &[Metric] = match gics.gics_sector_code {
                40 if gics.is_bank() => &BANKS,
                40 => &[Metric::EquityRatio],
                _ => &COMPANIES,
            };
            for &metric in metrics {
                assert!(average(gics.gics_industry_group_code, metric, FROZEN_ON).is_some());
            }
        }
    }

    #[test]
    fn ten_percent_tolerance_includes_its_edges_for_a_positive_or_negative_average() {
        for center in [10, -10, 0].map(Decimal::from) {
            let width = tolerance(center);
            let low = center - width;
            let high = center + width;
            assert_eq!(points(low, low, high), 0);
            assert_eq!(points(high, low, high), 0);
            assert_eq!(points(low - Decimal::new(1, 2), low, high), -1);
            assert_eq!(points(high + Decimal::new(1, 2), low, high), 1);
        }
    }
}
