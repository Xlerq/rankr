//! Sector-relative bank fundamentals from dated consolidated reports.

use std::{
    collections::BTreeMap,
    fs::{self, File},
    io,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use chrono::{Datelike, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{gics_norms, history::GicsEntry};

pub(crate) const BANKS: u16 = 4010;
const REPORTS_FILE: &str = "bank_fundamentals.csv";
pub(crate) const REPORT_ARCHIVE: &str = "bank_reports";

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct BankReport {
    pub code: String,
    pub quarter_end: NaiveDate,
    pub published: NaiveDate,
    pub net_income_ttm_pln_m: Decimal,
    pub equity_pln_m: Decimal,
    pub equity_year_ago_pln_m: Decimal,
    pub npl_pct: Decimal,
    pub cet1_pct: Decimal,
    pub required_cet1_pct: Decimal,
    pub cost_income_pct: Decimal,
    pub financial_source: String,
    pub ratio_source: String,
    pub capital_source: String,
}

impl BankReport {
    pub(crate) fn values(&self) -> Result<[Decimal; 4]> {
        ensure!(matches!(
            (self.quarter_end.month(), self.quarter_end.day()),
            (3, 31) | (6, 30) | (9, 30) | (12, 31)
        ));
        ensure!(self.published > self.quarter_end);
        ensure!(self.equity_pln_m > Decimal::ZERO && self.equity_year_ago_pln_m > Decimal::ZERO);
        for value in [
            self.npl_pct,
            self.cet1_pct,
            self.required_cet1_pct,
            self.cost_income_pct,
        ] {
            ensure!(value >= Decimal::ZERO);
        }
        for source in [
            &self.financial_source,
            &self.ratio_source,
            &self.capital_source,
        ] {
            ensure!(
                source.starts_with("https://"),
                "missing HTTPS report source"
            );
        }
        let roe = self
            .equity_pln_m
            .checked_add(self.equity_year_ago_pln_m)
            .and_then(|equity| equity.checked_div(Decimal::TWO))
            .and_then(|mean_equity| self.net_income_ttm_pln_m.checked_div(mean_equity))
            .and_then(|ratio| ratio.checked_mul(Decimal::ONE_HUNDRED))
            .context("ROE exceeds Decimal precision")?;
        // Decimal values near its maximum could overflow when measuring a median or a delta.
        ensure!(
            roe.abs() <= Decimal::from(1_000_000)
                && [
                    self.npl_pct,
                    self.cet1_pct,
                    self.required_cet1_pct,
                    self.cost_income_pct
                ]
                .into_iter()
                .all(|value| value <= Decimal::from(1_000_000)),
            "percentage out of range"
        );
        Ok([
            roe,
            self.npl_pct,
            self.cet1_pct - self.required_cet1_pct,
            self.cost_income_pct,
        ])
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct BankMetric {
    pub value_pct: Decimal,
    pub reference_pct: Option<Decimal>,
    pub points: Option<i8>,
}

#[derive(Clone, Debug)]
pub(crate) struct BankPoints {
    pub report: BankReport,
    pub metrics: [BankMetric; 4],
    pub uses_gics_benchmarks: bool,
}

impl BankPoints {
    pub fn total(&self) -> Option<i8> {
        self.metrics
            .iter()
            .filter_map(|metric| metric.points)
            .reduce(|sum, value| sum + value)
    }
}

struct Observation {
    report: BankReport,
    values: [Decimal; 4],
}

pub(crate) struct BankReports {
    periods: BTreeMap<NaiveDate, BTreeMap<String, Vec<Observation>>>,
    bank_count: usize,
}

impl BankReports {
    pub fn load(directory: &Path, classifications: &BTreeMap<String, GicsEntry>) -> Result<Self> {
        let mut reports = Self {
            periods: BTreeMap::new(),
            bank_count: classifications
                .values()
                .filter(|gics| gics.is_bank())
                .count(),
        };
        reports
            .read(
                include_bytes!("../../data/raw/bank_fundamentals.csv").as_slice(),
                classifications,
            )
            .context("reading bundled bank fundamentals")?;
        let path = directory.join(REPORTS_FILE);
        match File::open(&path) {
            Ok(file) => reports
                .read(file, classifications)
                .with_context(|| format!("reading {}", path.display()))?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).with_context(|| format!("opening {}", path.display())),
        }
        let archive = directory.join(REPORT_ARCHIVE);
        match fs::read_dir(&archive) {
            Ok(entries) => {
                for entry in entries {
                    let path = entry?.path();
                    if path.extension().is_none_or(|ext| ext != "json") {
                        continue;
                    }
                    let added = (|| {
                        let report = serde_json::from_reader(File::open(&path)?)?;
                        reports.insert(report, classifications, true)
                    })();
                    if let Err(error) = added {
                        eprintln!("{}: {error:#}", path.display());
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("opening {}", archive.display()));
            }
        }
        Ok(reports)
    }

    fn read(
        &mut self,
        source: impl io::Read,
        classifications: &BTreeMap<String, GicsEntry>,
    ) -> Result<()> {
        let mut reader = csv::Reader::from_reader(source);
        for record in reader.deserialize::<BankReport>() {
            self.insert(record?, classifications, false)?;
        }
        Ok(())
    }

    fn insert(
        &mut self,
        report: BankReport,
        classifications: &BTreeMap<String, GicsEntry>,
        automatic: bool,
    ) -> Result<()> {
        ensure!(
            classifications
                .get(&report.code)
                .is_some_and(GicsEntry::is_bank),
            "{} is outside the configured bank group",
            report.code
        );
        let values = report.values().with_context(|| {
            format!(
                "invalid bank fundamentals for {} on {}",
                report.code, report.quarter_end
            )
        })?;
        let revisions = self
            .periods
            .entry(report.quarter_end)
            .or_default()
            .entry(report.code.clone())
            .or_default();
        let published = report.published;
        match revisions.binary_search_by_key(&published, |row| row.report.published) {
            Ok(_) if automatic => {} // The bundled or manual record wins on the same day.
            Ok(_) => anyhow::bail!(
                "duplicate bank report for {} published {published}",
                report.code
            ),
            Err(index) => revisions.insert(index, Observation { report, values }),
        }
        Ok(())
    }

    pub(crate) fn has_report(&self, code: &str, quarter: NaiveDate, today: NaiveDate) -> bool {
        self.periods
            .get(&quarter)
            .and_then(|banks| banks.get(code))
            .and_then(|revisions| revisions.first())
            .is_some_and(|row| row.report.published <= today)
    }

    /// Use the newest common quarter available before the UTC ranking day.
    /// The CSV records publication dates, so the effective date is the next day.
    pub fn scores(&self, as_of: NaiveDate) -> BTreeMap<String, BankPoints> {
        if as_of >= gics_norms::FROZEN_ON {
            let benchmarks = gics_norms::BANKS.map(|metric| gics_norms::benchmark(BANKS, metric));
            let mut scored = BTreeMap::new();
            for banks in self.periods.values().rev() {
                for (code, revisions) in banks {
                    let end = revisions.partition_point(|row| row.report.published < as_of);
                    if let Some(row) = revisions[..end].last() {
                        scored.entry(code.clone()).or_insert_with(|| BankPoints {
                            report: row.report.clone(),
                            metrics: score(row.values, benchmarks),
                            uses_gics_benchmarks: true,
                        });
                    }
                }
            }
            return scored;
        }
        for banks in self.periods.values().rev() {
            let cohort: Vec<_> = banks
                .values()
                .filter_map(|revisions| {
                    let end = revisions.partition_point(|row| row.report.published < as_of);
                    revisions[..end].last()
                })
                .collect();
            if cohort.is_empty() || cohort.len() != self.bank_count {
                continue;
            }
            let medians = std::array::from_fn(|metric| {
                let mut values: Vec<_> = cohort.iter().map(|row| row.values[metric]).collect();
                values.sort_unstable();
                let mid = values.len() / 2;
                if values.len().is_multiple_of(2) {
                    (values[mid - 1] + values[mid]) / Decimal::TWO
                } else {
                    values[mid]
                }
            });
            return cohort
                .into_iter()
                .map(|row| {
                    (
                        row.report.code.clone(),
                        BankPoints {
                            report: row.report.clone(),
                            metrics: score(row.values, legacy_benchmarks(medians)),
                            uses_gics_benchmarks: false,
                        },
                    )
                })
                .collect();
        }
        BTreeMap::new()
    }
}

const LEGACY_WIDTHS: [Decimal; 4] = [
    Decimal::TWO,
    Decimal::from_parts(5, 0, 0, false, 1),
    Decimal::ONE,
    Decimal::from_parts(3, 0, 0, false, 0),
];

fn legacy_benchmarks(medians: [Decimal; 4]) -> [Option<gics_norms::Benchmark>; 4] {
    std::array::from_fn(|i| {
        Some(gics_norms::Benchmark {
            median: medians[i],
            half_width: LEGACY_WIDTHS[i],
        })
    })
}

fn score(values: [Decimal; 4], benchmarks: [Option<gics_norms::Benchmark>; 4]) -> [BankMetric; 4] {
    let mut metrics = std::array::from_fn(|index| {
        let value = values[index];
        let benchmark = benchmarks[index];
        BankMetric {
            value_pct: value,
            reference_pct: benchmark.map(|benchmark| benchmark.median),
            points: benchmark.map(|benchmark| {
                let points = benchmark.points(value);
                if matches!(index, 1 | 3) {
                    -points
                } else {
                    points
                }
            }),
        }
    });
    let cet1 = &mut metrics[2];
    cet1.points = cet1.points.map(|points| {
        if cet1.value_pct < Decimal::ONE {
            -1
        } else if cet1.value_pct < Decimal::from(3) {
            points.min(0)
        } else {
            points
        }
    });
    metrics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_are_inclusive_and_low_cet1_headroom_cannot_earn_positive_points() {
        let decimals = |values: [i64; 4]| values.map(|value| Decimal::new(value, 1));
        let medians = legacy_benchmarks(decimals([180, 40, 50, 350]));
        assert_eq!(
            score(decimals([200, 35, 60, 320]), medians).map(|metric| metric.points),
            [Some(0); 4]
        );
        assert_eq!(
            score(decimals([201, 34, 61, 319]), medians).map(|metric| metric.points),
            [Some(1); 4]
        );
        assert_eq!(
            score(decimals([159, 46, 39, 381]), medians).map(|metric| metric.points),
            [Some(-1); 4]
        );
        let low_medians = legacy_benchmarks(decimals([180, 40, 10, 350]));
        for (headroom, expected) in [(9, -1), (10, 0), (29, 0), (30, 1)] {
            assert_eq!(
                score(decimals([180, 40, headroom, 350]), low_medians,)[2].points,
                Some(expected)
            );
        }
    }
}
