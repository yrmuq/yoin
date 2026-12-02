#!/bin/sh
set -eu
node --test tests/*.cjs
cargo test --locked
cargo test --locked --manifest-path packaging/tools/Cargo.toml
