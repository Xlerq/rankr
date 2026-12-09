# rankr

Local ranking of GPW companies from the bundled WIG20 map, written in Rust.
The program refreshes its data first, then serves the existing three-family
ranking at `http://127.0.0.1:3000/`.

## Run

Install from the repository root with Rust 1.89 or newer:

```bash
cargo install --path importer --locked
```

Start the program without arguments:

```bash
rankr
```

The archive lives in `$XDG_DATA_HOME/rankr` or, by default,
`$HOME/.local/share/rankr`. Set `RANKR_DATA_DIR` to an absolute path to use a
different archive. You can start `rankr` from any working directory.

Run `rankr --offline` to open an existing archive at the date of its latest
saved ranking. This mode skips downloads and leaves the archive untouched.

If upgrading from a version that used `data/collected`, copy that directory to
the new archive location before the first launch. For the default location,
run this from the directory containing the old `data/collected`:

```bash
mkdir -p "$HOME/.local/share" &&
mkdir "$HOME/.local/share/rankr" &&
cp -a data/collected/. "$HOME/.local/share/rankr/"
```

Company codes, ISINs and Yahoo symbols come from `data/raw/wig20_symbols.csv`,
embedded in the binary during compilation. Data sources require no API keys.

## Data refresh

At startup:

- GPW / Notoria fundamentals are checked once successfully per UTC day and
  company. Save a snapshot when the parsed report changes. For an unchanged
  report, record only the check date. Fundamental scores use the frozen GICS
  averages and the relative tolerance described in [the calibration notes](research/gics-norms/README.md).
- KNF short positions are refreshed on every launch. Archive and parse each
  register page once, then save an observation per company, including companies
  with no positions. Retry transient HTTP and network errors up to two times per page.
- Yahoo price history refreshes the full daily series on the first successful
  fetch of each UTC day. The replacement includes corrections to earlier sessions.

Fundamentals and shorts keep separate dated snapshots. A company's selected
history file is replaced atomically. A failed write or a response missing a
previously saved session leaves the old file intact. Archives with several histories use the latest
`fetched_at`. Raw history responses are kept for the initial
import and for responses that failed validation.

A failure for one company is printed to stderr and does not stop the other
companies or the page. Axum starts only after the entire refresh finishes.

On a fresh run, the current KNF register supplies the first weekly observation.
Until there are observations for the current and previous ISO weeks, companies
with both fundamentals and technicals show a labeled provisional result. The
score history records only complete results as points.

## Ranking history

After refreshing data, each launch calculates and archives a ranking before
starting the web server. Files are saved relative to the archive:

```text
rankings/YYYY-MM-DD_HH-MM-SS.nnnnnnnnnZ/ranking.json
```

Each file contains the UTC calculation timestamp (`computed_at`), ranking date
(`as_of`), `scoring_version`, and rows with company codes, sectors, all three
family scores and `final_score`. Missing scores stay `null`, while genuine
zeros stay `0`. Empty rankings are not archived.

Earlier snapshots are never overwritten, including repeated launches on the
same day. Reloading the page does not create snapshots. Collection requires
running the program; there is no background schedule or historical backfill.
Snapshots use the data available locally after that launch's refresh, including
older data if some downloads failed. An archive error is printed to stderr and
does not stop the web server. Keep a backup of the archive directory.

**Historia punktów** displays one series calculated with the current scoring
version. To use the backfill supplied in `data/recalculated_scores.json` with
another archive, copy it into that archive's `rankings/` directory. The file's
`scoring_version` must match the running application. New rankings extend the
series with the latest saved observation for each company and UTC date. The
backfill uses local data and, where needed, historical public KNF reports and
verified prices. A missing component leaves the final score blank.

### Chart code

The chart interactions are written in Rust and compiled to WebAssembly. The
server embeds the module and its generated browser bindings. After editing
`chart-ui`, regenerate the bundled assets from the repository root:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.128 --locked
bash scripts/build-chart-ui.sh
```

When changing scoring formulas, thresholds or weights, increment
`SCORING_VERSION` in `importer/src/ranking.rs` to distinguish stored models.

## Ranking page

Open `http://127.0.0.1:3000/`. The server indexes the archive at startup. Each
request calculates the ranking for today's UTC date from those indexed files.
The table and company card share the same scoring code. The table shows:

`code`, `gics_sector`, `fundamental_score`, `technical_score`, `sentiment_score`,
`final_score`.

The final score is the sum of all three
families with weights 1/1/1; a missing family gives a missing final score. Rows
keep the ranking's order. An empty cell means a missing result, while a genuine
zero is displayed as `0`.

Sentiment uses `v2-weekly-sentiment`: the latest available observation in the
current ISO week versus the latest in the immediately preceding ISO week, for
the same ISIN, using UTC fetch dates. The current week is provisional; a missing
week gives a missing score. Old ranking snapshots retain their original scores.
Two empty position lists give zero. The first snapshot alone cannot produce sentiment.
