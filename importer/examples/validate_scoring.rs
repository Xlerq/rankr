//! Evaluate recorded rankings against later adjusted closes on the same sessions.

use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::File,
    io::{BufReader, stdout},
    path::Path,
};

use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Months, NaiveDate, Utc};
use rankr::{archive::find_files, model::DailyPriceHistory, ranking::SCORING_VERSION};
use rust_decimal::Decimal;
use serde::Deserialize;

#[derive(Deserialize)]
struct Snapshot {
    as_of: NaiveDate,
    computed_at: DateTime<Utc>,
    scoring_version: Option<String>,
    rows: Vec<Score>,
}

#[derive(Deserialize)]
struct Score {
    code: String,
    final_score: Option<i8>,
}

type Prices = BTreeMap<String, BTreeMap<NaiveDate, Decimal>>;

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path)?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("reading {}", path.display()))
}

fn rankings(
    root: &Path,
    version: &str,
    cutoff: NaiveDate,
) -> Result<BTreeMap<NaiveDate, Snapshot>> {
    let mut daily = BTreeMap::<NaiveDate, Snapshot>::new();
    let mut skipped = Vec::new();
    for path in find_files(root, "ranking.json", &mut skipped)? {
        let snapshot: Snapshot = read(&path)?;
        if snapshot.scoring_version.as_deref() != Some(version)
            || snapshot.as_of > cutoff
            || snapshot.computed_at.date_naive() != snapshot.as_of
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

fn prices(root: &Path, codes: &BTreeSet<&str>, cutoff: NaiveDate) -> Result<Prices> {
    let mut histories = BTreeMap::<String, DailyPriceHistory>::new();
    let mut skipped = Vec::new();
    for path in find_files(root, "history.json", &mut skipped)? {
        let history: DailyPriceHistory = read(&path)?;
        let code = history.instrument.code.as_str();
        if codes.contains(code)
            && histories
                .get(code)
                .is_none_or(|old| history.fetched_at > old.fetched_at)
        {
            histories.insert(code.into(), history);
        }
    }
    ensure!(skipped.is_empty(), "price archive was not read completely");
    Ok(histories
        .into_iter()
        .map(|(code, history)| {
            let prices = history.candles.into_iter().filter_map(|candle| {
                let close = candle
                    .adjusted_close
                    .filter(|close| *close > Decimal::ZERO)?;
                (candle.date <= cutoff && candle.volume > Decimal::ZERO)
                    .then_some((candle.date, close))
            });
            (code, prices.collect())
        })
        .collect())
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

fn sample(
    rows: &[Score],
    prices: &Prices,
    sessions: &[NaiveDate],
    as_of: NaiveDate,
    entry: NaiveDate,
    exit: NaiveDate,
) -> Vec<Observation> {
    let before = sessions.partition_point(|date| *date < as_of);
    let Some(start) = before.checked_sub(21) else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            let score = row.final_score?;
            let series = prices.get(&row.code)?;
            let momentum =
                series.get(&sessions[before - 1])? / series.get(&sessions[start])? - Decimal::ONE;
            let later_return = series.get(&exit)? / series.get(&entry)? - Decimal::ONE;
            Some(Observation {
                score,
                momentum,
                later_return,
            })
        })
        .collect()
}

fn ranks<T: Ord>(values: &[T]) -> Vec<f64> {
    let mut ordered: Vec<_> = (0..values.len()).collect();
    ordered.sort_unstable_by_key(|&index| &values[index]);
    let mut ranks = vec![0.0; values.len()];
    let mut start = 0;
    while start < ordered.len() {
        let end = start
            + ordered[start..].partition_point(|&index| values[index] == values[ordered[start]]);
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

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    ensure!(
        (2..=3).contains(&args.len()),
        "usage: validate_scoring ARCHIVE YYYY-MM-DD [SCORING_VERSION]"
    );
    let root = Path::new(&args[0]);
    let cutoff = args[1].parse().context("invalid cutoff date")?;
    let version = args.get(2).map_or(SCORING_VERSION, String::as_str);
    let rankings = rankings(root, version, cutoff)?;
    let codes = rankings
        .values()
        .flat_map(|snapshot| snapshot.rows.iter().map(|row| row.code.as_str()))
        .collect();
    let prices = prices(root, &codes, cutoff)?;
    let sessions: Vec<_> = prices
        .values()
        .flat_map(|series| series.keys().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let display = |value: Option<f64>| value.map(|value| format!("{value:.6}")).unwrap_or_default();
    let percentage = |value: Option<Decimal>| {
        value
            .map(|value| value.round_dp(6).to_string())
            .unwrap_or_default()
    };
    let mut output = csv::Writer::from_writer(stdout().lock());
    output.write_record([
        "scoring_version",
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
    ])?;
    for (day, snapshot) in rankings {
        let entry = sessions.partition_point(|date| *date <= day);
        let complete = snapshot
            .rows
            .iter()
            .filter(|row| row.final_score.is_some())
            .count();
        for horizon in [Horizon::TenSessions, Horizon::ThreeMonths] {
            let end = horizon.exit(&sessions, entry);
            let observations = end.map_or_else(Vec::new, |end| {
                sample(
                    &snapshot.rows,
                    &prices,
                    &sessions,
                    day,
                    sessions[entry],
                    end,
                )
            });
            let score: Vec<_> = observations.iter().map(|row| row.score).collect();
            let momentum: Vec<_> = observations.iter().map(|row| row.momentum).collect();
            let returns: Vec<_> = observations.iter().map(|row| row.later_return).collect();
            let entry_day = sessions.get(entry);
            let status = if end.is_none() {
                "pending"
            } else if observations.len() < 3 {
                "insufficient_prices"
            } else {
                "measured"
            };
            output.write_record([
                version.into(),
                day.to_string(),
                snapshot.computed_at.to_rfc3339(),
                horizon.label().into(),
                entry_day.map(ToString::to_string).unwrap_or_default(),
                end.map(|day| day.to_string()).unwrap_or_default(),
                status.into(),
                complete.to_string(),
                observations.len().to_string(),
                display(spearman(&score, &returns)),
                display(spearman(&momentum, &returns)),
                percentage(quartile_spread(&score, &returns)),
                percentage(quartile_spread(&momentum, &returns)),
            ])?;
        }
    }
    output.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
