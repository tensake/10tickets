#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
profile=release
if [[ ${1:-} == --debug ]]; then profile=debug; fi
if [[ $(wasm-bindgen --version) != "wasm-bindgen 0.2.130" ]]; then
    echo "Install wasm-bindgen-cli 0.2.130 (cargo install --locked wasm-bindgen-cli --version 0.2.130)" >&2
    exit 1
fi
target=wasm32-unknown-unknown
flags=()
if [[ $profile == release ]]; then flags+=(--release); fi
cargo build --locked -p tentickets-web --target "$target" "${flags[@]}"
metadata=$(cargo metadata --locked --format-version 1 --filter-platform "$target" | python3 -c '
import json,sys,pathlib
m=json.load(sys.stdin); print(m["target_directory"])
print(next(pathlib.Path(p["manifest_path"]).parent for p in m["packages"] if p["name"]=="aikyatchi"))')
out=${metadata%%$'\n'*}
assets=${metadata#*$'\n'}/assets
wasm-bindgen --target web --no-typescript --out-dir web/dist --out-name tickets "$out/$target/$profile/tentickets_web.wasm"
cp web/{index.html,start.js,snow.js,mark.svg} "$assets"/aikyatchi.{js,css} web/dist/
cat web/app.css web/style-board-polish.css > web/dist/app.css
