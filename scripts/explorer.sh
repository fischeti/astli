#!/usr/bin/env bash
#
# Builds the explorer page into site/content/explore/, where the site build
# finds it: the astli-wasm module, through `wasm-bindgen` into
# site/explorer/pkg/, and the page that loads it. Needs the
# wasm32-unknown-unknown target, `wasm-bindgen` at the version Cargo.lock
# holds, and npm.

set -euo pipefail

cd "$(dirname "$0")/.."

out=site/content/explore
# The command's version, which the page shows and a share link names: the
# site is built from the command's release tag.
version=$(cargo pkgid -p astli-cli | sed 's/.*[#@]//')

cargo build --quiet -p astli-wasm --target wasm32-unknown-unknown --release
wasm-bindgen --target web --out-dir site/explorer/pkg \
    target/wasm32-unknown-unknown/release/astli_wasm.wasm

cd site/explorer
npm ci --silent
npm run --silent check
rm -rf "../../$out"
mkdir -p "../../$out"
npx esbuild src/main.ts --bundle --format=esm --minify --log-level=warning \
    --define:ASTLI_VERSION="\"$version\"" --outfile="../../$out/main.js"
cp index.html style.css pkg/astli_wasm_bg.wasm "../../$out/"
# The licences of the crates in the module and of the packages in the bundle.
{
    cat ../../THIRD_PARTY_LICENSES.txt
    ../../scripts/npm-licenses.sh
} >"../../$out/licenses.txt"
