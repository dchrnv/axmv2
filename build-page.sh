#!/bin/sh
# Собрать движок для страницы. Нужна цель wasm32-unknown-unknown:
#   rustup target add wasm32-unknown-unknown
set -e
cargo build --release --lib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/axmv2.wasm page/axiom.wasm
