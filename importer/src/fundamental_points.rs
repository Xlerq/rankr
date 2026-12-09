//! Peer-based and fallback thresholds for the templates outside bank scoring.

use rust_decimal::Decimal;

use crate::fundamental_ratios::FundamentalRatios;

#[derive(Debug, PartialEq, Eq)]
pub struct FundamentalPoints {
    pub ratios: FundamentalRatios,
    pub net_margin_points: Option<i8>,
    pub operating_margin_points: Option<i8>,
    pub equity_ratio_points: Option<i8>,
    pub debt_to_equity_points: Option<i8>,
    pub ocf_to_net_income_points: Option<i8>,
    pub fundamental_score: Option<i8>,
    pub(crate) peer_bands: [Option<PeerBand>; 5],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PeerBand {
    pub median: Decimal,
    pub low: Decimal,
    pub high: Decimal,
    pub count: usize,
}

const DEBT: usize = 3;
const EQUITY: usize = 2;

pub(crate) fn peer_bands(
    reports: &[&FundamentalRatios],
    financials: bool,
) -> [Option<PeerBand>; 5] {
    let widths = [
        Decimal::new(2, 2),
        Decimal::new(2, 2),
        Decimal::new(if financials { 1 } else { 10 }, 2),
        Decimal::new(50, 2),
        Decimal::new(50, 2),
    ];
    std::array::from_fn(|metric| {
        if financials && metric != EQUITY {
            return None;
        }
        let mut values: Vec<_> = reports
            .iter()
            .filter_map(|ratios| ratios.values()[metric])
            .filter(|value| metric != DEBT || *value >= Decimal::ZERO)
            .collect();
        let count = values.len();
        if count == 0 {
            return None;
        }
        values.sort_unstable();
        let middle = count / 2;
        let median = if count % 2 == 0 {
            let (left, right) = (values[middle - 1], values[middle]);
            if let Some(sum) = left.checked_add(right) {
                sum / Decimal::TWO
            } else {
                (left / Decimal::TWO).checked_add(right / Decimal::TWO)?
            }
        } else {
            values[middle]
        };
        let low = median.checked_sub(widths[metric]).unwrap_or(Decimal::MIN);
        let high = median.checked_add(widths[metric]).unwrap_or(Decimal::MAX);
        Some(PeerBand {
            median,
            low,
            // A nonpositive margin, equity ratio or cash conversion cannot earn +1.
            high: if metric == DEBT {
                high
            } else {
                high.max(Decimal::ZERO)
            },
            count,
        })
    })
}

/// Score ratios against the fixed thresholds when no peer benchmark is supplied.
pub fn score(ratios: FundamentalRatios, gics_sector_code: u16) -> FundamentalPoints {
    score_with_peers(ratios, gics_sector_code, [None; 5])
}

pub(crate) fn score_with_peers(
    mut ratios: FundamentalRatios,
    gics_sector_code: u16,
    peer_bands: [Option<PeerBand>; 5],
) -> FundamentalPoints {
    let financials = gics_sector_code == 40;
    if financials {
        ratios.net_margin = None;
        ratios.operating_margin = None;
        ratios.debt_to_equity = None;
        ratios.ocf_to_net_income = None;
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
        let (low, high) = peer_bands[metric].map_or(fixed[metric], |band| (band.low, band.high));
        let points = points(value, low, high);
        Some(if metric == DEBT {
            if value < Decimal::ZERO { -1 } else { -points }
        } else {
            points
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
        peer_bands,
    }
}

/// Both boundaries belong to the neutral band. Missing data stays missing.
fn points(value: Decimal, low: Decimal, high: Decimal) -> i8 {
    if value < low {
        -1
    } else if value > high {
        1
    } else {
        0
    }
}
