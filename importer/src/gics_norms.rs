//! Read the scoring table embedded at build time. Calibration is an offline step.

use std::{collections::BTreeMap, sync::OnceLock};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;

pub(crate) const FROZEN_ON: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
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
pub struct Benchmark {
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

impl Metric {
    /// Apply the direction and domain limits shared by the ranking and sensitivity study.
    pub fn score(self, value: Decimal, benchmark: Benchmark) -> Option<i8> {
        let points = benchmark.points(value);
        Some(match self {
            // A negative ratio must never earn the low-debt bonus.
            Self::DebtToEquity if value < Decimal::ZERO => -1,
            Self::DebtToEquity | Self::Npl | Self::CostIncome => -points,
            Self::Cet1Headroom if value < Decimal::ONE => -1,
            Self::Cet1Headroom if value < Decimal::from(3) => points.min(0),
            Self::Roe | Self::Cet1Headroom => points,
            _ if value <= Decimal::ZERO => points.min(0),
            _ => points,
        })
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

pub fn benchmark(group: u16, metric: Metric) -> Option<Benchmark> {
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

#[cfg(test)]
mod reachable_scores {
    use super::*;
    use crate::{fundamental_points, fundamental_ratios, history, model::Fundamentals};

    #[test]
    fn complete_balanced_reports_reach_the_documented_extremes() {
        for entry in history::gics_map().unwrap().values() {
            if entry.is_bank() {
                continue;
            }
            let group = entry.gics_industry_group_code;
            let (min, max) = match group {
                4020 | 4030 => (-4, 4),
                5020 => (-5, 4),
                _ => (-5, 5),
            };
            for (profit, operating, equity, cash, expected) in
                [(1, 1, 20, -1, min), (600, 700, 1980, 10000, max)]
            {
                let report = Fundamentals {
                    report_period: "2025".into(),
                    revenue: Some(1000.into()),
                    assets: Some(2000.into()),
                    equity_parent: Some(Decimal::from(equity)),
                    short_term_liabilities: Some(Decimal::from(2000 - equity)),
                    long_term_liabilities: Some(Decimal::ZERO),
                    net_income_parent: Some(Decimal::from(profit)),
                    operating_profit: Some(Decimal::from(operating)),
                    operating_cash_flow: Some(Decimal::from(cash)),
                    ..Default::default()
                };
                let scored = fundamental_points::score_for_group(
                    fundamental_ratios::calculate(&report).unwrap(),
                    &report,
                    entry,
                    FROZEN_ON,
                )
                .unwrap();
                assert_eq!(scored.fundamental_score, Some(expected), "group {group}");
            }
        }
    }

    #[test]
    fn only_5020_has_no_positive_debt_point() {
        for (&(group, metric), &band) in benchmarks() {
            if metric == Metric::DebtToEquity {
                assert_eq!(metric.score(-Decimal::ONE, band), Some(-1));
                assert_eq!(
                    metric.score(Decimal::ZERO, band),
                    Some(if group == 5020 { 0 } else { 1 })
                );
                assert_eq!(
                    metric.score(band.median + band.half_width + Decimal::ONE, band),
                    Some(-1)
                );
            }
        }
    }
}
