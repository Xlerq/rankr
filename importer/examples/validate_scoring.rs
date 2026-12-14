//! Compare scores with later returns, keeping reconstructions separate from recorded rankings.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    io::stdout,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Months, NaiveDate, Utc};
use rankr::{
    archive::find_files, model::DailyCandle, price_repairs::verified_pzu_candles,
    ranking::SCORING_VERSION,
};
use rust_decimal::Decimal;
use serde::Deserialize;

#[path = "validation/archive.rs"]
mod archive;
use archive::{Histories, histories, read};

#[derive(Deserialize)]
struct Snapshot {
    as_of: NaiveDate,
    computed_at: Option<DateTime<Utc>>,
    scoring_version: Option<String>,
    rows: Vec<Score>,
}

#[derive(Deserialize)]
struct Score {
    code: String,
    final_score: Option<i8>,
}

type Prices = BTreeMap<String, BTreeMap<NaiveDate, Decimal>>;

fn reconstructed_rankings(cutoff: NaiveDate) -> Result<BTreeMap<NaiveDate, Snapshot>> {
    let mut daily = BTreeMap::new();
    #[derive(Deserialize)]
    struct History {
        scoring_version: String,
        through: NaiveDate,
        rankings: Vec<Snapshot>,
    }
    let history: History =
        serde_json::from_str(include_str!("../../data/recalculated_scores.json"))?;
    ensure!(
        history.scoring_version == SCORING_VERSION,
        "incompatible score history"
    );
    let instruments = rankr::history::YahooSymbolMap::bundled()?.instruments();
    let basket: BTreeSet<_> = instruments
        .iter()
        .map(|instrument| instrument.code.as_str())
        .collect();
    for day in history.rankings {
        if day.as_of > cutoff.min(history.through) {
            continue;
        }
        // Require a complete basket before checking price availability.
        let codes: BTreeSet<_> = day
            .rows
            .iter()
            .filter(|r| r.final_score.is_some())
            .map(|r| r.code.as_str())
            .collect();
        if day.rows.len() == basket.len() && codes == basket {
            ensure!(
                daily.insert(day.as_of, day).is_none(),
                "duplicate ranking date"
            );
        }
    }
    Ok(daily)
}

fn recorded_rankings(root: &Path, cutoff: NaiveDate) -> Result<BTreeMap<NaiveDate, Snapshot>> {
    let mut daily = BTreeMap::<NaiveDate, Snapshot>::new();
    let mut skipped = Vec::new();
    for path in find_files(root, "ranking.json", &mut skipped)? {
        let snapshot: Snapshot = read(&path)?;
        if snapshot.scoring_version.as_deref() != Some(SCORING_VERSION)
            || snapshot.as_of > cutoff
            || snapshot.computed_at.map(|time| time.date_naive()) != Some(snapshot.as_of)
        {
            continue;
        }
        let date = snapshot.as_of;
        if daily
            .get(&date)
            .is_none_or(|old| snapshot.computed_at > old.computed_at)
        {
            daily.insert(date, snapshot);
        }
    }
    ensure!(
        skipped.is_empty(),
        "ranking archive was not read completely"
    );
    Ok(daily)
}

fn prices(histories: &Histories, cutoff: NaiveDate, adjusted: bool, repair: bool) -> Prices {
    let extract = |c: &DailyCandle| {
        let value = if adjusted { c.adjusted_close? } else { c.close };
        (c.date <= cutoff && c.volume > Decimal::ZERO && value > Decimal::ZERO)
            .then_some((c.date, value))
    };
    histories
        .iter()
        .map(|(code, history)| {
            let mut series: BTreeMap<_, _> = history.candles.iter().filter_map(extract).collect();
            if repair && code == "PZU" && history.currency == "PLN" {
                for (day, value) in verified_pzu_candles().iter().filter_map(extract) {
                    series.entry(day).or_insert(value);
                }
            }
            (code.clone(), series)
        })
        .collect()
}

#[derive(Clone, Copy)]
enum Horizon {
    TenSessions,
    ThreeMonths,
}

impl Horizon {
    fn label(self) -> &'static str {
        match self {
            Self::TenSessions => "10_sessions",
            Self::ThreeMonths => "3_months",
        }
    }

    fn exit(self, sessions: &[NaiveDate], entry: usize) -> Option<NaiveDate> {
        let first = *sessions.get(entry)?;
        match self {
            Self::TenSessions => sessions.get(entry + 10).copied(),
            Self::ThreeMonths => {
                let target = first.checked_add_months(Months::new(3))?;
                sessions
                    .get(sessions.partition_point(|date| *date < target))
                    .copied()
            }
        }
    }
}

struct Observation {
    score: i8,
    momentum: Decimal,
    later_return: Decimal,
}

fn momentum_dates(sessions: &[NaiveDate], as_of: NaiveDate) -> Option<[NaiveDate; 2]> {
    // A 20-session return needs 21 closes, all strictly before the ranking date.
    let before = sessions.partition_point(|date| *date < as_of);
    Some([sessions[before.checked_sub(21)?], sessions[before - 1]])
}

struct Window {
    horizon: Horizon,
    momentum: Option<[NaiveDate; 2]>,
    entry: Option<NaiveDate>,
    exit: Option<NaiveDate>,
    shared_returns: Option<usize>,
}

impl Window {
    fn sample(&self, rows: &[Score], prices: &Prices) -> Vec<Observation> {
        let (Some([start, end]), Some(entry), Some(exit)) = (self.momentum, self.entry, self.exit)
        else {
            return Vec::new();
        };
        rows.iter()
            .filter_map(|row| {
                let score = row.final_score?;
                let series = prices.get(&row.code)?;
                let momentum = series.get(&end)? / series.get(&start)? - Decimal::ONE;
                let later_return = series.get(&exit)? / series.get(&entry)? - Decimal::ONE;
                Some(Observation {
                    score,
                    momentum,
                    later_return,
                })
            })
            .collect()
    }

    fn missing_prices(&self, rows: &[Score], prices: &Prices) -> String {
        let dates = self
            .momentum
            .into_iter()
            .flatten()
            .chain(self.entry)
            .chain(self.exit);
        let mut missing = Vec::new();
        for row in rows.iter().filter(|row| row.final_score.is_some()) {
            let series = prices.get(&row.code);
            for date in dates.clone() {
                if series.is_none_or(|series| !series.contains_key(&date)) {
                    missing.push(format!("{}@{date}", row.code));
                }
            }
        }
        missing.join("|")
    }
}

fn ranks<T: Ord>(values: &[T]) -> Vec<f64> {
    let mut ordered: Vec<_> = (0..values.len()).collect();
    ordered.sort_unstable_by_key(|&index| &values[index]);
    let mut ranks = vec![0.0; values.len()];
    let mut start = 0;
    while start < ordered.len() {
        let end = start
            + ordered[start..].partition_point(|&index| values[index] == values[ordered[start]]);
        // Tied observations share the mean of their one-based ranks.
        let rank = (start + 1 + end) as f64 / 2.0;
        for &index in &ordered[start..end] {
            ranks[index] = rank;
        }
        start = end;
    }
    ranks
}

fn spearman<T: Ord>(left: &[T], right: &[Decimal]) -> Option<f64> {
    if left.len() < 3 {
        return None;
    }
    let center = (left.len() + 1) as f64 / 2.0;
    let (mut covariance, mut var_left, mut var_right) = (0.0, 0.0, 0.0);
    for (x, y) in ranks(left).into_iter().zip(ranks(right)) {
        let (x, y) = (x - center, y - center);
        covariance += x * y;
        var_left += x * x;
        var_right += y * y;
    }
    let scale = (var_left * var_right).sqrt();
    (scale > 0.0).then(|| covariance / scale)
}

fn quartile_spread<T: Ord>(values: &[T], returns: &[Decimal]) -> Option<Decimal> {
    if values.len() < 4 {
        return None;
    }
    let mut ordered: Vec<_> = values.iter().collect();
    ordered.sort_unstable();
    let size = values.len().div_ceil(4);
    let low = ordered[size - 1];
    let high = ordered[values.len() - size];
    // Include ties at both cutoffs, but never compare overlapping groups.
    if low >= high {
        return None;
    }
    let mean = |include: &dyn Fn(&T) -> bool| {
        let mut sum = Decimal::ZERO;
        let mut count = 0usize;
        for (value, ret) in values.iter().zip(returns) {
            if include(value) {
                sum += ret;
                count += 1;
            }
        }
        sum / Decimal::from(count)
    };
    Some((mean(&|value| value >= high) - mean(&|value| value <= low)) * Decimal::ONE_HUNDRED)
}

fn csv_header(compare: bool) -> Vec<&'static str> {
    let mut header = vec![
        "source",
        "as_of",
        "computed_at",
        "horizon",
        "entry",
        "exit",
        "status",
        "complete_scores",
        "companies",
        "score_spearman",
        "momentum20_spearman",
        "score_quartile_pp",
        "momentum20_quartile_pp",
    ];
    if compare {
        header.extend([
            "prices",
            "delta_spearman",
            "delta_quartile_pp",
            "shared_returns",
            "momentum_start",
            "momentum_end",
            "missing_prices",
        ]);
    }
    header
}

impl Window {
    fn record(
        &self,
        snapshot: &Snapshot,
        prices: &Prices,
        complete: usize,
        reconstructed: bool,
        variant: Option<&str>,
    ) -> Vec<String> {
        let display =
            |value: Option<f64>| value.map(|value| format!("{value:.6}")).unwrap_or_default();
        let percentage = |value: Option<Decimal>| {
            value
                .map(|value| value.round_dp(6).to_string())
                .unwrap_or_default()
        };
        let observations = self.sample(&snapshot.rows, prices);
        let score: Vec<_> = observations.iter().map(|row| row.score).collect();
        let momentum: Vec<_> = observations.iter().map(|row| row.momentum).collect();
        let returns: Vec<_> = observations.iter().map(|row| row.later_return).collect();
        let status = if self.exit.is_none() {
            "pending"
        } else if observations.len() < 3 {
            "insufficient_prices"
        } else {
            "measured"
        };
        let rho = spearman(&score, &returns);
        let baseline_rho = spearman(&momentum, &returns);
        let spread = quartile_spread(&score, &returns);
        let baseline_spread = quartile_spread(&momentum, &returns);
        let mut record = vec![
            if reconstructed {
                "reconstructed"
            } else {
                "recorded"
            }
            .into(),
            snapshot.as_of.to_string(),
            snapshot
                .computed_at
                .map(|time| time.to_rfc3339())
                .unwrap_or_default(),
            self.horizon.label().into(),
            self.entry.map(|day| day.to_string()).unwrap_or_default(),
            self.exit.map(|day| day.to_string()).unwrap_or_default(),
            status.into(),
            complete.to_string(),
            observations.len().to_string(),
            display(rho),
            display(baseline_rho),
            percentage(spread),
            percentage(baseline_spread),
        ];
        if let Some(variant) = variant {
            record.extend([
                variant.to_string(),
                display(rho.zip(baseline_rho).map(|(a, b)| a - b)),
                percentage(spread.zip(baseline_spread).map(|(a, b)| a - b)),
                self.shared_returns
                    .map(|n| n.to_string())
                    .unwrap_or_default(),
                self.momentum.map(|d| d[0].to_string()).unwrap_or_default(),
                self.momentum.map(|d| d[1].to_string()).unwrap_or_default(),
                self.missing_prices(&snapshot.rows, prices),
            ]);
        }
        record
    }
}

fn main() -> Result<()> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    let compare = args.last().is_some_and(|s| s == "--compare");
    if compare {
        args.pop();
    }
    ensure!(
        args.len() == 2 || (args.len() == 3 && args[2] == "--reconstructed"),
        "usage: validate_scoring ARCHIVE YYYY-MM-DD [--reconstructed] [--compare]"
    );
    let root = Path::new(&args[0]);
    let cutoff = args[1].parse().context("invalid cutoff date")?;
    let reconstructed = args.len() == 3;
    evaluate(root, cutoff, reconstructed, compare, stdout().lock())
}

fn evaluate(
    root: &Path,
    cutoff: NaiveDate,
    reconstructed: bool,
    compare: bool,
    writer: impl std::io::Write,
) -> Result<()> {
    let rankings = if reconstructed {
        reconstructed_rankings(cutoff)?
    } else {
        recorded_rankings(root, cutoff)?
    };
    let codes = rankings
        .values()
        .flat_map(|snapshot| snapshot.rows.iter().map(|row| row.code.as_str()))
        .collect();
    let histories = histories(root, &codes)?;
    let baseline = prices(&histories, cutoff, true, false);
    let sessions: Vec<_> = baseline
        .values()
        .flat_map(|series| series.keys().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut output = csv::Writer::from_writer(writer);
    let mut variants = vec![("adjusted", baseline)];
    if compare {
        variants.extend([
            ("adjusted_pzu", prices(&histories, cutoff, true, true)),
            ("close", prices(&histories, cutoff, false, false)),
            ("close_pzu", prices(&histories, cutoff, false, true)),
        ]);
    }
    output.write_record(csv_header(compare))?;
    let mut previous_exit = [None; 2];
    for (day, snapshot) in rankings {
        let entry = sessions.partition_point(|date| *date <= day);
        let momentum = momentum_dates(&sessions, day);
        let complete = snapshot
            .rows
            .iter()
            .filter(|row| row.final_score.is_some())
            .count();
        for (idx, horizon) in [Horizon::TenSessions, Horizon::ThreeMonths]
            .into_iter()
            .enumerate()
        {
            let end = horizon.exit(&sessions, entry);
            if compare && end.is_none() {
                continue;
            }
            let overlap = previous_exit[idx].map(|i: usize| i.saturating_sub(entry));
            previous_exit[idx] = end.map(|day| sessions.partition_point(|d| *d < day));
            let window = Window {
                horizon,
                momentum,
                entry: sessions.get(entry).copied(),
                exit: end,
                shared_returns: overlap,
            };
            for (variant, prices) in &variants {
                let record = window.record(
                    &snapshot,
                    prices,
                    complete,
                    reconstructed,
                    compare.then_some(*variant),
                );
                output.write_record(record)?;
            }
        }
    }
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_matches_reconstructed_windows_and_all_price_variants() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../research/return-validation");
        let data = root.join("replay/data");
        let cutoff = "2026-12-12".parse()?;
        let mut output = Vec::new();
        evaluate(&data, cutoff, true, true, &mut output)?;
        ensure!(
            output == std::fs::read(root.join("closed-windows.csv"))?,
            "replay differs from reference"
        );
        Ok(())
    }

    #[test]
    fn recorded_rankings_use_the_latest_compatible_same_day_snapshot() -> Result<()> {
        let root = tempfile::tempdir()?;
        let cutoff = "2026-12-12".parse()?;
        for (time, rules, score) in [
            ("2026-12-12T10:00:00Z", SCORING_VERSION, 1),
            ("2026-12-12T11:00:00Z", SCORING_VERSION, 2),
            ("2026-12-12T12:00:00Z", "incompatible", 3),
            ("2026-12-13T10:00:00Z", SCORING_VERSION, 4),
        ] {
            let folder = root.path().join(score.to_string());
            std::fs::create_dir(&folder)?;
            let snapshot = serde_json::json!({
                "as_of": cutoff,
                "computed_at": time,
                "scoring_version": rules,
                "rows": [{"code": "ALLEGRO", "final_score": score}]
            });
            std::fs::write(folder.join("ranking.json"), snapshot.to_string())?;
        }
        let daily = recorded_rankings(root.path(), cutoff)?;
        assert_eq!(daily.len(), 1);
        assert_eq!(daily[&cutoff].rows[0].final_score, Some(2));
        Ok(())
    }

    #[test]
    fn ties_get_average_ranks_and_overlapping_quartiles_are_undefined() {
        let returns = [1, 2, 3, 4].map(Decimal::from);
        assert_eq!(ranks(&[1, 0, 1, 3]), [2.5, 1.0, 2.5, 4.0]);
        assert_eq!(spearman(&[3, 2, 1, 0], &returns), Some(-1.0));
        assert_eq!(spearman(&[0; 4], &returns), None);
        assert_eq!(quartile_spread(&[0; 4], &returns), None);
        assert_eq!(
            quartile_spread(&[0, 0, 1, 1], &returns),
            Some(Decimal::from(200))
        );
    }

    #[test]
    fn horizons_require_an_available_exit_session() {
        let sessions: Vec<_> = ["2026-01-30", "2026-04-29", "2026-04-30", "2026-05-04"]
            .map(|date| date.parse().unwrap())
            .to_vec();
        assert_eq!(Horizon::ThreeMonths.exit(&sessions, 0), Some(sessions[2]));
        assert_eq!(Horizon::ThreeMonths.exit(&sessions, 1), None);
        assert_eq!(Horizon::TenSessions.exit(&sessions, 0), None);
    }
}
