use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::BufReader,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use rankr::{archive::find_files, model::DailyPriceHistory};

pub(super) fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
    serde_json::from_reader(BufReader::new(file))
        .with_context(|| format!("reading {}", path.display()))
}

pub(super) type Histories = BTreeMap<String, DailyPriceHistory>;

pub(super) fn histories(root: &Path, codes: &BTreeSet<&str>) -> Result<Histories> {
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
    Ok(histories)
}
