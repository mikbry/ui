#!/usr/bin/env bash
# Checks that a library which uses the default features of `mikui` does not
# break a Console or a Web application that depends on it too.
# Run `cargo fetch --locked` first; the build is offline. Needs the
# wasm32-unknown-unknown target.
#
#   scripts/check-two-crates.sh
set -euo pipefail
cd "$(dirname "$0")/.."

fixture=crates/mikui/tests/fixtures/two-crates
# The versions of the repository. Cargo adds the fixture's own packages.
cp Cargo.lock "$fixture/Cargo.lock"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
manifest=(--manifest-path "$fixture/Cargo.toml" --offline)

# One application at a time: one command for both would turn on `web` and
# `console` together.
echo "== console-app: build and run"
cargo run "${manifest[@]}" -p console-app
echo "== web-app: check for wasm32"
cargo check "${manifest[@]}" -p web-app --target wasm32-unknown-unknown
echo "both applications build beside the library"
