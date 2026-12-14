//! Reproduce the frozen scoring table from the archived calibration observations.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use chrono::{Datelike, NaiveDate};
use rankr::{fundamental_ratios, gics_norms::Benchmark, model::Fundamentals};

use rust_decimal::Decimal;
use serde::Deserialize;

#[path = "calibration/sensitivity.rs"]
mod sensitivity;

const FROZEN_ON: NaiveDate = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
type Companies = BTreeMap<String, Vec<(NaiveDate, Decimal)>>;
type Observations = BTreeMap<(u16, &'static str), Companies>;

#[derive(Deserialize)]
struct Report {
    group: u16,
    code: String,
    period_end: NaiveDate,
    observed_on: NaiveDate,
    currency: String,
    revenue: Option<Decimal>,
    net_income_parent: Decimal,
    net_income_for_cash_flow: Option<Decimal>,
    operating_profit: Decimal,
    equity_parent: Decimal,
    assets: Decimal,
    non_controlling_interests: Decimal,
    total_liabilities: Option<Decimal>,
    long_term_liabilities: Option<Decimal>,
    short_term_liabilities: Option<Decimal>,
    operating_cash_flow: Decimal,
}

impl Report {
    fn validate(&self) -> Result<()> {
        let end = self.period_end;
        let (month, day) = match self.code.as_str() {
            "LPP" | "MODIVO" => (1, 31),
            "PEPCO" => (9, 30),
            _ => (12, 31),
        };
        ensure!(
            (end.month(), end.day()) == (month, day),
            "wrong fiscal year end"
        );
        let year = end.year() - i32::from(month == 1);
        let first = if self.group == 4030 { 2022 } else { 2021 };
        ensure!((first..=2025).contains(&year));
        ensure!(end < self.observed_on && self.observed_on <= FROZEN_ON);
        let eur = matches!(self.code.as_str(), "ALLIANZ" | "TALANX");
        ensure!(self.currency == if eur { "EUR" } else { "PLN" });
        ensure!(self.assets > Decimal::ZERO && self.equity_parent > Decimal::ZERO);
        if !matches!(self.group, 4020 | 4030) {
            ensure!(self.revenue.is_some_and(|v| v > Decimal::ZERO));
        }

        // Insurers disclose aggregate liabilities. Other statements split them by maturity.
        let liabilities = match (
            self.total_liabilities,
            self.long_term_liabilities,
            self.short_term_liabilities,
        ) {
            (Some(total), None, None) if self.group == 4030 && total >= Decimal::ZERO => total,
            (None, Some(long), Some(short))
                if self.group != 4030 && long >= Decimal::ZERO && short >= Decimal::ZERO =>
            {
                long + short
            }
            _ => anyhow::bail!("missing or inconsistent liability breakdown"),
        };
        let residual =
            self.assets - self.equity_parent - self.non_controlling_interests - liabilities;
        // Amounts in thousands. Allianz and Talanx round the original statements to millions.
        let tolerance = Decimal::from(if eur { 1000 } else { 1 });
        ensure!(
            residual.abs() <= tolerance,
            "balance sheet residual {residual} thousand {}",
            self.currency
        );
        Ok(())
    }

    fn ratios(&self) -> Result<rankr::fundamental_ratios::FundamentalRatios> {
        let mut report = self.fundamentals();
        let mut ratios = fundamental_ratios::calculate(&report)?;
        // A consolidated cash flow may include a discontinued business excluded from sales.
        if let Some(total) = self.net_income_for_cash_flow {
            report.net_income_parent = Some(total);
            ratios.ocf_to_net_income = fundamental_ratios::calculate(&report)?.ocf_to_net_income;
        }
        Ok(ratios)
    }

    fn fundamentals(&self) -> Fundamentals {
        Fundamentals {
            report_period: self.period_end.year().to_string(),
            revenue: self.revenue,
            net_income_parent: Some(self.net_income_parent),
            operating_profit: Some(self.operating_profit),
            equity_parent: Some(self.equity_parent),
            assets: Some(self.assets),
            long_term_liabilities: self.long_term_liabilities,
            short_term_liabilities: self.short_term_liabilities,
            operating_cash_flow: Some(self.operating_cash_flow),
            ..Fundamentals::default()
        }
    }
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

fn observations() -> Result<Observations> {
    let mut groups = Observations::new();
    let mut seen = BTreeSet::new();
    let mut reports = csv::Reader::from_reader(
        include_bytes!("../../research/gics-norms/observations.csv").as_slice(),
    );
    for row in reports.deserialize::<Report>() {
        let row = row?;
        row.validate()
            .with_context(|| format!("{} {}", row.code, row.period_end))?;
        ensure!(seen.insert((row.group, row.code.clone(), row.period_end)));
        let ratios = row.ratios()?;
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
            let [net, operating] =
                fundamental_ratios::financial_asset_returns(&row.fundamentals())?;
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

    add_bank_observations(&mut groups, &mut seen)?;
    Ok(groups)
}

fn add_bank_observations(
    groups: &mut Observations,
    seen: &mut BTreeSet<(u16, String, NaiveDate)>,
) -> Result<()> {
    let mut banks = csv::Reader::from_reader(
        include_bytes!("../../research/gics-norms/bank_observations.csv").as_slice(),
    );
    for row in banks.deserialize::<Bank>() {
        let row = row?;
        ensure!(row.quarter_end < row.observed_on && row.observed_on <= FROZEN_ON);
        ensure!(matches!(
            (row.quarter_end.month(), row.quarter_end.day()),
            (3, 31) | (6, 30) | (9, 30) | (12, 31)
        ));
        ensure!(row.equity_pln_m > Decimal::ZERO && row.equity_year_ago_pln_m > Decimal::ZERO);
        for pct in [
            row.npl_pct,
            row.cet1_pct,
            row.required_cet1_pct,
            row.cost_income_pct,
        ] {
            ensure!((Decimal::ZERO..=Decimal::ONE_HUNDRED).contains(&pct));
        }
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

    Ok(())
}

fn calibrate(
    group: u16,
    metric: &str,
    companies: &Companies,
    exclude: Option<&str>,
) -> Result<(Benchmark, Decimal)> {
    // Give every issuer the same weight, even when their report counts differ.
    let mut means: Vec<_> = companies
        .iter()
        .filter(|(code, _)| Some(code.as_str()) != exclude)
        .map(|(_, history)| {
            history.iter().map(|(_, value)| value).sum::<Decimal>() / Decimal::from(history.len())
        })
        .collect();
    ensure!(
        means.len() >= 2,
        "fewer than two issuers for {group} / {metric}"
    );
    means.sort_unstable();
    let middle = means.len() / 2;
    let median = (means[(means.len() - 1) / 2] + means[middle]) / Decimal::TWO;
    let spread = means[means.len() - 1] - means[0];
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
        _ => anyhow::bail!("unknown metric {metric} in group {group}"),
    };
    let half_width = minimum.max(median.abs() / Decimal::TEN);
    Ok((Benchmark { median, half_width }, spread.round_dp(precision)))
}

fn main() -> Result<()> {
    let groups = observations()?;
    match std::env::args().nth(1).as_deref() {
        Some("--sensitivity") => return sensitivity::write(&groups, std::io::stdout().lock()),
        None => (),
        _ => anyhow::bail!("usage: calibrate_gics_norms [--sensitivity]"),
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
        let start = *periods.first().context("missing observation dates")?;
        let end = *periods.last().context("missing observation dates")?;
        ensure!(
            start.year() < end.year(),
            "insufficient years for {group} / {metric}"
        );
        let count: usize = companies.values().map(Vec::len).sum();
        let (Benchmark { median, half_width }, spread) =
            calibrate(group, metric, &companies, None)?;
        println!(
            "{group},{metric},{start},{end},{FROZEN_ON},{},{count},{},{},{}",
            companies.len(),
            median.normalize(),
            half_width.normalize(),
            spread,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(code: &str, year: i32) -> Report {
        csv::Reader::from_reader(
            include_bytes!("../../research/gics-norms/observations.csv").as_slice(),
        )
        .deserialize::<Report>()
        .map(Result::unwrap)
        .find(|row| row.code == code && row.period_end.year() == year)
        .unwrap()
    }

    #[test]
    fn frozen_sample_has_one_balanced_report_per_fiscal_year() {
        let mut reader = csv::Reader::from_reader(
            include_bytes!("../../research/gics-norms/observations.csv").as_slice(),
        );
        let mut years = BTreeMap::<String, BTreeSet<NaiveDate>>::new();
        for row in reader.deserialize::<Report>() {
            let row = row.unwrap();
            row.validate()
                .unwrap_or_else(|err| panic!("{} {}: {err}", row.code, row.period_end));
            assert!(years.entry(row.code).or_default().insert(row.period_end));
        }
        assert_eq!(years.len(), 30);
        for (code, periods) in years {
            let insurer = matches!(code.as_str(), "ALLIANZ" | "PZU" | "TALANX");
            assert_eq!(periods.len(), if insurer { 4 } else { 5 }, "{code}");
        }
    }

    #[test]
    fn zabka_2022_rejects_repeated_long_term_liabilities() {
        let mut row = report("ZABKA", 2022);
        row.validate().unwrap();
        assert_eq!(row.short_term_liabilities, Some(Decimal::from(6_096_650)));
        assert_eq!(row.long_term_liabilities, Some(Decimal::from(6_624_521)));
        row.short_term_liabilities = row.long_term_liabilities;
        assert!(row.validate().is_err());
    }

    #[test]
    fn cd_projekt_matches_profit_to_sales_and_cash_flow_scope() {
        for (year, revenue, continuing, total, cash, basis_points) in [
            (2024, 798_372, 442_991, 444_253, 521_297, 5549),
            (2025, 866_989, 520_869, 594_708, 590_880, 6008),
        ] {
            let row = report("CDPROJEKT", year);
            let ratios = row.ratios().unwrap();
            assert_eq!(row.revenue, Some(Decimal::from(revenue)));
            assert_eq!(row.net_income_parent, Decimal::from(continuing));
            assert_eq!(
                ratios.net_margin.unwrap().round_dp(4),
                Decimal::new(basis_points, 4)
            );
            assert_eq!(
                ratios.ocf_to_net_income,
                Some(Decimal::from(cash) / Decimal::from(total))
            );
        }
    }

    #[test]
    fn balance_accounts_for_minority_interests_and_checks_units_and_periods() {
        let mut row = report("EUROCASH", 2022);
        row.validate().unwrap();
        row.non_controlling_interests = Decimal::ZERO;
        assert!(row.validate().is_err());
        let mut row = report("LPP", 2026);
        row.validate().unwrap();
        row.period_end = row.period_end.with_month(3).unwrap();
        assert!(row.validate().is_err());
        let mut row = report("PZU", 2025);
        row.validate().unwrap();
        row.assets /= Decimal::from(1000);
        assert!(row.validate().is_err());
    }
}
