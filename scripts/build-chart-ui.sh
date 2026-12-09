#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."
bindgen="${WASM_BINDGEN:-wasm-bindgen}"
if [[ "$("$bindgen" --version)" != "wasm-bindgen 0.2.128" ]]; then
    echo "Install wasm-bindgen-cli 0.2.128 to match chart-ui/Cargo.toml." >&2
    exit 1
fi

target_dir="${CARGO_TARGET_DIR:-target}"
cargo build --locked -p rankr-chart-ui --target wasm32-unknown-unknown \
    --target-dir "$target_dir" --release
"$bindgen" --target web --no-typescript --out-dir importer/assets \
    "$target_dir/wasm32-unknown-unknown/release/rankr_chart_ui.wasm"
