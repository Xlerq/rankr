//! Shared company scoring and the data used to explain it on the scorecard.

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, ensure};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::{
    archive::{SkippedFile, latest_by_company, latest_eligible_by_company},
    bank_fundamentals::BankPoints,
    charts::OhlcCandle,
    company_archive::{ArchiveIndex, CompanyCode, CompanyFiles, SavedScore, read_json},
    fundamental_points::{self, FundamentalPoints},
    fundamental_ratios::{self, FundamentalRatios},
    history::{FUNDAMENTAL_PEERS, GicsEntry},
    model::{Fundamentals, ShortsSnapshot},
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
}

pub(crate) struct CompanyScores {
    pub row: RankingRow,
    pub fundamental: Option<(FundamentalPoints, FundamentalReport)>,
    pub gics_group: u16,
    pub bank: Option<BankPoints>,
    pub is_bank: bool,
    pub technical: Option<TechnicalScore>,
    pub newer_shorts: Option<ShortsSnapshot>,
    pub older_shorts: Option<ShortsSnapshot>,
}

#[derive(Clone, Deserialize)]
pub(crate) struct FundamentalReport {
    instrument: ReportCompany,
    pub fetched_at: DateTime<Utc>,
    pub fundamentals: Fundamentals,
}

#[derive(Clone, Deserialize)]
struct ReportCompany {
    code: String,
    isin: Option<String>,
}

pub(crate) struct FundamentalInput {
    report: FundamentalReport,
    ratios: FundamentalRatios,
    group: u16,
}

pub(crate) fn load_fundamentals<'a>(
    index: &'a ArchiveIndex,
    group_filter: Option<u16>,
    as_of: NaiveDate,
    skipped: &mut Vec<SkippedFile>,
) -> BTreeMap<&'a str, FundamentalInput> {
    index
        .companies()
        .filter_map(|(code, files)| {
            let comparison = FUNDAMENTAL_PEERS.iter().find(|peer| peer.code == code);
            let group = index
                .classifications
                .get(code)
                .map(|gics| gics.gics_industry_group_code)
                .or(comparison.map(|peer| peer.group))?;
            if group_filter.is_some_and(|filter| filter != group) {
                return None;
            }
            let (source_file, report) = latest_eligible_by_company(
                files.fundamentals.iter().cloned(),
                skipped,
                |path| {
                    let report =
                        read_company::<FundamentalReport>(path, "fundamentals", code, |report| {
                            &report.instrument.code
                        })?;
                    if let Some(peer) = comparison {
                        ensure!(
                            report.instrument.isin.as_deref() == Some(peer.isin),
                            "unexpected ISIN in peer fundamentals file"
                        );
                    }
                    Ok(report)
                },
                |report| (&report.instrument.code, report.fetched_at),
                |report| report.fetched_at.date_naive() <= as_of,
            )
            .remove(code)?;
            match fundamental_ratios::calculate(&report.fundamentals) {
                Ok(ratios) => Some((
                    code.as_str(),
                    FundamentalInput {
                        report,
                        ratios,
                        group,
                    },
                )),
                Err(error) => {
                    skipped.push(SkippedFile {
                        source_file,
                        reason: format!("{code}: {error}"),
                    });
                    None
                }
            }
        })
        .collect()
}

fn score_fundamental(
    reports: &BTreeMap<&str, FundamentalInput>,
    code: &str,
    gics: &GicsEntry,
) -> Option<(FundamentalPoints, FundamentalReport)> {
    let subject = reports.get(code)?;
    let report = &subject.report.fundamentals;
    let bands = if gics.is_bank() {
        [None; 5]
    } else {
        let peers: Vec<_> = reports
            .iter()
            .filter_map(|(&peer_code, input)| {
                let peer = &input.report.fundamentals;
                (peer_code != code
                    && input.group == subject.group
                    && peer
                        .report_period
                        .eq_ignore_ascii_case(&report.report_period)
                    && peer.consolidated == report.consolidated)
                    .then_some(&input.ratios)
            })
            .collect();
        fundamental_points::peer_bands(&peers, gics.gics_sector_code == 40)
    };
    Some((
        fundamental_points::score_with_peers(subject.ratios.clone(), gics.gics_sector_code, bands),
        subject.report.clone(),
    ))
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
            bank.as_ref().map(BankPoints::total)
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
            gics_group: gics.gics_industry_group_code,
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
    let reports = load_fundamentals(
        index,
        Some(gics.gics_industry_group_code),
        as_of,
        &mut skipped,
    );
    let fundamental = score_fundamental(&reports, code, gics);
    let mut inputs = read_inputs(files, code, fundamental, as_of, &mut skipped);
    // Missing OHLC fields are never fabricated from close-only legacy data.
    let mut candles: Vec<_> = inputs
        .history
        .as_ref()
        .into_iter()
        .flat_map(|history| &history.candles)
        .filter_map(|candle| {
            let candle = OhlcCandle {
                date: candle.close.date,
                open: candle.open?,
                high: candle.high?,
                low: candle.low?,
                close: candle.close.close,
            };
            (candle.date <= as_of
                && candle.low > Decimal::ZERO
                && candle.low <= candle.open.min(candle.close)
                && candle.high >= candle.open.max(candle.close))
            .then_some(candle)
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
    })
}

pub(crate) fn ranking_row(
    files: &CompanyFiles,
    reports: &BTreeMap<&str, FundamentalInput>,
    code: &str,
    gics: &GicsEntry,
    bank: Option<BankPoints>,
    as_of: NaiveDate,
    skipped: &mut Vec<SkippedFile>,
) -> Option<RankingRow> {
    let fundamental = score_fundamental(reports, code, gics);
    let inputs = read_inputs(files, code, fundamental, as_of, skipped);
    inputs
        .has_data()
        .then(|| inputs.scores(code, gics, bank, as_of).row)
}

fn read_inputs(
    files: &CompanyFiles,
    code: &str,
    fundamental: Option<(FundamentalPoints, FundamentalReport)>,
    as_of: NaiveDate,
    skipped: &mut Vec<SkippedFile>,
) -> CompanyInputs {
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
