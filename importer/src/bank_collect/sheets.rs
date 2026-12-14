use std::{collections::BTreeMap, io::Cursor};

use anyhow::{Context, Result, bail, ensure};
use calamine::{Cell, Data, DataRef, DataType, Reader, Sheets, open_workbook_auto_from_rs};
use rust_decimal::Decimal;

use super::{BankId, Quarter};

pub(super) struct Financials {
    pub net_income_ttm_pln_m: Decimal,
    pub equity_pln_m: Decimal,
    pub equity_year_ago_pln_m: Decimal,
    pub npl_pct: Decimal,
    pub cost_income_pct: Option<Decimal>,
}

pub(super) struct Workbook(Sheets<Cursor<Vec<u8>>>);
type Cells = BTreeMap<u32, Data>;
struct Sheet(BTreeMap<u32, Cells>);

impl Workbook {
    pub fn open(bytes: Vec<u8>) -> Result<Self> {
        Ok(Self(
            open_workbook_auto_from_rs(Cursor::new(bytes)).context("opening bank workbook")?,
        ))
    }

    fn sheet(&mut self, names: &[&str]) -> Result<Sheet> {
        let name = self
            .0
            .sheet_names()
            .into_iter()
            .find(|name| names.contains(&name.trim()))
            .with_context(|| format!("missing workbook sheet {}", names.join(" / ")))?;
        match &mut self.0 {
            Sheets::Xlsx(book) => {
                let mut reader = book.worksheet_cells_reader(&name)?;
                read_cells(|| reader.next_cell())
            }
            Sheets::Xlsb(book) => {
                let mut reader = book.worksheet_cells_reader(&name)?;
                read_cells(|| reader.next_cell())
            }
            _ => bail!("expected an XLSX or XLSB workbook"),
        }
        .with_context(|| format!("reading worksheet {name}"))
    }

    pub fn financials(&mut self, bank: BankId, quarter: Quarter) -> Result<Financials> {
        let result = match bank {
            BankId::Alior => self.alior(quarter),
            BankId::Erste => self.erste(quarter),
            BankId::MBank => self.mbank(quarter),
            BankId::Pekao => self.pekao(quarter),
            BankId::Pko => self.pko(quarter),
        };
        result.with_context(|| format!("reading {} workbook for {}", bank.code(), quarter.end()))
    }

    fn alior(&mut self, q: Quarter) -> Result<Financials> {
        let income = self.sheet(&["P_and_L", "RZiS"])?;
        let balance = self.sheet(&["Balance_sheet", "Bilans"])?;
        let ratios = self.sheet(&["Indicators", "Wskaźniki"])?;
        let ttm = ttm_income(
            &income,
            q,
            BankId::Alior,
            &["net profit attributable to equity holders of the parent"],
        )?;
        let col = income.period(q, BankId::Alior)?;
        let income_labels = [
            "net interest income",
            "net fee and commission income",
            "dividend income",
            "the result on financial assets measured at fair value through profit or loss and fx result",
            "the result on derecognition of financial assets and liabilities not measured at fair value through profit or loss",
            "net other operating income and expenses",
        ];
        let revenue = income_labels
            .into_iter()
            .try_fold(Decimal::ZERO, |sum, label| {
                sum.checked_add(income.value(&[label], col)?)
                    .context("quarterly income exceeds Decimal precision")
            })?;
        let costs = income
            .value(&["general administrative expenses"], col)?
            .abs();
        let ratio_col = ratios.tagged_column(&[alior_label(q, true)])?;
        Ok(Financials {
            net_income_ttm_pln_m: ttm / Decimal::ONE_THOUSAND,
            equity_pln_m: balance.value(&["equity"], balance.period(q, BankId::Alior)?)?
                / Decimal::ONE_THOUSAND,
            equity_year_ago_pln_m: balance.value(
                &["equity"],
                balance.period(previous_year(q), BankId::Alior)?,
            )? / Decimal::ONE_THOUSAND,
            npl_pct: ratios.percentage(&["npl"], ratio_col, 2)?,
            cost_income_pct: Some(cost_income(costs, revenue)?.round_dp(1)),
        })
    }

    fn erste(&mut self, q: Quarter) -> Result<Financials> {
        let income = self.sheet(&["P&L"])?;
        let balance = self.sheet(&["BS"])?;
        let ratios = self.sheet(&["Wskaźniki", "Ratios"])?;
        let ttm = ttm_income(
            &income,
            q,
            BankId::Erste,
            &[
                "zysk/strata za okres należna akcjonariuszom jednostki dominującej",
                "attributable to owners of the parent entity",
                "- owners of the parent entity",
            ],
        )?;
        let ratio_col = ratios.erste_ratio_column(q)?;
        let equity = ["equity attributable to owners of parent entity"];
        Ok(Financials {
            net_income_ttm_pln_m: ttm / Decimal::ONE_THOUSAND,
            equity_pln_m: balance.value(&equity, balance.date_column(q)?)? / Decimal::ONE_THOUSAND,
            equity_year_ago_pln_m: balance
                .value(&equity, balance.date_column(previous_year(q))?)?
                / Decimal::ONE_THOUSAND,
            npl_pct: ratios.percentage(&["npl ratio 2)", "npl ratio"], ratio_col, 2)?,
            cost_income_pct: None,
        })
    }

    fn mbank(&mut self, q: Quarter) -> Result<Financials> {
        let figures = self.sheet(&["Key data"])?;
        let balance = self.sheet(&["BS"])?;
        let col = figures.period(q, BankId::MBank)?;
        let ttm = ttm_income(
            &figures,
            q,
            BankId::MBank,
            &["net result attributable to owners of mbank s.a."],
        )?;
        let costs = figures.value(&["total costs"], col)?.abs();
        let revenue = figures.value(&["total income"], col)?;
        let equity = ["capital and reserves attributable to the company's equity holders"];
        Ok(Financials {
            net_income_ttm_pln_m: ttm / Decimal::ONE_THOUSAND,
            equity_pln_m: balance.value(&equity, balance.date_column(q)?)? / Decimal::ONE_THOUSAND,
            equity_year_ago_pln_m: balance
                .value(&equity, balance.date_column(previous_year(q))?)?
                / Decimal::ONE_THOUSAND,
            npl_pct: figures.percentage(&["npl ratio#", "npl ratio"], col, 1)?,
            cost_income_pct: Some(cost_income(costs, revenue)?.round_dp(1)),
        })
    }

    fn pekao(&mut self, q: Quarter) -> Result<Financials> {
        let income = self.sheet(&["P&L_RZiS"])?;
        let balance = self.sheet(&["Balance sheet_Bilans"])?;
        let ratios = self.sheet(&["Ratios_Wskaźniki"])?;
        let col = ratios.period(q, BankId::Pekao)?;
        let equity = ["equity attributable to equity holders of the bank"];
        Ok(Financials {
            net_income_ttm_pln_m: ttm_income(
                &income,
                q,
                BankId::Pekao,
                &["1. attributable to equity holders of the bank"],
            )?,
            equity_pln_m: balance.value(&equity, balance.pekao_column(q, true)?)?,
            equity_year_ago_pln_m: balance
                .value(&equity, balance.pekao_column(previous_year(q), true)?)?,
            npl_pct: ratios.percentage(&["npl ratio"], col, 6)?,
            cost_income_pct: Some(ratios.percentage(&["cost/income (inc. bgf)"], col, 6)?),
        })
    }

    fn pko(&mut self, q: Quarter) -> Result<Financials> {
        let figures = self.sheet(&[
            "1_Podstawowe dane_Key data_new",
            "1_Podstawowe dane_Key data",
        ])?;
        let balance = self.sheet(&["8_Bilans_Balance sheet_new", "8_Bilans_Balance sheet"])?;
        let col = figures.period(q, BankId::Pko)?;
        let equity = ["capital and reserves attributable to equity holders of the parent company"];
        Ok(Financials {
            net_income_ttm_pln_m: ttm_income(
                &figures,
                q,
                BankId::Pko,
                &["net profit attributable to the parent company"],
            )?,
            equity_pln_m: balance.value(&equity, balance.date_column(q)?)?,
            equity_year_ago_pln_m: balance
                .value(&equity, balance.date_column(previous_year(q))?)?,
            npl_pct: figures.percentage(
                &["share of loans with recognized impairment in gross loans (3)"],
                col,
                2,
            )?,
            cost_income_pct: Some(figures.percentage(
                &["cost-to-income ratio, quarterly"],
                col,
                1,
            )?),
        })
    }
}

fn read_cells<'a, E>(
    mut next: impl FnMut() -> std::result::Result<Option<Cell<DataRef<'a>>>, E>,
) -> Result<Sheet>
where
    E: std::error::Error + Send + Sync + 'static,
{
    let mut rows = BTreeMap::<u32, Cells>::new();
    while let Some(cell) = next()? {
        let (row, column) = cell.get_position();
        if row >= 160 {
            break;
        }
        // Some workbooks embed data far beyond their actual financial tables.
        // Streaming avoids allocating their advertised rectangular worksheet.
        if column < 512 && !cell.get_value().is_empty() {
            rows.entry(row)
                .or_default()
                .insert(column, cell.get_value().clone().into());
        }
    }
    Ok(Sheet(rows))
}

impl Sheet {
    fn period(&self, q: Quarter, bank: BankId) -> Result<u32> {
        match bank {
            BankId::Alior => self.tagged_column(&[alior_label(q, false)]),
            BankId::Erste => self.tagged_column(&[format!("{}q{}", q.number, q.year)]),
            BankId::MBank => self.tagged_column(&[format!("q{}{}", q.number, q.year)]),
            BankId::Pko => self.tagged_column(&[format!("q{}'{:02}", q.number, q.year % 100)]),
            BankId::Pekao => self.pekao_column(q, false),
        }
    }

    fn tagged_column(&self, labels: &[String]) -> Result<u32> {
        self.0
            .range(..8)
            .find_map(|(_, row)| {
                row.iter().find_map(|(&column, cell)| {
                    let name = tag(cell.get_string()?);
                    labels.contains(&name).then_some(column)
                })
            })
            .with_context(|| format!("missing quarter column {}", labels.join(" / ")))
    }

    fn date_column(&self, q: Quarter) -> Result<u32> {
        let date = q.end();
        self.0
            .range(..8)
            .find_map(|(_, row)| {
                row.iter().find_map(|(&column, cell)| {
                    let date_cell = cell.as_date().or_else(|| {
                        chrono::NaiveDate::parse_from_str(cell.get_string()?, "%d.%m.%Y").ok()
                    });
                    (date_cell == Some(date)).then_some(column)
                })
            })
            .with_context(|| format!("missing balance-sheet column for {date}"))
    }

    fn pekao_column(&self, q: Quarter, balance: bool) -> Result<u32> {
        let first = if balance { "31.03" } else { "q1" };
        let header = if balance {
            q.end().format("%d.%m").to_string()
        } else {
            format!("q{}", q.number)
        };
        let matches = |row: &Cells, column, expected: &str| {
            row.get(&column)
                .and_then(Data::get_string)
                .is_some_and(|s| tag(s).trim_end_matches('.') == expected)
        };
        for (&r, years) in self.0.range(..5) {
            let Some(dates) = self.0.get(&(r + 1)) else {
                continue;
            };
            for (&first_column, year) in years {
                if year.as_i64() != Some(i64::from(q.year)) || !matches(dates, first_column, first)
                {
                    continue;
                }
                let column = first_column + q.number - 1;
                if matches(dates, column, &header) {
                    return Ok(column);
                }
            }
        }
        bail!("missing Pekao column for {}", q.end());
    }

    fn erste_ratio_column(&self, q: Quarter) -> Result<u32> {
        let patterns = [
            format!("q1-{}{}", q.number, q.year),
            format!("1-{}q{}", q.number, q.year),
            format!("q1-{}q{}", q.number, q.year),
            format!("q{}{}", q.number, q.year),
            format!("{}q{}", q.number, q.year),
        ];
        self.0
            .range(..3)
            .find_map(|(_, row)| {
                row.iter().rev().find_map(|(&column, cell)| {
                    let label = tag(cell.get_string()?);
                    (patterns.iter().any(|pattern| label.starts_with(pattern))).then_some(column)
                })
            })
            .with_context(|| format!("missing Erste ratio column for {}", q.end()))
    }

    fn percentage(&self, labels: &[&str], column: u32, places: u32) -> Result<Decimal> {
        self.value(labels, column)?
            .checked_mul(Decimal::ONE_HUNDRED)
            .map(|value| value.round_dp(places))
            .context("percentage exceeds Decimal precision")
    }

    fn value(&self, labels: &[&str], column: u32) -> Result<Decimal> {
        // The labels are confined to the first columns. For duplicated bilingual
        // labels use the first matching row with a numeric value.
        for row in self.0.values() {
            if !row.range(..4).any(|(_, cell)| {
                cell.get_string()
                    .is_some_and(|text| labels.contains(&text.trim().to_lowercase().as_str()))
            }) {
                continue;
            }
            if let Some(value) = row.get(&column).and_then(number) {
                return Ok(value);
            }
        }
        bail!(
            "missing numeric field {} in column {column}",
            labels.join(" / ")
        )
    }
}

fn number(cell: &Data) -> Option<Decimal> {
    match cell {
        Data::Int(value) => Some(Decimal::from(*value)),
        Data::Float(value) => {
            let text = value.to_string();
            text.parse()
                .or_else(|_| Decimal::from_scientific(&text))
                .ok()
        }
        _ => None,
    }
}

fn tag(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect()
}

fn alior_label(q: Quarter, cumulative: bool) -> String {
    let roman = ["i", "ii", "iii", "iv"][q.number as usize - 1];
    let prefix = if cumulative && q.number > 1 { "i-" } else { "" };
    format!("{prefix}{roman}q{:02}", q.year % 100)
}

fn previous_year(q: Quarter) -> Quarter {
    Quarter {
        year: q.year - 1,
        ..q
    }
}

fn ttm_income(sheet: &Sheet, q: Quarter, bank: BankId, labels: &[&str]) -> Result<Decimal> {
    (q.serial() - 3..=q.serial()).try_fold(Decimal::ZERO, |sum, serial| {
        let column = sheet.period(Quarter::from_serial(serial), bank)?;
        sum.checked_add(sheet.value(labels, column)?)
            .context("annual income exceeds Decimal precision")
    })
}

pub(super) fn cost_income(costs: Decimal, income: Decimal) -> Result<Decimal> {
    ensure!(
        costs >= Decimal::ZERO && income > Decimal::ZERO,
        "invalid costs or income"
    );
    costs
        .checked_div(income)
        .and_then(|v| v.checked_mul(Decimal::ONE_HUNDRED))
        .context("cost/income ratio exceeds Decimal precision")
}
