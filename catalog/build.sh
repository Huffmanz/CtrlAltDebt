#!/bin/sh
set -eu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cargo run --locked --quiet --example catalog > "$work/prices.json"
mkdir -p target/catalog
cp catalog/index.html target/catalog/
mv "$work/prices.json" target/catalog/
