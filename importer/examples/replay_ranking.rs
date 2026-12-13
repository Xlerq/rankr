//! Replay the audited ranking from the small public input set, without a user archive.
use std::path::Path;

use anyhow::{Context, Result, ensure};
use chrono::NaiveDate;
use rankr::ranking::{SCORING_VERSION, rank_directory};
use serde::Deserialize;

#[derive(Deserialize)]
struct Expected {
    as_of: NaiveDate,
    scoring_version: String,
    rows: Vec<serde_json::Value>,
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../research/return-validation/replay");
    let expected: Expected = serde_json::from_slice(&std::fs::read(root.join("expected.json"))?)?;
    ensure!(
        expected.scoring_version == SCORING_VERSION,
        "reference version mismatch"
    );
    // A replay is not a same-day original. Check the chart reconstruction
    // independently of the archived snapshots used for return validation.
    let history: serde_json::Value =
        serde_json::from_str(include_str!("../../data/recalculated_scores.json"))?;
    ensure!(history["scoring_version"] == SCORING_VERSION);
    let date = expected.as_of.to_string();
    let saved = history["rankings"]
        .as_array()
        .context("missing history")?
        .iter()
        .find(|day| day["as_of"] == date)
        .context("missing replay day in history")?["rows"]
        .as_array()
        .context("missing history rows")?;
    ensure!(saved.len() == expected.rows.len());
    let result = rank_directory(&root.join("data"), expected.as_of)?;
    ensure!(
        result.skipped.is_empty(),
        "skipped inputs: {:?}",
        result.skipped
    );
    ensure!(
        expected.rows.len() == 20 && result.rows.len() == 20,
        "expected 20 companies"
    );
    for (index, (actual, reference)) in result.rows.iter().zip(&expected.rows).enumerate() {
        let row = saved
            .iter()
            .find(|r| r["code"] == actual.code)
            .with_context(|| format!("missing history for {}", actual.code))?;
        for field in [
            "fundamental_score",
            "technical_score",
            "sentiment_score",
            "final_score",
        ] {
            ensure!(
                row[field] == reference[field],
                "history mismatch for {}: {field}",
                actual.code
            );
        }
        ensure!(
            serde_json::to_value(actual)? == *reference,
            "rank {}: expected {reference}, got {actual:?}",
            index + 1
        );
    }
    println!("{} {SCORING_VERSION}: 20/20 matching rows", expected.as_of);
    Ok(())
}

#[test]
fn matches_reference_ranking() -> Result<()> {
    main()?;
    main()
}
