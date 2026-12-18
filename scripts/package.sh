#!/usr/bin/env bash
# Only native packages: the server, WASM and migrations must agree.
set -euo pipefail
cd "$(dirname "$0")/.."
arch=$(uname -m)
[[ $(uname -s) == Linux && ( $arch == x86_64 || $arch == aarch64 ) ]] || exit 2
export CARGO_TARGET_DIR="$PWD/target"
name="10tickets-$(python3 scripts/version.py)-linux-$arch"
bash scripts/build.sh
out="$PWD/target/packages"
mkdir -p "$out"
scratch=$(mktemp -d "$PWD/target/pack.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
dir="$scratch/$name"
mkdir -p "$dir"/{web/dist,scripts}
install -m 755 target/release/tentickets "$dir/"
install -m 644 web/dist/{index.html,mark.svg,start.js,snow.js,tickets.js,tickets_bg.wasm,aikyatchi.css,aikyatchi.js,app.css} "$dir/web/dist/"
install -m 755 scripts/{local_test,snapshot}.py "$dir/scripts/"
cp -r LICENSE README.md PROGRESS.md docs "$dir/"
tar -C "$scratch" -czf "$scratch/$name.tar.gz" "$name"
mkdir "$scratch/unpacked"
tar -C "$scratch/unpacked" -xzf "$scratch/$name.tar.gz"
payload="$scratch/unpacked/$name"
TEN_TEST_BINARY="$payload/tentickets" TEN_TEST_ASSETS="$payload/web/dist" python3 scripts/smoke.py
mv "$scratch/$name.tar.gz" "$out/"
echo "Verified $out/$name.tar.gz"
