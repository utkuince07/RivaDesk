#!/usr/bin/env bash
# Tarayıcı çekirdeğini derler: site/varlik/cekirdek.{js,wasm}. Gerekenler: clang,
# rustup hedefi wasm32-unknown-unknown, wasm-bindgen (Cargo.lock'takiyle aynı sürüm) ve wasm-opt.
set -euo pipefail
cd "$(dirname "$0")"
out=../site/varlik; tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
export RUSTFLAGS='--cfg getrandom_backend="wasm_js"' CC_wasm32_unknown_unknown=clang CARGO_TARGET_DIR=../target/web
cargo build --release --locked --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-name cekirdek --out-dir "$tmp" ../target/web/wasm32-unknown-unknown/release/rivadesk_web.wasm
wasm-opt -Os --all-features "$tmp/cekirdek_bg.wasm" -o "$out/cekirdek_bg.wasm"
cp "$tmp/cekirdek.js" "$out/"
ls -l "$out"/cekirdek*
