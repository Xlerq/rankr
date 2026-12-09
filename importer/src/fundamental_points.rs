//! Fixed scoring thresholds for the company templates outside bank scoring.

use anyhow::Result;
use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::{
    fundamental_ratios::{FundamentalRatios, financial_asset_returns},
    gics_norms::{self, Benchmark, FROZEN_ON},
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
    let benchmarks = (as_of >= FROZEN_ON).then(|| {
        gics_norms::COMPANIES
            .map(|metric| gics_norms::benchmark(gics.gics_industry_group_code, metric))
    });
    let asset_returns =
        if as_of >= FROZEN_ON && matches!(gics.gics_industry_group_code, 4020 | 4030) {
            let values = financial_asset_returns(report)?;
            Some(std::array::from_fn(|index| {
                let benchmark = gics_norms::benchmark(
                    gics.gics_industry_group_code,
                    gics_norms::FINANCIAL_ASSET_RETURNS[index],
                );
                let value = values[index];
                let points = benchmark.zip(value).map(|(benchmark, value)| {
                    let points = benchmark.points(value);
                    if value <= Decimal::ZERO {
                        points.min(0)
                    } else {
                        points
                    }
                });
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
        benchmarks,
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
    let fixed = [
        (Decimal::new(-2, 2), Decimal::new(2, 2)),
        (Decimal::new(-2, 2), Decimal::new(2, 2)),
        if financials {
            (Decimal::new(8, 2), Decimal::new(10, 2))
        } else {
            (Decimal::new(30, 2), Decimal::new(50, 2))
        },
        (Decimal::new(50, 2), Decimal::new(150, 2)),
        (Decimal::ZERO, Decimal::ONE),
    ];
    let values = ratios.values();
    let scores = std::array::from_fn(|metric| {
        let value = values[metric]?;
        if metric == 3 && value < Decimal::ZERO {
            return benchmarks.is_none().then_some(-1);
        }
        let points = match benchmarks {
            Some(benchmarks) => benchmarks[metric]?.points(value),
            None => {
                let (low, high) = fixed[metric];
                gics_norms::points(value, low, high)
            }
        };
        Some(match metric {
            3 => -points,
            _ if benchmarks.is_some() && value <= Decimal::ZERO => points.min(0),
            _ => points,
        })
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
