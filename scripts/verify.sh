#!/usr/bin/env bash
# Run against fresh local directories only. Requires loopback, Chromium and ChromeDriver.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p tentickets-web --target wasm32-unknown-unknown --locked -- -D warnings
cargo test --workspace --locked
bash scripts/build.sh
python3 scripts/smoke.py
python3 scripts/browser.py
python3 web/check_ui.py
python3 scripts/bench.py "$@"
