use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::File,
    io::{BufReader, stdout},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;
use rankr::{archive::find_files, model::DailyPriceHistory};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::Deserialize;

const BANKS: [&str; 5] = ["ALIOR", "ERSTEPL", "MBANK", "PEKAO", "PKOBP"];
const HORIZONS: [usize; 2] = [20, 60];

#[derive(Deserialize)]
struct Report {
    code: String,
    quarter: String,
    published: NaiveDate,
    roe_pct: Decimal,
    npl_pct: Decimal,
    cet1_pct: Decimal,
    required_cet1_pct: Decimal,
    cost_income_pct: Decimal,
}

impl Report {
    fn points(&self) -> [i8; 4] {
        let band = |value: Decimal, low, high| {
            if value < Decimal::from(low) {
                -1
            } else if value > Decimal::from(high) {
                1
            } else {
                0
            }
        };
        [
            band(self.roe_pct, 10, 15),
            -band(self.npl_pct, 3, 5),
            band(self.cet1_pct - self.required_cet1_pct, 1, 3),
            -band(self.cost_income_pct, 40, 55),
        ]
    }
}

type Prices = BTreeMap<String, BTreeMap<NaiveDate, Decimal>>;

fn read_prices(root: &Path) -> Result<Prices> {
    let mut skipped = Vec::new();
    let mut histories = BTreeMap::<String, DailyPriceHistory>::new();
    for path in find_files(root, "history.json", &mut skipped)? {
        let history: DailyPriceHistory =
            serde_json::from_reader(BufReader::new(File::open(&path)?))
                .with_context(|| format!("reading {}", path.display()))?;
        let code = history.instrument.code.as_str();
        if BANKS.contains(&code)
            && histories
                .get(code)
                .is_none_or(|saved| history.fetched_at > saved.fetched_at)
        {
            histories.insert(code.into(), history);
        }
    }
    ensure!(skipped.is_empty(), "price archive was not read completely");
    ensure!(
        histories.len() == BANKS.len(),
        "a benchmark bank lacks prices"
    );
    Ok(histories
        .into_iter()
        .map(|(code, history)| {
            let series = history
                .candles
                .into_iter()
                .filter_map(|candle| {
                    let close = candle
                        .adjusted_close
                        .filter(|close| *close > Decimal::ZERO)?;
                    Some((candle.date, close))
                })
                .collect();
            (code, series)
        })
        .collect())
}

fn return_pct(prices: &Prices, code: &str, from: NaiveDate, to: NaiveDate) -> f64 {
    let series = &prices[code];
    ((series[&to] / series[&from] - Decimal::ONE) * Decimal::from(100))
        .to_f64()
        .expect("percentage fits in f64")
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    ensure!(
        args.len() == 3,
        "usage: bank_fundamentals_pilot REPORTS.csv COLLECTED_DIR YYYY-MM-DD"
    );
    let cutoff = args[2].to_str().context("invalid cutoff date")?.parse()?;
    let prices = read_prices(Path::new(&args[1]))?;
    let calendar: Vec<_> = prices[BANKS[0]]
        .keys()
        .copied()
        .filter(|date| *date <= cutoff && BANKS.iter().all(|bank| prices[*bank].contains_key(date)))
        .collect();
    let mut csv = csv::Reader::from_path(&args[0])?;
    let mut out = csv::Writer::from_writer(stdout().lock());
    out.write_record([
        "code",
        "quarter",
        "published",
        "entry",
        "roe_points",
        "npl_points",
        "cet1_points",
        "ci_points",
        "score",
        "end20",
        "return20_pct",
        "excess20_pp",
        "end60",
        "return60_pct",
        "excess60_pp",
    ])?;
    let mut seen = BTreeSet::new();
    for report in csv.deserialize::<Report>() {
        let report = report?;
        ensure!(BANKS.contains(&report.code.as_str()), "unknown bank");
        ensure!(
            seen.insert((report.code.clone(), report.quarter.clone())),
            "duplicate bank-quarter"
        );
        let entry = calendar.partition_point(|date| *date <= report.published);
        let points = report.points();
        let mut row = vec![
            report.code.clone(),
            report.quarter,
            report.published.to_string(),
            calendar
                .get(entry)
                .map(ToString::to_string)
                .unwrap_or_default(),
        ];
        row.extend(points.map(|point| point.to_string()));
        row.push(points.iter().sum::<i8>().to_string());
        for horizon in HORIZONS {
            let Some(&exit) = calendar.get(entry + horizon) else {
                row.extend([String::new(), String::new(), String::new()]);
                continue;
            };
            let start = calendar[entry];
            let own = return_pct(&prices, &report.code, start, exit);
            let benchmark = BANKS
                .iter()
                .filter(|bank| **bank != report.code)
                .map(|bank| return_pct(&prices, bank, start, exit))
                .sum::<f64>()
                / (BANKS.len() - 1) as f64;
            row.extend([
                exit.to_string(),
                format!("{own:.4}"),
                format!("{:.4}", own - benchmark),
            ]);
        }
        out.write_record(row)?;
    }
    out.flush()?;
    Ok(())
}
