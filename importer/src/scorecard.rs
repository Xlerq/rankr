//! Shared company scoring and the data used to explain it on the scorecard.

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, ensure};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::{
    archive::{SkippedFile, latest_by_company, latest_eligible_by_company},
    bank_fundamentals::BankPoints,
    charts::OhlcCandle,
    company_archive::{ArchiveIndex, CompanyCode, CompanyFiles, SavedScore, read_json},
    fundamental_points::{self, FundamentalPoints},
    fundamental_ratios,
    history::GicsEntry,
    model::{Fundamentals, ShortsSnapshot},
    price_repairs::verified_pzu_candles,
    ranking::{self, RankingRow},
    sentiment,
    technical::{self, CloseCandle, HistoryCandle, TechnicalScore},
};

pub(crate) struct CompanyCard {
    pub scores: CompanyScores,
    pub candles: Vec<OhlcCandle>,
    pub currency: String,
    pub saved_scores: Vec<SavedScore>,
    pub closes: Vec<CloseCandle>,
    pub historical_net_margin: Option<HistoricalNetMargin>,
    pub is_game_publisher: bool,
}

pub(crate) struct HistoricalNetMargin {
    pub median: Decimal,
    pub first_year: i32,
    pub last_year: i32,
}

#[derive(Deserialize)]
struct AnnualMarginInput<'a> {
    code: &'a str,
    period_end: NaiveDate,
    observed_on: NaiveDate,
    revenue: Option<Decimal>,
    net_income_parent: Option<Decimal>,
}

fn historical_net_margin(code: &str, as_of: NaiveDate) -> Option<HistoricalNetMargin> {
    let mut csv = csv::Reader::from_reader(
        include_bytes!("../../research/gics-norms/observations.csv").as_slice(),
    );
    let mut record = csv::StringRecord::new();
    let headers = csv
        .headers()
        .expect("bundled financial history headers")
        .clone();
    let mut ratios = Vec::new();
    while csv
        .read_record(&mut record)
        .expect("bundled financial history row")
    {
        let row: AnnualMarginInput<'_> = record
            .deserialize(Some(&headers))
            .expect("bundled financial history values");
        if row.code == code && row.period_end < as_of && row.observed_on <= as_of {
            let ratio = row
                .net_income_parent
                .zip(row.revenue.filter(|revenue| *revenue > Decimal::ZERO))
                .and_then(|(net, revenue)| net.checked_div(revenue));
            ratios.push((row.period_end.year(), ratio));
        }
    }
    ratios.sort_unstable_by_key(|(year, _)| *year);
    let [.., (first, Some(a)), (middle, Some(b)), (last, Some(c))] = ratios.as_slice() else {
        return None;
    };
    if *middle != first + 1 || *last != middle + 1 {
        return None;
    }
    let mut values = [*a, *b, *c];
    values.sort_unstable();
    Some(HistoricalNetMargin {
        median: values[1],
        first_year: *first,
        last_year: *last,
    })
}

pub(crate) struct CompanyScores {
    pub row: RankingRow,
    pub fundamental: Option<(FundamentalPoints, FundamentalReport)>,
    pub bank: Option<BankPoints>,
    pub is_bank: bool,
    pub technical: Option<TechnicalScore>,
    pub newer_shorts: Option<ShortsSnapshot>,
    pub older_shorts: Option<ShortsSnapshot>,
}

#[derive(Deserialize)]
pub(crate) struct FundamentalReport {
    instrument: CompanyCode,
    fetched_at: DateTime<Utc>,
    pub fundamentals: Fundamentals,
}

#[derive(Deserialize)]
struct History {
    instrument: CompanyCode,
    fetched_at: DateTime<Utc>,
    #[serde(default)]
    currency: String,
    candles: Vec<HistoryCandle>,
}

struct CompanyInputs {
    fundamental: Option<(FundamentalPoints, FundamentalReport)>,
    history: Option<History>,
    technical: Option<TechnicalScore>,
    closes: Vec<CloseCandle>,
    shorts: Vec<ShortsSnapshot>,
}

impl CompanyInputs {
    fn has_data(&self) -> bool {
        self.fundamental.is_some() || self.technical.is_some() || !self.shorts.is_empty()
    }

    fn scores(
        self,
        code: &str,
        gics: &GicsEntry,
        bank: Option<BankPoints>,
        as_of: NaiveDate,
    ) -> CompanyScores {
        let (newer_shorts, older_shorts) = ranking::shorts_pair(&self.shorts, as_of);
        let fundamental_score = if gics.is_bank() {
            bank.as_ref().and_then(BankPoints::total)
        } else {
            self.fundamental
                .as_ref()
                .and_then(|(points, _)| points.fundamental_score)
        };
        let technical_score = self
            .technical
            .as_ref()
            .and_then(|score| score.technical_score);
        let sentiment_score = sentiment::score(older_shorts.as_ref(), newer_shorts.as_ref());
        CompanyScores {
            row: RankingRow {
                code: code.to_owned(),
                gics_sector: gics.gics_sector.clone(),
                fundamental_score,
                technical_score,
                sentiment_score,
                final_score: ranking::combine_scores(
                    fundamental_score,
                    technical_score,
                    sentiment_score,
                ),
            },
            fundamental: self.fundamental,
            bank,
            is_bank: gics.is_bank(),
            technical: self.technical,
            newer_shorts,
            older_shorts,
        }
    }
}

pub(crate) fn load(index: &ArchiveIndex, code: &str, as_of: NaiveDate) -> Option<CompanyCard> {
    let gics = index.classifications.get(code)?;
    let empty = CompanyFiles::default();
    let files = index.company(code).unwrap_or(&empty);
    let mut skipped = Vec::new();
    let mut inputs = read_inputs(files, code, gics, as_of, &mut skipped);
    // Missing OHLC fields are never fabricated from close-only legacy data.
    let mut candles: Vec<_> = inputs
        .history
        .as_ref()
        .into_iter()
        .flat_map(|history| &history.candles)
        .filter(|candle| candle.close.date <= as_of && candle.has_valid_ohlc())
        .filter_map(|candle| {
            Some(OhlcCandle {
                date: candle.close.date,
                open: candle.open?,
                high: candle.high?,
                low: candle.low?,
                close: candle.close.close,
            })
        })
        .collect();
    candles.sort_by_key(|candle| candle.date);
    let bank = gics
        .is_bank()
        .then(|| index.banks.scores(as_of).remove(code))
        .flatten();
    let currency = inputs
        .history
        .take()
        .map(|history| history.currency)
        .unwrap_or_default();
    let closes = std::mem::take(&mut inputs.closes);
    Some(CompanyCard {
        scores: inputs.scores(code, gics, bank, as_of),
        candles,
        currency,
        saved_scores: files
            .scores
            .iter()
            .filter(|score| score.date <= as_of)
            .cloned()
            .collect(),
        closes,
        historical_net_margin: (gics.gics_industry_group_code == 5020)
            .then(|| historical_net_margin(code, as_of))
            .flatten(),
        is_game_publisher: gics.is_game_publisher,
    })
}

pub(crate) fn ranking_row(
    files: &CompanyFiles,
    code: &str,
    gics: &GicsEntry,
    bank: Option<BankPoints>,
    as_of: NaiveDate,
    skipped: &mut Vec<SkippedFile>,
) -> Option<RankingRow> {
    let inputs = read_inputs(files, code, gics, as_of, skipped);
    inputs
        .has_data()
        .then(|| inputs.scores(code, gics, bank, as_of).row)
}

fn read_inputs(
    files: &CompanyFiles,
    code: &str,
    gics: &GicsEntry,
    as_of: NaiveDate,
    skipped: &mut Vec<SkippedFile>,
) -> CompanyInputs {
    let fundamental = latest_eligible_by_company(
        files.fundamentals.iter().cloned(),
        skipped,
        |path| {
            read_company::<FundamentalReport>(path, "fundamentals", code, |report| {
                &report.instrument.code
            })
        },
        |report| (&report.instrument.code, report.fetched_at),
        |report| report.fetched_at.date_naive() <= as_of,
    )
    .remove(code)
    .and_then(|(source_file, report)| {
        let scored = fundamental_ratios::calculate(&report.fundamentals).and_then(|ratios| {
            fundamental_points::score_for_group(ratios, &report.fundamentals, gics, as_of)
        });
        match scored {
            Ok(points) => Some((points, report)),
            Err(error) => {
                skipped.push(SkippedFile {
                    source_file,
                    reason: format!("{code}: {error}"),
                });
                None
            }
        }
    });
    let selected = latest_by_company(
        files.histories.iter().cloned(),
        skipped,
        |path| read_company::<History>(path, "history", code, |history| &history.instrument.code),
        |history| (&history.instrument.code, history.fetched_at),
    )
    .remove(code);
    let mut history = None;
    let mut closes = Vec::new();
    let mut technical = None;
    if let Some((source_file, mut selected)) = selected {
        selected.candles.retain(|candle| !candle.is_placeholder());
        if code == "PZU" && selected.currency == "PLN" {
            let mut repairs: BTreeMap<_, _> = verified_pzu_candles()
                .iter()
                .take_while(|candle| candle.date <= as_of)
                .map(|candle| (candle.date, candle))
                .collect();
            for candle in selected
                .candles
                .iter()
                .filter(|candle| candle.has_valid_ohlc())
            {
                repairs.remove(&candle.close.date);
            }
            selected
                .candles
                .retain(|candle| !repairs.contains_key(&candle.close.date));
            selected
                .candles
                .extend(repairs.into_values().map(HistoryCandle::from));
        }
        closes.extend(selected.candles.iter().map(|candle| candle.close.clone()));
        match technical::score(&closes, as_of) {
            Ok(score) => technical = Some(score),
            Err(error) => skipped.push(SkippedFile {
                source_file,
                reason: format!("{code}: {error}"),
            }),
        }
        history = Some(selected);
    }
    let shorts = ranking::read_shorts_files(&files.shorts, code, skipped);
    CompanyInputs {
        fundamental,
        history,
        technical,
        closes,
        shorts,
    }
}

fn read_company<T: serde::de::DeserializeOwned>(
    path: &Path,
    kind: &str,
    code: &str,
    company: impl Fn(&T) -> &str,
) -> anyhow::Result<T> {
    let input = read_json(path).with_context(|| format!("invalid {kind} JSON"))?;
    ensure!(
        company(&input) == code,
        "unexpected company code in {kind} file"
    );
    Ok(input)
}
