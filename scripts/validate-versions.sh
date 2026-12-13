#!/usr/bin/env bash
# Evaluate the last same-day original per version in the thesis data set.
set -euo pipefail
cd "$(dirname "$0")/.."
data=research/return-validation/replay/data
# Read the version from the archive so the full identifier is passed to the validator.
for directory in "$data"/v[0-9]*/; do
    versions=$(sed -n 's/^  "scoring_version": "\(.*\)",$/\1/p' "$directory"*/ranking.json | sort -u)
    [[ -n "$versions" && "$versions" != *$'\n'* ]] || exit 1
    printf '%s\n' "$versions"
done | sort -V | while read -r version; do
    cargo run --locked --offline --quiet -p rankr --example validate_scoring -- \
        "$data" 2026-12-12 "$version" --compare
done | awk 'NR == 1 || !/^scoring_version,/'
