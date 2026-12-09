//! Reproduce the frozen scoring table from the archived calibration observations.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};
use chrono::{Datelike, NaiveDate};
use rankr::{fundamental_ratios, model::Fundamentals};
use rust_decimal::Decimal;
use serde::Deserialize;

const FROZEN_ON: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap();
type Observations = BTreeMap<(u16, &'static str), BTreeMap<String, Vec<(NaiveDate, Decimal)>>>;

#[derive(Deserialize)]
struct Report {
    group: u16,
    code: String,
    period_end: NaiveDate,
    observed_on: NaiveDate,
    revenue: Option<Decimal>,
    net_income_parent: Option<Decimal>,
    operating_profit: Option<Decimal>,
    equity_parent: Option<Decimal>,
    assets: Option<Decimal>,
    long_term_liabilities: Option<Decimal>,
    short_term_liabilities: Option<Decimal>,
    operating_cash_flow: Option<Decimal>,
}

#[derive(Deserialize)]
struct Bank {
    code: String,
    quarter_end: NaiveDate,
    observed_on: NaiveDate,
    net_income_ttm_pln_m: Decimal,
    equity_pln_m: Decimal,
    equity_year_ago_pln_m: Decimal,
    npl_pct: Decimal,
    cet1_pct: Decimal,
    required_cet1_pct: Decimal,
    cost_income_pct: Decimal,
}

fn main() -> Result<()> {
    let mut groups = Observations::new();
    let mut seen = BTreeSet::new();
    let mut reports = csv::Reader::from_reader(
        include_bytes!("../../research/gics-norms/observations.csv").as_slice(),
    );
    for row in reports.deserialize::<Report>() {
        let row = row?;
        ensure!(row.period_end < row.observed_on && row.observed_on <= FROZEN_ON);
        ensure!(seen.insert((row.group, row.code.clone(), row.period_end)));
        let report = Fundamentals {
            report_period: row.period_end.year().to_string(),
            revenue: row.revenue,
            net_income_parent: row.net_income_parent,
            operating_profit: row.operating_profit,
            equity_parent: row.equity_parent,
            assets: row.assets,
            long_term_liabilities: row.long_term_liabilities,
            short_term_liabilities: row.short_term_liabilities,
            operating_cash_flow: row.operating_cash_flow,
            ..Fundamentals::default()
        };
        let ratios = fundamental_ratios::calculate(&report)?;
        let common = [
            ("equity_ratio", ratios.equity_ratio),
            ("ocf_to_net_income", ratios.ocf_to_net_income),
        ];
        let companies = [
            ("net_margin", ratios.net_margin),
            ("operating_margin", ratios.operating_margin),
            (
                "debt_to_equity",
                ratios.debt_to_equity.filter(|x| *x >= Decimal::ZERO),
            ),
        ];
        let extra: &[_] = if matches!(row.group, 4020 | 4030) {
            let [net, operating] = fundamental_ratios::financial_asset_returns(&report)?;
            &[
                ("net_return_on_assets", net),
                ("operating_return_on_assets", operating),
            ]
        } else {
            &companies
        };
        for &(metric, value) in common.iter().chain(extra) {
            if let Some(value) = value {
                groups
                    .entry((row.group, metric))
                    .or_default()
                    .entry(row.code.clone())
                    .or_default()
                    .push((row.period_end, value));
            }
        }
    }

    let mut banks = csv::Reader::from_reader(
        include_bytes!("../../research/gics-norms/bank_observations.csv").as_slice(),
    );
    for row in banks.deserialize::<Bank>() {
        let row = row?;
        ensure!(row.quarter_end < row.observed_on && row.observed_on <= FROZEN_ON);
        ensure!(seen.insert((4010, row.code.clone(), row.quarter_end)));
        let equity = (row.equity_pln_m + row.equity_year_ago_pln_m) / Decimal::TWO;
        for (metric, value) in [
            (
                "roe",
                row.net_income_ttm_pln_m / equity * Decimal::ONE_HUNDRED,
            ),
            ("npl", row.npl_pct),
            ("cet1_headroom", row.cet1_pct - row.required_cet1_pct),
            ("cost_income", row.cost_income_pct),
        ] {
            groups
                .entry((4010, metric))
                .or_default()
                .entry(row.code.clone())
                .or_default()
                .push((row.quarter_end, value));
        }
    }

    println!(
        "group,metric,period_start,period_end,frozen_on,companies,observations,median,half_width,spread"
    );
    for ((group, metric), companies) in groups {
        ensure!(
            companies.len() >= 3,
            "insufficient companies for {group} / {metric}"
        );
        let periods: BTreeSet<_> = companies
            .values()
            .flatten()
            .map(|(date, _)| *date)
            .collect();
        let start = *periods.first().unwrap();
        let end = *periods.last().unwrap();
        ensure!(
            start.year() < end.year(),
            "insufficient years for {group} / {metric}"
        );
        let count: usize = companies.values().map(Vec::len).sum();
        // Give every issuer the same weight, even when their report counts differ.
        let mut means: Vec<_> = companies
            .values()
            .map(|history| {
                history.iter().map(|(_, value)| value).sum::<Decimal>()
                    / Decimal::from(history.len())
            })
            .collect();
        means.sort_unstable();
        let middle = means.len() / 2;
        let median = (means[(means.len() - 1) / 2] + means[middle]) / Decimal::TWO;
        let spread = means.last().unwrap() - means.first().unwrap();
        let precision = if group == 4010 { 2 } else { 4 };
        let median = median.round_dp(precision);
        let minimum = match metric {
            "net_margin" | "operating_margin" => Decimal::new(2, 2),
            "equity_ratio" => Decimal::new(3, 2),
            "net_return_on_assets" | "operating_return_on_assets" => Decimal::new(25, 4),
            "debt_to_equity" | "ocf_to_net_income" | "npl" => Decimal::new(5, 1),
            "roe" => Decimal::TWO,
            "cet1_headroom" => Decimal::ONE,
            "cost_income" => Decimal::from(3),
            _ => unreachable!(),
        };
        let half_width = minimum.max(median.abs() / Decimal::TEN);
        println!(
            "{group},{metric},{start},{end},{FROZEN_ON},{},{count},{},{},{}",
            companies.len(),
            median.normalize(),
            half_width.normalize(),
            spread.round_dp(precision),
        );
    }
    Ok(())
}
