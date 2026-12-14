//! Technical score: calendar-month seasonality points plus SMA200 trend points.
//! Only daily closes strictly before the ranking date participate.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::Deserialize;
use thiserror::Error;

const SMA_SESSIONS: usize = 200;
const MAX_CANDLE_AGE_DAYS: i64 = 10;

#[derive(Debug, Clone, Deserialize)]
pub struct CloseCandle {
    pub date: NaiveDate,
    pub close: Decimal,
    #[serde(default)]
    pub adjusted_close: Option<Decimal>,
}

impl CloseCandle {
    pub(crate) fn seasonal_price(&self) -> Decimal {
        self.adjusted_close.unwrap_or(self.close)
    }
}

/// Older archives can omit OHLC and volume. Only complete flat OHLC with
/// explicit zero volume is treated as a placeholder.
#[derive(Deserialize)]
pub(crate) struct HistoryCandle {
    #[serde(flatten)]
    pub close: CloseCandle,
    pub open: Option<Decimal>,
    pub high: Option<Decimal>,
    pub low: Option<Decimal>,
    volume: Option<Decimal>,
}

impl HistoryCandle {
    pub fn has_valid_ohlc(&self) -> bool {
        let (Some(open), Some(high), Some(low)) = (self.open, self.high, self.low) else {
            return false;
        };
        low > Decimal::ZERO
            && low <= open.min(self.close.close)
            && high >= open.max(self.close.close)
    }

    pub fn is_placeholder(&self) -> bool {
        crate::model::is_placeholder_candle(
            [self.open, self.high, self.low, Some(self.close.close)],
            self.volume,
        )
    }
}

impl From<&crate::model::DailyCandle> for HistoryCandle {
    fn from(candle: &crate::model::DailyCandle) -> Self {
        Self {
            close: CloseCandle {
                date: candle.date,
                close: candle.close,
                adjusted_close: candle.adjusted_close,
            },
            open: Some(candle.open),
            high: Some(candle.high),
            low: Some(candle.low),
            volume: Some(candle.volume),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct TechnicalScore {
    pub seasonality_points: Option<i8>,
    pub trend_points: i8,
    /// The sum requires seasonality and a recent close.
    pub technical_score: Option<i8>,
    pub(crate) stale: bool,
    pub explanation: TechnicalExplanation,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TechnicalExplanation {
    /// Mean return for the same calendar month in completed years.
    pub r: Option<Decimal>,
    pub years: usize,
    pub last_session: Option<NaiveDate>,
    pub close: Option<Decimal>,
    pub sma200: Option<Decimal>,
    /// Absolute distance from SMA200 as a fraction of that average.
    pub d: Option<Decimal>,
    pub trend_sessions: usize,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TechnicalError {
    #[error("duplicate daily close for {0}")]
    DuplicateDate(NaiveDate),
    #[error("close must be positive on {0}")]
    InvalidClose(NaiveDate),
    #[error("technical calculation exceeds Decimal precision/range")]
    Arithmetic,
}

/// Only sessions before `as_of` affect the result. A stale close still
/// contributes to the explanation but cannot produce a technical score.
pub fn score(candles: &[CloseCandle], as_of: NaiveDate) -> Result<TechnicalScore, TechnicalError> {
    let past = validated_closes(candles, as_of)?;
    let (mean_return, years) = seasonality(&past, as_of)?;
    let threshold = Decimal::new(2, 2);
    let seasonality_points = mean_return.map(|value| {
        if value > threshold {
            1
        } else if value < -threshold {
            -1
        } else {
            0
        }
    });
    let last = past.last();
    let window = &past[past.len().saturating_sub(SMA_SESSIONS)..];
    let trend = trend(window)?;
    let stale = last.is_some_and(|candle| (as_of - candle.date).num_days() > MAX_CANDLE_AGE_DAYS);
    let technical_score = seasonality_points
        .filter(|_| !stale)
        .map(|points| points + trend.points);

    Ok(TechnicalScore {
        seasonality_points,
        trend_points: trend.points,
        technical_score,
        stale,
        explanation: TechnicalExplanation {
            r: mean_return,
            years,
            last_session: last.map(|candle| candle.date),
            close: last.map(|candle| candle.close),
            sma200: trend.average,
            d: trend.distance,
            trend_sessions: window.len(),
        },
    })
}

fn validated_closes(
    candles: &[CloseCandle],
    as_of: NaiveDate,
) -> Result<Vec<&CloseCandle>, TechnicalError> {
    let mut past: Vec<_> = candles
        .iter()
        .filter(|candle| candle.date < as_of)
        .collect();
    past.sort_unstable_by_key(|candle| candle.date);
    for (index, candle) in past.iter().enumerate() {
        if candle.close <= Decimal::ZERO
            || candle
                .adjusted_close
                .is_some_and(|close| close <= Decimal::ZERO)
        {
            return Err(TechnicalError::InvalidClose(candle.date));
        }
        if index > 0 && past[index - 1].date == candle.date {
            return Err(TechnicalError::DuplicateDate(candle.date));
        }
    }

    Ok(past)
}

#[derive(Default)]
struct Trend {
    average: Option<Decimal>,
    distance: Option<Decimal>,
    points: i8,
}

fn trend(window: &[&CloseCandle]) -> Result<Trend, TechnicalError> {
    // A short price history contributes zero points, with no SMA to display.
    if window.len() < SMA_SESSIONS {
        return Ok(Trend::default());
    }
    let sum = window.iter().try_fold(Decimal::ZERO, |sum, candle| {
        sum.checked_add(candle.close)
            .ok_or(TechnicalError::Arithmetic)
    })?;
    let sma = sum
        .checked_div(Decimal::from(SMA_SESSIONS as u32))
        .ok_or(TechnicalError::Arithmetic)?;
    let close = window[SMA_SESSIONS - 1].close;
    let difference = close
        .checked_sub(sma)
        .ok_or(TechnicalError::Arithmetic)?
        .abs();
    let distance = difference
        .checked_div(sma)
        .ok_or(TechnicalError::Arithmetic)?;
    let band = sma
        .checked_mul(Decimal::new(3, 2))
        .ok_or(TechnicalError::Arithmetic)?;
    // Compare price differences directly to avoid rounding at the 3% boundary.
    let points = if difference < band {
        0
    } else if close > sma {
        1
    } else {
        -1
    };
    Ok(Trend {
        average: Some(sma),
        distance: Some(distance),
        points,
    })
}

pub(crate) fn previous_month(year: i32, month: u32) -> (i32, u32) {
    if month == 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    }
}

fn seasonality(
    candles: &[&CloseCandle],
    as_of: NaiveDate,
) -> Result<(Option<Decimal>, usize), TechnicalError> {
    // Sorted input leaves the last available session of each calendar month.
    let month_ends: BTreeMap<_, _> = candles
        .iter()
        .map(|candle| {
            (
                (candle.date.year(), candle.date.month()),
                candle.seasonal_price(),
            )
        })
        .collect();
    let mut sum = Decimal::ZERO;
    let mut years = 0_u32;
    for (&(year, month), &close) in &month_ends {
        if month != as_of.month() || year >= as_of.year() {
            continue;
        }
        let previous = previous_month(year, month);
        let Some(&previous_close) = month_ends.get(&previous) else {
            continue;
        };
        let monthly_return = close
            .checked_div(previous_close)
            .and_then(|ratio| ratio.checked_sub(Decimal::ONE))
            .ok_or(TechnicalError::Arithmetic)?;
        sum = sum
            .checked_add(monthly_return)
            .ok_or(TechnicalError::Arithmetic)?;
        years += 1;
    }
    let mean = if years == 0 {
        None
    } else {
        Some(
            sum.checked_div(Decimal::from(years))
                .ok_or(TechnicalError::Arithmetic)?,
        )
    };
    Ok((mean, years as usize))
}
