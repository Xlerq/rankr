//! Shared company scoring and the data used to explain it on the scorecard.

use std::{collections::BTreeMap, path::PathBuf, sync::LazyLock};

use anyhow::Context;
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::{
    archive::{SkippedFile, read_json},
    bank_fundamentals::BankPoints,
    charts::{OhlcCandle, is_weekday},
    company_archive::{ArchiveIndex, CompanyCode, CompanyFiles, SavedScore},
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
struct AnnualReport {
    code: String,
    period_end: NaiveDate,
    observed_on: NaiveDate,
    revenue: Option<Decimal>,
    net_income_parent: Option<Decimal>,
}

static ANNUAL_REPORTS: LazyLock<Vec<AnnualReport>> = LazyLock::new(|| {
    let source = include_bytes!("../../research/gics-norms/observations.csv");
    csv::Reader::from_reader(source.as_slice())
        .into_deserialize()
        .collect::<Result<_, _>>()
        .expect("bundled financial history")
});

fn historical_net_margin(code: &str, as_of: NaiveDate) -> Option<HistoricalNetMargin> {
    let mut ratios = Vec::new();
    for row in ANNUAL_REPORTS.iter() {
        if row.code != code || row.period_end >= as_of || row.observed_on > as_of {
            continue;
        }
        let ratio = row
            .net_income_parent
            .zip(row.revenue.filter(|revenue| *revenue > Decimal::ZERO))
            .and_then(|(net, revenue)| net.checked_div(revenue));
        ratios.push((row.period_end.year(), ratio));
    }
    // The three most recent reports must be consecutive and complete.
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
        let (newer_shorts, older_shorts) = sentiment::weekly_pair(self.shorts.iter(), as_of);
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
        let sentiment_score = sentiment::score(older_shorts, newer_shorts);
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
            newer_shorts: newer_shorts.cloned(),
            older_shorts: older_shorts.cloned(),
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
        .filter(|candle| {
            candle.close.date <= as_of && is_weekday(candle.close.date) && candle.has_valid_ohlc()
        })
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
    let bank = if gics.is_bank() {
        index.banks.scores(as_of).remove(code)
    } else {
        None
    };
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
            .filter(|score| score.date <= as_of && is_weekday(score.date))
            .cloned()
            .collect(),
        closes,
        historical_net_margin: if gics.gics_industry_group_code == 5020 {
            historical_net_margin(code, as_of)
        } else {
            None
        },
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
    let fundamental = read_fundamentals(files, code, gics, as_of, skipped);
    let mut history = None;
    let mut closes = Vec::new();
    let mut technical = None;
    if let Some((source_file, mut selected)) =
        latest_report::<History>(&files.histories, skipped, code, "history", |history| {
            (&history.instrument.code, Some(history.fetched_at))
        })
    {
        selected.candles.retain(|candle| !candle.is_placeholder());
        if code == "PZU" && selected.currency == "PLN" {
            selected.fill_pzu_gaps(as_of);
        }
        closes.extend(selected.candles.iter().map(|candle| candle.close.clone()));
        match technical::score(&closes, as_of) {
            Ok(score) => technical = Some(score),
            Err(error) => skipped.push(SkippedFile::new(
                source_file,
                format_args!("{code}: {error}"),
            )),
        }
        history = Some(selected);
    }
    CompanyInputs {
        fundamental,
        history,
        technical,
        closes,
        shorts: files.shorts_snapshots(code, skipped),
    }
}

impl History {
    fn fill_pzu_gaps(&mut self, as_of: NaiveDate) {
        // A valid source candle always takes precedence over a repair.
        let mut repairs: BTreeMap<_, _> = verified_pzu_candles()
            .iter()
            .take_while(|candle| candle.date <= as_of)
            .map(|candle| (candle.date, candle))
            .collect();
        for candle in self.candles.iter().filter(|candle| candle.has_valid_ohlc()) {
            repairs.remove(&candle.close.date);
        }
        self.candles
            .retain(|candle| !repairs.contains_key(&candle.close.date));
        self.candles
            .extend(repairs.into_values().map(HistoryCandle::from));
    }
}

fn read_fundamentals(
    files: &CompanyFiles,
    code: &str,
    gics: &GicsEntry,
    as_of: NaiveDate,
    skipped: &mut Vec<SkippedFile>,
) -> Option<(FundamentalPoints, FundamentalReport)> {
    let (path, report) = latest_report::<FundamentalReport>(
        &files.fundamentals,
        skipped,
        code,
        "fundamentals",
        |report| {
            let time = report.fetched_at;
            (
                &report.instrument.code,
                (time.date_naive() <= as_of).then_some(time),
            )
        },
    )?;
    let result = fundamental_ratios::calculate(&report.fundamentals).and_then(|ratios| {
        fundamental_points::score_for_group(ratios, &report.fundamentals, gics, as_of)
    });
    match result {
        Ok(points) => Some((points, report)),
        Err(error) => {
            skipped.push(SkippedFile::new(path, format_args!("{code}: {error}")));
            None
        }
    }
}

// Files are already grouped by company. Equal timestamps keep the first lexical path.
fn latest_report<T: serde::de::DeserializeOwned>(
    paths: &[PathBuf],
    skipped: &mut Vec<SkippedFile>,
    code: &str,
    kind: &str,
    identify: impl Fn(&T) -> (&str, Option<DateTime<Utc>>),
) -> Option<(PathBuf, T)> {
    let mut latest_time = None;
    let mut latest = None;
    for path in paths {
        let report = match read_json::<T>(path).with_context(|| format!("invalid {kind} JSON")) {
            Ok(report) => report,
            Err(error) => {
                skipped.push(SkippedFile::new(path, error));
                continue;
            }
        };
        let (actual_code, time) = identify(&report);
        if actual_code != code {
            skipped.push(SkippedFile::new(
                path,
                format_args!("unexpected company code in {kind} file"),
            ));
        } else if time > latest_time {
            latest_time = time;
            latest = Some((path.clone(), report));
        }
    }
    latest
}
