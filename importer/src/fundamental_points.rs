//! Apply the financial or non-financial template to the ratios in a company report.

use anyhow::Result;
use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::{
    fundamental_ratios::{FundamentalRatios, financial_asset_returns},
    gics_norms::{self, Benchmark, FROZEN_ON, Metric},
    history::GicsEntry,
    model::Fundamentals,
};

#[derive(Debug, PartialEq, Eq)]
pub struct FundamentalPoints {
    pub ratios: FundamentalRatios,
    pub net_margin_points: Option<i8>,
    pub operating_margin_points: Option<i8>,
    pub equity_ratio_points: Option<i8>,
    pub debt_to_equity_points: Option<i8>,
    pub ocf_to_net_income_points: Option<i8>,
    pub fundamental_score: Option<i8>,
    pub(crate) benchmarks: Option<[Option<Benchmark>; 5]>,
    pub(crate) asset_returns: Option<[ScoredReturn; 2]>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ScoredReturn {
    pub value: Option<Decimal>,
    pub benchmark: Option<Benchmark>,
    pub points: Option<i8>,
}

/// Score ratios against the original fixed sector thresholds.
pub fn score(ratios: FundamentalRatios, gics_sector_code: u16) -> FundamentalPoints {
    score_with_benchmarks(ratios, gics_sector_code, None, None)
}

pub(crate) fn score_for_group(
    ratios: FundamentalRatios,
    report: &Fundamentals,
    gics: &GicsEntry,
    as_of: NaiveDate,
) -> Result<FundamentalPoints> {
    if as_of < FROZEN_ON {
        return Ok(score(ratios, gics.gics_sector_code));
    }
    let group = gics.gics_industry_group_code;
    let benchmarks = gics_norms::COMPANIES.map(|metric| gics_norms::benchmark(group, metric));
    let asset_returns = if matches!(group, 4020 | 4030) {
        let values = financial_asset_returns(report)?;
        Some(std::array::from_fn(|index| {
            let metric = gics_norms::FINANCIAL_ASSET_RETURNS[index];
            let benchmark = gics_norms::benchmark(group, metric);
            let value = values[index];
            let points = benchmark
                .zip(value)
                .and_then(|(band, value)| metric.score(value, band));
            ScoredReturn {
                value,
                benchmark,
                points,
            }
        }))
    } else {
        None
    };
    Ok(score_with_benchmarks(
        ratios,
        gics.gics_sector_code,
        Some(benchmarks),
        asset_returns,
    ))
}

fn score_with_benchmarks(
    mut ratios: FundamentalRatios,
    gics_sector_code: u16,
    benchmarks: Option<[Option<Benchmark>; 5]>,
    asset_returns: Option<[ScoredReturn; 2]>,
) -> FundamentalPoints {
    let financials = gics_sector_code == 40;
    if financials {
        ratios.net_margin = None;
        ratios.operating_margin = None;
        ratios.debt_to_equity = None;
        if asset_returns.is_none() {
            ratios.ocf_to_net_income = None;
        }
    }
    let values = ratios.values();
    let scores = std::array::from_fn(|index| {
        let metric = gics_norms::COMPANIES[index];
        let value = values[index]?;
        match benchmarks {
            Some(bands) => metric.score(value, bands[index]?),
            None => fixed_points(metric, value, financials),
        }
    });
    let [
        net_margin_points,
        operating_margin_points,
        equity_ratio_points,
        debt_to_equity_points,
        ocf_to_net_income_points,
    ] = scores;
    let fundamental_score = scores
        .into_iter()
        .chain(asset_returns.iter().flatten().map(|metric| metric.points))
        .flatten()
        .reduce(|sum, value| sum + value);

    FundamentalPoints {
        ratios,
        net_margin_points,
        operating_margin_points,
        equity_ratio_points,
        debt_to_equity_points,
        ocf_to_net_income_points,
        fundamental_score,
        benchmarks,
        asset_returns,
    }
}

fn fixed_points(metric: Metric, value: Decimal, financials: bool) -> Option<i8> {
    let (low, high) = match metric {
        Metric::NetMargin | Metric::OperatingMargin => (Decimal::new(-2, 2), Decimal::new(2, 2)),
        Metric::EquityRatio if financials => (Decimal::new(8, 2), Decimal::new(10, 2)),
        Metric::EquityRatio => (Decimal::new(30, 2), Decimal::new(50, 2)),
        Metric::DebtToEquity if value < Decimal::ZERO => return Some(-1),
        Metric::DebtToEquity => (Decimal::new(50, 2), Decimal::new(150, 2)),
        Metric::OcfToNetIncome => (Decimal::ZERO, Decimal::ONE),
        _ => return None,
    };
    let points = gics_norms::points(value, low, high);
    Some(if metric == Metric::DebtToEquity {
        -points
    } else {
        points
    })
}
