//! Collect complete quarterly observations from the banks' investor relations sites.

mod documents;
mod sheets;
mod statements;

use std::{io::Write, path::Path};

use anyhow::{Context, Result, ensure};
use chrono::{Datelike, NaiveDate};
use reqwest::Client;
use tempfile::NamedTempFile;
use tokio::task::JoinSet;

use crate::{
    bank_fundamentals::{BankReport, BankReports, REPORT_ARCHIVE},
    history::gics_map,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Bank {
    Alior,
    Erste,
    MBank,
    Pekao,
    Pko,
}

impl Bank {
    const ALL: [Self; 5] = [
        Self::Alior,
        Self::Erste,
        Self::MBank,
        Self::Pekao,
        Self::Pko,
    ];

    fn code(self) -> &'static str {
        match self {
            Self::Alior => "ALIOR",
            Self::Erste => "ERSTEPL",
            Self::MBank => "MBANK",
            Self::Pekao => "PEKAO",
            Self::Pko => "PKOBP",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct Quarter {
    year: i32,
    number: u32,
}

impl Quarter {
    fn containing(date: NaiveDate) -> Self {
        Self {
            year: date.year(),
            number: date.month0() / 3 + 1,
        }
    }

    fn from_serial(serial: i32) -> Self {
        Self {
            year: serial.div_euclid(4),
            number: serial.rem_euclid(4) as u32 + 1,
        }
    }

    fn serial(self) -> i32 {
        self.year * 4 + self.number as i32 - 1
    }

    fn end(self) -> NaiveDate {
        let day = if matches!(self.number, 2 | 3) { 30 } else { 31 };
        NaiveDate::from_ymd_opt(self.year, 3 * self.number, day).expect("valid quarter")
    }
}

fn pending(reports: &BankReports, bank: Bank, today: NaiveDate) -> Vec<Quarter> {
    // Older quarters are bundled for score history. Collect subsequent periods in
    // order, including missed quarters when the application was offline.
    let first = Quarter {
        year: 2026,
        number: 4,
    }
    .serial();
    (first..Quarter::containing(today).serial())
        .map(Quarter::from_serial)
        .filter(|quarter| !reports.has_report(bank.code(), quarter.end(), today))
        .collect()
}

pub(super) async fn refresh(directory: &Path, today: NaiveDate) -> Result<()> {
    let reports = BankReports::load(directory, gics_map()?)?;
    let client = crate::http::client()?;
    let mut jobs = JoinSet::new();
    for bank in Bank::ALL {
        let quarters = pending(&reports, bank, today);
        if quarters.is_empty() {
            continue;
        }
        let client = client.clone();
        let directory = directory.to_owned();
        jobs.spawn(async move {
            for quarter in quarters {
                match fetch_report(&client, bank, quarter, today).await {
                    Ok(Some(report)) => match save(&directory, &report) {
                        Ok(true) => eprintln!(
                            "{}: saved bank fundamentals for {}",
                            bank.code(),
                            quarter.end()
                        ),
                        Ok(false) => {}
                        Err(error) => {
                            eprintln!("{}: bank fundamentals archive: {error:#}", bank.code())
                        }
                    },
                    Ok(None) => eprintln!(
                        "{}: no complete bank report for {}",
                        bank.code(),
                        quarter.end()
                    ),
                    Err(error) => {
                        eprintln!(
                            "{}: bank fundamentals for {}: {error:#}",
                            bank.code(),
                            quarter.end()
                        );
                    }
                }
            }
        });
    }
    while let Some(result) = jobs.join_next().await {
        result?;
    }
    Ok(())
}

async fn fetch_report(
    client: &Client,
    bank: Bank,
    quarter: Quarter,
    today: NaiveDate,
) -> Result<Option<BankReport>> {
    let Some(sources) = documents::discover(client, bank, quarter).await? else {
        return Ok(None);
    };
    let (book, ratios, capital, prior) = tokio::try_join!(
        documents::download(client, &sources.financial),
        documents::optional_download(client, sources.ratios.as_ref()),
        documents::optional_download(client, sources.capital.as_ref()),
        documents::optional_download(client, sources.prior_ratios.as_ref()),
    )?;
    let report = tokio::task::spawn_blocking(move || {
        let mut workbook = sheets::Workbook::open(book)?;
        let data = workbook.financials(bank, quarter)?;
        let ratio_text = ratios.map(statements::text).transpose()?;
        let capital_text = capital.map(statements::text).transpose()?;
        let prior_text = prior.map(statements::text).transpose()?;
        let capital = statements::capital(
            bank,
            quarter,
            capital_text
                .as_deref()
                .or(ratio_text.as_deref())
                .context("missing capital document")?,
        )?;
        let cost_income_pct = match data.cost_income_pct {
            Some(value) => value,
            None => statements::erste_cost_income(
                ratio_text
                    .as_deref()
                    .context("missing Erste presentation")?,
                prior_text.as_deref(),
            )?,
        };
        let report = BankReport {
            code: bank.code().into(),
            quarter_end: quarter.end(),
            // Availability is recorded conservatively when the full set of source
            // material was first fetched. The scorer uses it from the next UTC day.
            published: today,
            net_income_ttm_pln_m: data.net_income_ttm_pln_m,
            equity_pln_m: data.equity_pln_m,
            equity_year_ago_pln_m: data.equity_year_ago_pln_m,
            npl_pct: data.npl_pct,
            cet1_pct: capital.0,
            required_cet1_pct: capital.1,
            cost_income_pct,
            financial_source: sources.financial.to_string(),
            ratio_source: if bank == Bank::Erste {
                sources
                    .ratios
                    .as_ref()
                    .unwrap_or(&sources.financial)
                    .to_string()
            } else {
                sources.financial.to_string()
            },
            capital_source: sources
                .capital
                .as_ref()
                .or(sources.ratios.as_ref())
                .unwrap()
                .to_string(),
        };
        ensure!(report.npl_pct <= rust_decimal::Decimal::ONE_HUNDRED);
        report.values()?;
        Ok::<_, anyhow::Error>(report)
    })
    .await??;
    Ok(Some(report))
}

fn save(directory: &Path, report: &BankReport) -> Result<bool> {
    let archive = directory.join(REPORT_ARCHIVE);
    std::fs::create_dir_all(&archive)?;
    let path = archive.join(format!("{}_{}.json", report.quarter_end, report.code));
    let mut file = NamedTempFile::new_in(&archive)?;
    serde_json::to_writer_pretty(&mut file, report)?;
    writeln!(file)?;
    file.as_file().sync_all()?;
    match file.persist_noclobber(&path) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error).with_context(|| format!("saving {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Days;
    use rust_decimal::Decimal;

    #[test]
    fn new_reports_change_bank_inputs_without_changing_the_frozen_norm() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let classifications = gics_map().unwrap();
        let quarter = Quarter {
            year: 2026,
            number: 4,
        };
        let observed = quarter.end() + Days::new(72);
        let ranking_day = observed.succ_opt().unwrap();
        let bundled = BankReports::load(root, classifications).unwrap();
        let reports = bundled.scores(ranking_day);
        assert!(pending(&bundled, Bank::Alior, quarter.end()).is_empty());
        assert_eq!(pending(&bundled, Bank::Alior, observed), [quarter]);

        for bank in Bank::ALL {
            let mut report = reports[bank.code()].report.clone();
            report.quarter_end = quarter.end();
            report.published = observed;
            report.net_income_ttm_pln_m *= Decimal::TWO;
            assert!(save(root, &report).unwrap());
            assert!(!save(root, &report).unwrap());
            let saved = BankReports::load(root, classifications).unwrap();
            assert!(pending(&saved, bank, observed).is_empty());
            assert_eq!(
                saved.scores(observed)[bank.code()].report.quarter_end,
                "2026-09-30".parse().unwrap()
            );
            let scores = saved.scores(ranking_day);
            let entry = &scores[bank.code()];
            assert_eq!(entry.report.quarter_end, quarter.end());
            assert_ne!(
                entry.metrics[0].value_pct,
                reports[bank.code()].metrics[0].value_pct
            );
            for (current, baseline) in entry.metrics.iter().zip(reports[bank.code()].metrics) {
                assert_eq!(current.reference_pct, baseline.reference_pct);
            }
        }
    }

    #[tokio::test]
    #[ignore = "downloads investor relations documents and requires pdftotext"]
    async fn investor_sources_parse_a_recent_quarter_and_annual_results() {
        let client = crate::http::client().unwrap();
        let published = "2026-12-02".parse().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let baseline = BankReports::load(directory.path(), gics_map().unwrap()).unwrap();
        let half_year = baseline.scores("2026-10-25".parse().unwrap());
        let third_quarter = baseline.scores(published);
        let mut jobs = JoinSet::new();
        for bank in Bank::ALL {
            let client = client.clone();
            let expected = [
                (
                    Quarter {
                        year: 2026,
                        number: 3,
                    },
                    Some(third_quarter[bank.code()].report.clone()),
                ),
                (
                    Quarter {
                        year: 2026,
                        number: 2,
                    },
                    Some(half_year[bank.code()].report.clone()),
                ),
                (
                    Quarter {
                        year: 2025,
                        number: 4,
                    },
                    None,
                ),
            ];
            jobs.spawn(async move {
                for (q, expected) in expected {
                    let result = fetch_report(&client, bank, q, published)
                        .await
                        .and_then(|report| report.context("no matching document links"));
                    let report = result.with_context(|| format!("{} {}", bank.code(), q.end()))?;
                    eprintln!("{} {}: imported", bank.code(), q.end());
                    if let Some(expected) = expected {
                        assert_eq!(
                            report.cet1_pct,
                            expected.cet1_pct,
                            "{} {}",
                            bank.code(),
                            q.end()
                        );
                        assert_eq!(
                            report.required_cet1_pct,
                            expected.required_cet1_pct,
                            "{} {}",
                            bank.code(),
                            q.end()
                        );
                        assert_eq!(
                            report.npl_pct,
                            expected.npl_pct,
                            "{} {}",
                            bank.code(),
                            q.end()
                        );
                        assert!(
                            (report.cost_income_pct - expected.cost_income_pct).abs()
                                <= rust_decimal::Decimal::new(1, 2),
                            "{} {} C/I: {} versus {}",
                            bank.code(),
                            q.end(),
                            report.cost_income_pct,
                            expected.cost_income_pct,
                        );
                        assert!(
                            (report.net_income_ttm_pln_m - expected.net_income_ttm_pln_m).abs()
                                <= rust_decimal::Decimal::ONE,
                            "{} {} TTM: {} versus {}",
                            bank.code(),
                            q.end(),
                            report.net_income_ttm_pln_m,
                            expected.net_income_ttm_pln_m,
                        );
                        assert!(
                            (report.equity_pln_m - expected.equity_pln_m).abs()
                                <= rust_decimal::Decimal::ONE,
                            "{} {} equity: {} versus {}",
                            bank.code(),
                            q.end(),
                            report.equity_pln_m,
                            expected.equity_pln_m,
                        );
                    }
                }
                Ok::<_, anyhow::Error>(())
            });
        }
        let mut errors = Vec::new();
        while let Some(task) = jobs.join_next().await {
            match task {
                Ok(Ok(())) => {}
                Ok(Err(err)) => errors.push(format!("{err:#}")),
                Err(err) => errors.push(err.to_string()),
            }
        }
        assert!(errors.is_empty(), "{}", errors.join("\n"));
    }
}
