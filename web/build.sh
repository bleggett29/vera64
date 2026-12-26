#!/bin/sh
# (C) 2026 VERA Labs by Brian Scott. GPL-3.0-or-later.
# Build VERA64 for the browser: web/www/vera64.wasm + web/www/index.html.
# Needs the wasm32-unknown-unknown target:  rustup target add wasm32-unknown-unknown
# (or, without it, the standard library source as rust-src and VERA64_BUILD_STD=1,
#  which builds std itself: RUSTC_BOOTSTRAP=1 cargo build -Zbuild-std=std,panic_abort ...)
set -e
cd "$(dirname "$0")/.."
if [ -n "$VERA64_BUILD_STD" ]; then
  RUSTC_BOOTSTRAP=1 cargo build -p vera64-web --profile web --target wasm32-unknown-unknown -Zbuild-std=std,panic_abort
else
  cargo build -p vera64-web --profile web --target wasm32-unknown-unknown
fi
cp target/wasm32-unknown-unknown/web/vera64_web.wasm web/www/vera64.wasm
ls -l web/www/vera64.wasm
