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
    NetReturnOnAssets,
    OperatingReturnOnAssets,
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
pub(crate) const FINANCIAL_ASSET_RETURNS: [Metric; 2] =
    [Metric::NetReturnOnAssets, Metric::OperatingReturnOnAssets];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Benchmark {
    pub median: Decimal,
    pub half_width: Decimal,
}

impl Benchmark {
    pub fn points(self, value: Decimal) -> i8 {
        points(
            value,
            self.median - self.half_width,
            self.median + self.half_width,
        )
    }
}

#[derive(Deserialize)]
struct Row {
    group: u16,
    metric: Metric,
    period_start: NaiveDate,
    period_end: NaiveDate,
    frozen_on: NaiveDate,
    companies: usize,
    observations: usize,
    median: Decimal,
    half_width: Decimal,
}

fn benchmarks() -> &'static BTreeMap<(u16, Metric), Benchmark> {
    static BENCHMARKS: OnceLock<BTreeMap<(u16, Metric), Benchmark>> = OnceLock::new();
    BENCHMARKS.get_or_init(|| {
        let mut reader =
            csv::Reader::from_reader(include_bytes!("../../data/raw/gics_norms.csv").as_slice());
        let mut rows = BTreeMap::new();
        for row in reader.deserialize::<Row>() {
            let row = row.expect("valid bundled GICS benchmark");
            assert!(
                row.companies >= 3
                    && row.observations > row.companies
                    && row.period_start < row.period_end
                    && row.period_end < row.frozen_on
                    && row.frozen_on == FROZEN_ON
                    && row.half_width > Decimal::ZERO
            );
            let benchmark = Benchmark {
                median: row.median,
                half_width: row.half_width,
            };
            assert!(rows.insert((row.group, row.metric), benchmark).is_none());
        }
        rows
    })
}

pub(crate) fn benchmark(group: u16, metric: Metric) -> Option<Benchmark> {
    benchmarks().get(&(group, metric)).copied()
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
                40 => &[
                    Metric::EquityRatio,
                    Metric::OcfToNetIncome,
                    Metric::NetReturnOnAssets,
                    Metric::OperatingReturnOnAssets,
                ],
                _ => &COMPANIES,
            };
            for &metric in metrics {
                assert!(benchmarks().contains_key(&(gics.gics_industry_group_code, metric)));
            }
        }
    }

    #[test]
    fn benchmark_edges_are_inclusive() {
        for median in [10, -10, 0].map(Decimal::from) {
            let width = Decimal::ONE;
            let low = median - width;
            let high = median + width;
            let benchmark = Benchmark {
                median,
                half_width: width,
            };
            assert_eq!(benchmark.points(low), 0);
            assert_eq!(benchmark.points(high), 0);
            assert_eq!(benchmark.points(low - Decimal::new(1, 2)), -1);
            assert_eq!(benchmark.points(high + Decimal::new(1, 2)), 1);
        }
    }
}
