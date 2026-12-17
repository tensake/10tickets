#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
bash web/build.sh
cargo build --locked --release -p tentickets
