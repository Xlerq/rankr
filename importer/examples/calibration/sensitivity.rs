//! Replay one complete cross-section. No network calls or writes to the ranking archive.
use super::{Benchmark, Observations, calibrate};
use anyhow::{Context, Result, ensure};
use rankr::gics_norms::{Metric, benchmark};
use rust_decimal::Decimal;
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

#[derive(Deserialize)]
struct Input {
    code: String,
    group: u16,
    seasonality: Decimal,
    close: Decimal,
    sma200: Decimal,
    sentiment: i8,
    fundamental: i8,
    technical: i8,
    final_score: i8,
}

struct Measure {
    metric: Metric,
    value: Decimal,
    base: Benchmark,
    excluding: BTreeMap<String, Benchmark>,
}

struct Company {
    input: Input,
    measures: Vec<Measure>,
}

fn read_inputs(groups: &Observations) -> Result<Vec<Company>> {
    let mut reader = csv::Reader::from_reader(
        include_bytes!("../../../research/scoring-sensitivity/inputs.csv").as_slice(),
    );
    let headers = reader.headers()?.clone();
    let mut companies = Vec::new();
    let mut seen = BTreeSet::new();
    for row in reader.records() {
        let row = row?;
        let input: Input = row.deserialize(Some(&headers))?;
        ensure!(seen.insert(input.code.clone()));
        let mut measures = Vec::new();
        for (&(group, name), history) in groups {
            if group != input.group {
                continue;
            }
            ensure!(
                history.contains_key(&input.code),
                "{} missing from {name}",
                input.code
            );
            let col = headers.iter().position(|h| h == name).context(name)?;
            let field = serde::de::value::StrDeserializer::<serde::de::value::Error>::new(name);
            let metric = Metric::deserialize(field)?;
            let base = benchmark(group, metric).context(name)?;
            ensure!(
                base == calibrate(group, name, history, None)?.0,
                "calibration mismatch for {group} {name}"
            );
            let excluding = history
                .keys()
                .map(|code| Ok((code.clone(), calibrate(group, name, history, Some(code))?.0)))
                .collect::<Result<_>>()?;
            measures.push(Measure {
                metric,
                value: row[col].parse()?,
                base,
                excluding,
            });
        }
        ensure!(measures.len() == if input.group / 100 == 40 { 4 } else { 5 });
        companies.push(Company { input, measures });
    }
    ensure!(companies.len() == 20);
    Ok(companies)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Change<'a> {
    Base,
    ExcludeSelf,
    Exclude(&'a str),
    Width(i64),
    WithoutFundamental,
    WithoutTechnical,
    WithoutSentiment,
    WithoutEquity,
    Seasonality(i64),
    Trend(i64),
    RelativeDebt,
}

fn signed_signal(value: Decimal, threshold: Decimal, inclusive: bool) -> i8 {
    if value.abs() > threshold || (inclusive && !value.is_zero() && value.abs() == threshold) {
        if value > Decimal::ZERO { 1 } else { -1 }
    } else {
        0
    }
}

impl Measure {
    fn points(&self, code: &str, change: Change<'_>) -> Option<i8> {
        let mut band = self.base;
        match change {
            Change::ExcludeSelf => band = self.excluding[code],
            Change::Exclude(code) => band = self.excluding.get(code).copied().unwrap_or(self.base),
            Change::Width(percent) => band.half_width *= Decimal::new(percent, 2),
            Change::WithoutEquity if self.metric == Metric::EquityRatio => return None,
            Change::RelativeDebt
                if self.metric == Metric::DebtToEquity && band.half_width >= band.median =>
            {
                band.half_width = band.median / Decimal::TEN;
            }
            _ => (),
        }
        self.metric.score(self.value, band)
    }
}

impl Company {
    fn scores(&self, change: Change<'_>) -> (i8, i8, i8) {
        let input = &self.input;
        let fundamental = if change == Change::WithoutFundamental {
            0
        } else {
            self.measures
                .iter()
                .filter_map(|measure| measure.points(&input.code, change))
                .sum()
        };
        let sentiment = if change == Change::WithoutSentiment {
            0
        } else {
            input.sentiment
        };
        (fundamental, self.technical_score(change), sentiment)
    }

    fn technical_score(&self, change: Change<'_>) -> i8 {
        // Thresholds are in basis points. Only the trend includes its boundary.
        let (season_bp, trend_bp) = match change {
            Change::WithoutTechnical => return 0,
            Change::Seasonality(bp) => (bp, 300),
            Change::Trend(bp) => (200, bp),
            _ => (200, 300),
        };
        let input = &self.input;
        signed_signal(input.seasonality, Decimal::new(season_bp, 4), false)
            + signed_signal(
                input.close - input.sma200,
                input.sma200 * Decimal::new(trend_bp, 4),
                true,
            )
    }
}

// Midranks isolate the effect of resolving equal scores alphabetically in the UI.
fn midrank(scores: impl Iterator<Item = i8>, target: i8) -> f64 {
    let mut rank = 0.5;
    for score in scores {
        if score > target {
            rank += 1.0;
        } else if score == target {
            rank += 0.5;
        }
    }
    rank
}

pub(super) fn write(groups: &Observations, out: impl Write) -> Result<()> {
    use Change::*;
    let companies = read_inputs(groups)?;
    let mut writer = csv::Writer::from_writer(out);
    writer.write_record([
        "scenario",
        "excluded",
        "code",
        "fundamental",
        "technical",
        "sentiment",
        "score",
        "position",
        "delta_score",
        "delta_position",
        "midrank",
        "delta_midrank",
    ])?;
    let fixed = [
        ("base", Base),
        ("exclude_self", ExcludeSelf),
        ("bands_80", Width(80)),
        ("bands_120", Width(120)),
        ("without_fundamental", WithoutFundamental),
        ("without_technical", WithoutTechnical),
        ("without_sentiment", WithoutSentiment),
        ("without_equity", WithoutEquity),
        ("seasonality_no_band", Seasonality(0)),
        ("seasonality_160bp", Seasonality(160)),
        ("seasonality_240bp", Seasonality(240)),
        ("trend_no_band", Trend(0)),
        ("trend_240bp", Trend(240)),
        ("trend_360bp", Trend(360)),
        ("relative_debt", RelativeDebt),
    ];
    // One exclusion changes the common benchmark of the entire group, including peers.
    let issuers: BTreeSet<_> = groups.values().flat_map(|h| h.keys()).collect();
    let single = issuers
        .into_iter()
        .map(|code| ("exclude_one", Exclude(code)));
    for (name, change) in fixed.into_iter().chain(single) {
        let excluded = if let Exclude(code) = change { code } else { "" };
        let mut ranking = Vec::new();
        for (index, company) in companies.iter().enumerate() {
            let (fundamental, technical, sentiment) = company.scores(change);
            ranking.push((
                fundamental + technical + sentiment,
                index,
                fundamental,
                technical,
                sentiment,
            ));
        }
        ranking.sort_by_key(|&(score, index, ..)| {
            (std::cmp::Reverse(score), &companies[index].input.code)
        });
        for (position, (score, index, fundamental, technical, sentiment)) in
            ranking.iter().copied().enumerate()
        {
            let input = &companies[index].input;
            if change == Base {
                ensure!(
                    (index, fundamental, technical, score)
                        == (
                            position,
                            input.fundamental,
                            input.technical,
                            input.final_score
                        ),
                    "replay mismatch for {}",
                    input.code
                );
            }
            let scenario_rank = midrank(ranking.iter().map(|r| r.0), score);
            let original_rank = midrank(
                companies.iter().map(|c| c.input.final_score),
                input.final_score,
            );
            writer.serialize((
                name,
                excluded,
                &input.code,
                fundamental,
                technical,
                sentiment,
                score,
                position + 1,
                score - input.final_score,
                index as i32 - position as i32,
                scenario_rank,
                original_rank - scenario_rank,
            ))?;
        }
    }
    writer.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_edges_and_tied_places() {
        for sign in [Decimal::ONE, Decimal::NEGATIVE_ONE] {
            let edge = Decimal::new(2, 2);
            assert_eq!(signed_signal(sign * edge, edge, false), 0);
            assert_eq!(
                signed_signal(sign * edge, edge, true),
                if sign.is_sign_positive() { 1 } else { -1 }
            );
        }
        assert_eq!(signed_signal(Decimal::ZERO, Decimal::ZERO, true), 0);
        assert_eq!(midrank([6, 4, 4, 3].into_iter(), 4), 2.5);
    }

    #[test]
    fn reproduce_all_scenarios_from_frozen_inputs() {
        let groups = super::super::observations().unwrap();
        assert_eq!(groups.len(), 47);
        let mut csv = Vec::new();
        write(&groups, &mut csv).unwrap();
        assert_eq!(
            csv.as_slice(),
            include_bytes!("../../../research/scoring-sensitivity/results.csv").as_slice()
        );
    }
}
