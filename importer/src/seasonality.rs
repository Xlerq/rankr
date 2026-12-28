//! Monthly returns use the previous month-end. Chart paths start at the first session.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;

use crate::charts::is_weekday;
use crate::technical::{self, CloseCandle, TechnicalError};

pub(crate) type MonthPath = BTreeMap<u32, Decimal>;

pub(crate) struct Seasonality {
    pub days: Vec<u32>,
    pub mean: Option<Decimal>,
    pub years: usize,
    pub current: MonthPath,
    pub all: MonthPath,
    pub five: Option<MonthPath>,
    pub ten: Option<MonthPath>,
}

pub(crate) fn calculate(
    candles: &[CloseCandle],
    as_of: NaiveDate,
) -> Result<Seasonality, TechnicalError> {
    let score = technical::score(candles, as_of)?;
    let days: Vec<_> = (1..=31)
        .filter_map(|day| as_of.with_day(day))
        .filter(|date| is_weekday(*date))
        .map(|date| date.day())
        .collect();
    let mut months = BTreeMap::<(i32, u32), Vec<&CloseCandle>>::new();
    for candle in candles
        .iter()
        .filter(|candle| candle.date <= as_of && is_weekday(candle.date))
    {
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
    let average = |paths: &[MonthPath]| mean_path(paths, &days);
    Ok(Seasonality {
        mean: score.explanation.r,
        years: score.explanation.years,
        current,
        all: average(&completed)?,
        five: completed.get(..5).map(average).transpose()?,
        ten: completed.get(..10).map(average).transpose()?,
        days,
    })
}

fn normalize(candles: &[&CloseCandle]) -> Result<MonthPath, TechnicalError> {
    let Some(first) = candles.first() else {
        return Ok(MonthPath::new());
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
                .map(|value| (candle.date.day(), value))
                .ok_or(TechnicalError::Arithmetic)
        })
        .collect()
}

fn mean_path(paths: &[MonthPath], days: &[u32]) -> Result<MonthPath, TechnicalError> {
    let mut mean = MonthPath::new();
    for &day in days {
        // Weekends differ between years. Use the last close known by this
        // calendar day and omit years whose first session is still ahead.
        let mut sum = Decimal::ZERO;
        let mut count = 0u32;
        for path in paths {
            if let Some((_, value)) = path.range(..=day).next_back() {
                sum = sum.checked_add(*value).ok_or(TechnicalError::Arithmetic)?;
                count += 1;
            }
        }
        if count > 0 {
            mean.insert(
                day,
                sum.checked_div(count.into())
                    .ok_or(TechnicalError::Arithmetic)?,
            );
        }
    }
    Ok(mean)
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
