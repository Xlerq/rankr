use std::{io::Write, process::Command, sync::LazyLock};

use anyhow::{Context, Result, bail, ensure};
use regex::Regex;
use rust_decimal::Decimal;
use tempfile::NamedTempFile;

use super::{Bank, Quarter, sheets::cost_income};

/// Poppler preserves the whitespace between columns in the PDFs.
pub(super) fn text(pdf: Vec<u8>) -> Result<String> {
    ensure!(pdf.starts_with(b"%PDF-"), "source did not return a PDF");
    let mut file = NamedTempFile::new()?;
    file.write_all(&pdf)?;
    let output = Command::new("pdftotext")
        .arg("-layout")
        .arg(file.path())
        .arg("-")
        .output()
        .context("running pdftotext (Poppler)")?;
    ensure!(
        output.status.success(),
        "pdftotext failed: {}",
        String::from_utf8_lossy(&output.stderr).trim(),
    );
    let text = String::from_utf8(output.stdout).context("PDF text is not UTF-8")?;
    ensure!(!text.trim().is_empty(), "PDF has no text layer");
    Ok(text)
}

pub(super) fn capital(bank: Bank, quarter: Quarter, capital: &str) -> Result<(Decimal, Decimal)> {
    let source = capital.replace(['\u{00a0}', '\u{202f}'], " ");
    let result = match bank {
        Bank::Alior => alior(&source),
        Bank::Erste => erste(&source, quarter),
        Bank::MBank => mbank(&source, quarter),
        Bank::Pekao => pekao(&source),
        Bank::Pko => pko(&source),
    };
    let capital = result.with_context(|| format!("reading {} capital figures", bank.code()))?;
    ensure!(capital.0 > Decimal::ZERO && capital.0 <= Decimal::ONE_HUNDRED);
    ensure!(capital.1 >= Decimal::new(45, 1) && capital.1 <= Decimal::ONE_HUNDRED);
    Ok(capital)
}

static PERCENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([+−-]?\d+(?:[.,]\d+)?)\s*%").unwrap());

fn decimal(text: &str) -> Option<Decimal> {
    text.trim().replace(',', ".").replace('−', "-").parse().ok()
}

fn percentages(text: &str) -> impl Iterator<Item = Decimal> + '_ {
    PERCENT.captures_iter(text).filter_map(|m| decimal(&m[1]))
}

fn alior(text: &str) -> Result<(Decimal, Decimal)> {
    ensure!(
        text.contains("TCR / CET1 / TIER1") || text.contains("CET 1 / Tier 1"),
        "Alior does not identify CET1 and Tier 1 as equal in this report"
    );
    let actual = text
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            (line.starts_with("Współczynnik wypłacalności (TCR)")
                || line.starts_with("Współczynnik wypłacalności  "))
            .then(|| percentages(line).last())
            .flatten()
        })
        .next()
        .context("missing Alior CET1 figure")?;
    let formula = text
        .lines()
        .find_map(|line| {
            line.split_once("minimum CRR (6% / 8%)")
                .map(|(_, tail)| tail)
        })
        .context("missing Alior capital buffer formula")?;
    let formula = formula.split("Dodatkowo").next().unwrap();
    let required = buffered_minimum(
        formula,
        &[
            "bufor zabezpieczający",
            "bufor antycykliczny",
            "bufor innej instytucji",
            "bufor ryzyka systemowego",
        ],
    )?;
    Ok((actual, required))
}

fn erste(text: &str, quarter: Quarter) -> Result<(Decimal, Decimal)> {
    ensure!(
        text.contains(&quarter.end().format("%d.%m.%Y").to_string()),
        "unexpected Erste capital disclosure period"
    );
    let actual = text
        .lines()
        .find(|line| {
            let line = line.trim_start();
            line.strip_prefix("5").is_some_and(|tail| {
                tail.trim_start()
                    .starts_with("Współczynnik kapitału podstawowego Tier I")
            })
        })
        .and_then(|line| percentages(line).next())
        .context("missing Erste KM1 CET1 ratio")?;
    let buffer = text
        .lines()
        .find(|line| {
            line.trim_start()
                .strip_prefix("11")
                .is_some_and(|tail| tail.trim_start().starts_with("Wymóg połączonego bufora"))
        })
        .and_then(|line| percentages(line).next())
        .context("missing Erste KM1 combined buffer")?;
    let pillar_two = text
        .lines()
        .find(|line| {
            let prefix: String = line
                .trim_start()
                .chars()
                .take(6)
                .filter(|ch| !ch.is_whitespace() && *ch != '-')
                .collect();
            prefix.starts_with("EU7e")
        })
        .and_then(|line| percentages(line).next())
        .context("missing Erste KM1 CET1 Pillar 2 requirement")?;
    Ok((actual, Decimal::new(45, 1) + buffer + pillar_two))
}

fn mbank(text: &str, quarter: Quarter) -> Result<(Decimal, Decimal)> {
    static SURPLUS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)Współczynnik CET\s*1\s+([+−-]?\d+(?:[.,]\d+)?)\s*p\.\s*p\.").unwrap()
    });
    let latest = text
        .lines()
        .find(|line| {
            line.trim_start()
                .starts_with("Współczynnik kapitału podstawowego Tier I (CET1)")
        })
        .and_then(|line| percentages(line).last());
    let surplus = SURPLUS.captures(text).and_then(|m| decimal(&m[1]));
    if let Some((latest, surplus)) = latest.zip(surplus) {
        return Ok((latest, latest - surplus));
    }

    // In the annual presentation the chart labels are printed without an
    // adjacent surplus field. Read the reported CET1 and its minimum together.
    if quarter.number == 4 {
        let page = text
            .split('\x0c')
            .find(|page| {
                page.contains("Wskaźniki kapitałowe Grupy mBanku")
                    && page.contains("wskaźnik CET1")
                    && page.contains("minimalny")
                    && page.contains(&format!("12/{:02}", quarter.year % 100))
            })
            .context("missing mBank annual CET1 chart")?;
        let values = page
            .split_once("wskaźnik CET1")
            .unwrap()
            .1
            .split_once("minimalny")
            .unwrap()
            .0;
        let values: Vec<_> = percentages(values).collect();
        if let [.., actual, required] = values.as_slice() {
            return Ok((*actual, *required));
        }
    }
    bail!("missing mBank reported CET1 and capital surplus")
}

fn pekao(text: &str) -> Result<(Decimal, Decimal)> {
    static ACTUAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?is)Bank Pekao S\.A\. Group total capital ratio amounted to [\d.,]+% and common equity Tier I (?:capital )?ratio\s+amounted\s+to\s+([\d.,]+)\s*%"
    ).unwrap()
    });
    static REQUIREMENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?im)Common Equity Tier(?: I)?(?: capital ratio)?\s*\(CET\s*1\) in amount of\s+([\d.,]+)\s*%"
    ).unwrap()
    });
    let actual = ACTUAL
        .captures(text)
        .and_then(|m| decimal(&m[1]))
        .context("missing Pekao consolidated CET1 ratio")?;
    let required = REQUIREMENT
        .captures_iter(text)
        .filter_map(|m| decimal(&m[1]))
        .find(|value| *value > Decimal::new(45, 1))
        .context("missing Pekao minimum CET1 including buffers")?;
    Ok((actual, required))
}

fn pko(text: &str) -> Result<(Decimal, Decimal)> {
    static ACTUAL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)CET\s*1\s+(?:ratio\s+)?(?:at|of)\s+([\d.,]+)\s*%").unwrap()
    });
    let actual = ACTUAL
        .captures_iter(text)
        .filter_map(|m| decimal(&m[1]))
        .last()
        .context("missing PKO consolidated CET1 ratio")?;
    let formula = text
        .lines()
        .find_map(|line| {
            line.split_once("Tier 1: CRR 6%")
                .map(|(_, rest)| rest.split(';').next().unwrap())
        })
        .context("missing PKO capital buffer formula")?;
    let required = buffered_minimum(
        formula,
        &[
            "conservation buffer",
            "osii buffer",
            "countercyclical buffer",
            "systemic risk buffer",
        ],
    )?;
    Ok((actual, required))
}

fn buffered_minimum(formula: &str, registered: &[&str]) -> Result<Decimal> {
    let formula = formula.trim().to_lowercase();
    let parts = formula
        .strip_prefix('+')
        .context("missing additions to the CRR minimum")?;
    let mut sum = Decimal::new(45, 1);
    let mut conservation = false;
    for term in parts.split('+') {
        ensure!(
            registered.iter().any(|label| term.contains(label)),
            "unrecognized capital buffer {term}"
        );
        conservation |= term.contains(registered[0]);
        sum += percentages(term)
            .next()
            .context("missing capital buffer percentage")?;
    }
    ensure!(conservation, "capital conservation buffer not found");
    Ok(sum)
}

pub(super) fn erste_cost_income(current: &str, prior: Option<&str>) -> Result<Decimal> {
    let amounts = |text| {
        Ok::<_, anyhow::Error>((
            erste_amount(text, "Koszty ogółem")?.abs(),
            erste_amount(text, "Dochody ogółem")?,
        ))
    };
    let (costs, income) = amounts(current)?;
    let (previous_costs, previous_income) = prior.map(amounts).transpose()?.unwrap_or_default();
    cost_income(costs - previous_costs, income - previous_income).map(|ratio| ratio.round_dp(6))
}

fn erste_amount(text: &str, label: &str) -> Result<Decimal> {
    static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*\(?(-?\d+(?:[ \u{a0}]\d{3})*(?:[.,]\d+)?)\)?(?:\s|$)").unwrap()
    });
    text.lines()
        .flat_map(|line| {
            line.match_indices(label)
                .map(|(index, _)| &line[index + label.len()..])
        })
        .filter_map(|tail| {
            if !tail.starts_with("  ") {
                return None;
            }
            let value = AMOUNT.captures(tail)?;
            decimal(&value[1].replace([' ', '\u{a0}'], ""))
        })
        .next()
        .with_context(|| format!("missing Erste table entry {label}"))
}
