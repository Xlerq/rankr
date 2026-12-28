use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instrument {
    pub isin: String,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    GpwNotoria,
    YahooFinance,
    KnfShorts,
}

/// An original response, including responses that could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawDocument {
    pub source: Source,
    pub instrument: Option<Instrument>,
    pub fetched_at: DateTime<Utc>,
    pub url: String,
    pub http_status: u16,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FundamentalSnapshot {
    pub instrument: Instrument,
    pub source: Source,
    pub source_url: String,
    pub fetched_at: DateTime<Utc>,
    pub fundamentals: Fundamentals,
}

/// One observation of the public KNF register, including companies with no entries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortsSnapshot {
    pub code: String,
    pub isin: String,
    pub fetched_at: DateTime<Utc>,
    pub positions: Vec<ShortPosition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShortPosition {
    pub holder: String,
    /// Percentage as published by KNF: 0.83 means 0.83%, not a fraction of 0.83.
    pub net_short_position_percent: Decimal,
    pub position_date: NaiveDate,
    pub modify_date: NaiveDate,
}

/// One daily OHLCV observation.
/// Decimal values retain the provider's precision without a floating-point conversion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyCandle {
    pub date: NaiveDate,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    /// Yahoo's split/dividend-adjusted close, kept separately from close.
    #[serde(default)]
    pub adjusted_close: Option<Decimal>,
    pub volume: Decimal,
}

pub(crate) fn is_placeholder_candle(ohlc: [Option<Decimal>; 4], volume: Option<Decimal>) -> bool {
    volume == Some(Decimal::ZERO) && ohlc[0].is_some() && ohlc == [ohlc[0]; 4]
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkippedCandleReason {
    MissingValues,
    InvalidValues,
    InvalidRange,
    UnfinishedSession,
    NoTrading,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedCandle {
    pub date: NaiveDate,
    pub reason: SkippedCandleReason,
}

/// Daily price history, including source corrections to earlier sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DailyPriceHistory {
    pub instrument: Instrument,
    pub symbol: String,
    pub currency: String,
    pub source: Source,
    pub source_url: String,
    pub fetched_at: DateTime<Utc>,
    pub candles: Vec<DailyCandle>,
    /// Rows skipped by the parser, before verified PZU gaps are filled for display and scoring.
    #[serde(default)]
    pub skipped_candles: Vec<SkippedCandle>,
    /// Dates filled from BiznesRadar instead of a zero-volume Yahoo placeholder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub biznesradar_dates: Vec<NaiveDate>,
}

/// Financial amounts retain the source's sign, currency and unit scale.
/// Reported ratios are dimensionless and are not multiplied by `unit_multiplier`.
/// `None` represents unavailable data; it must never be treated as zero.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fundamentals {
    pub report_period: String,
    pub currency: String,
    pub unit_multiplier: u32,
    pub consolidated: bool,

    pub revenue: Option<Decimal>,
    pub sales_profit: Option<Decimal>,
    pub other_operating_income: Option<Decimal>,
    pub operating_profit: Option<Decimal>,
    pub financial_income: Option<Decimal>,
    pub pretax_profit: Option<Decimal>,
    pub net_income_parent: Option<Decimal>,
    pub depreciation_amortization: Option<Decimal>,
    pub assets: Option<Decimal>,
    pub non_current_assets: Option<Decimal>,
    pub current_assets: Option<Decimal>,
    pub equity_parent: Option<Decimal>,
    pub share_capital: Option<Decimal>,
    pub long_term_liabilities: Option<Decimal>,
    pub short_term_liabilities: Option<Decimal>,
    pub operating_cash_flow: Option<Decimal>,
    pub investing_cash_flow: Option<Decimal>,
    pub capex: Option<Decimal>,
    pub financing_cash_flow: Option<Decimal>,
    pub net_cash_flow: Option<Decimal>,
    pub ebitda: Option<Decimal>,

    pub reported_roe: Option<Decimal>,
    pub reported_roa: Option<Decimal>,
    pub reported_current_ratio: Option<Decimal>,
    pub reported_quick_ratio: Option<Decimal>,
    pub reported_debt_service_ratio: Option<Decimal>,

    /// Unrecognized rows retain their original labels and displayed values.
    #[serde(default)]
    pub extra_fields: BTreeMap<String, String>,
}
