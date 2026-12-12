#!/bin/sh
set -eu
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
for site in cpu rams ssd hdd; do
  curl -fsS --retry 3 --max-time 30 --max-filesize 8388608 \
    "https://raw.githubusercontent.com/pricify-ai/pc-hardware-prices/main/latest/json/$site.live.json" \
    -o "$work/$site.live.json"
done
cargo run --locked --quiet --example catalog -- "$work" > "$work/prices.json"
mkdir -p target/catalog
cp catalog/index.html target/catalog/
mv "$work/prices.json" target/catalog/
