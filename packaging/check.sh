#!/bin/sh
set -eu
node --test tests/*.cjs
python3 -B tests/packaging_test.py
cargo test --locked
cargo test --locked --manifest-path packaging/tools/Cargo.toml
