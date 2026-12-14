//! Monthly returns use the previous month-end. Chart paths start at the first session.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use crate::technical::{self, CloseCandle, TechnicalError};

pub(crate) struct Seasonality {
    pub mean: Option<Decimal>,
    pub years: usize,
    pub current: Vec<Decimal>,
    pub all: Vec<Decimal>,
    pub five: Option<Vec<Decimal>>,
    pub ten: Option<Vec<Decimal>>,
}

pub(crate) fn calculate(
    candles: &[CloseCandle],
    as_of: NaiveDate,
) -> Result<Seasonality, TechnicalError> {
    let score = technical::score(candles, as_of)?;
    let mut months = BTreeMap::<(i32, u32), Vec<&CloseCandle>>::new();
    for candle in candles.iter().filter(|candle| candle.date <= as_of) {
        months
            .entry((candle.date.year(), candle.date.month()))
            .or_default()
            .push(candle);
    }
    for month in months.values_mut() {
        month.sort_by_key(|candle| candle.date);
    }
    let mut completed = Vec::new();
    for (&(year, month), candles) in months.iter().rev() {
        if month == as_of.month()
            && year < as_of.year()
            && months.contains_key(&technical::previous_month(year, month))
        {
            completed.push(normalize(candles)?);
        }
    }
    let current = months
        .get(&(as_of.year(), as_of.month()))
        .map(|candles| normalize(candles))
        .transpose()?
        .unwrap_or_default();
    Ok(Seasonality {
        mean: score.explanation.r,
        years: score.explanation.years,
        current,
        all: mean_path(&completed)?,
        five: completed.get(..5).map(mean_path).transpose()?,
        ten: completed.get(..10).map(mean_path).transpose()?,
    })
}

fn normalize(candles: &[&CloseCandle]) -> Result<Vec<Decimal>, TechnicalError> {
    let Some(first) = candles.first() else {
        return Ok(Vec::new());
    };
    let start = first.seasonal_price();
    if start <= Decimal::ZERO {
        return Err(TechnicalError::InvalidClose(first.date));
    }
    candles
        .iter()
        .map(|candle| {
            if candle.seasonal_price() <= Decimal::ZERO {
                return Err(TechnicalError::InvalidClose(candle.date));
            }
            candle
                .seasonal_price()
                .checked_div(start)
                .and_then(|ratio| ratio.checked_sub(Decimal::ONE))
                .ok_or(TechnicalError::Arithmetic)
        })
        .collect()
}

fn mean_path(paths: &[Vec<Decimal>]) -> Result<Vec<Decimal>, TechnicalError> {
    // Use only session indices observed in every selected year; never extend shorter months.
    let sessions = paths.iter().map(Vec::len).min().unwrap_or(0);
    (0..sessions)
        .map(|session| {
            paths
                .iter()
                .try_fold(Decimal::ZERO, |sum, path| {
                    sum.checked_add(path[session])
                        .ok_or(TechnicalError::Arithmetic)
                })?
                .checked_div(Decimal::from(paths.len() as u32))
                .ok_or(TechnicalError::Arithmetic)
        })
        .collect()
}

pub(crate) fn month_name(month: u32) -> &'static str {
    [
        "Styczeń",
        "Luty",
        "Marzec",
        "Kwiecień",
        "Maj",
        "Czerwiec",
        "Lipiec",
        "Sierpień",
        "Wrzesień",
        "Październik",
        "Listopad",
        "Grudzień",
    ][(month - 1) as usize]
}
