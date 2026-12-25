#!/bin/sh
# Builds the web app into dist/. Usage: web/build.sh [release|web-dev]
# Needs the wasm32-unknown-unknown target, and wasm-bindgen-cli matching Cargo.lock.
set -eu
cd "$(dirname "$0")/.."
profile=${1:-release}
cargo build -p fullscore --lib --target wasm32-unknown-unknown --profile "$profile" --target-dir target/web
mkdir -p dist
wasm-bindgen --target web --no-typescript --out-dir dist "target/web/wasm32-unknown-unknown/$profile/fullscore_app.wasm"
cp web/index.html sounds/orchestra.sf3 dist/
