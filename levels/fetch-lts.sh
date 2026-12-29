#!/usr/bin/env bash
# Download the Large Test Suite (3,272 levels; copyright its authors, so not
# in git) and soksolv's published per-level times for soksolv and Festival.
set -euo pipefail
cd "$(dirname "$0")"
mkdir -p lts
tmp=$(mktemp -d)
curl -fsSL "https://sourceforge.net/projects/sokoban-solver-statistics/files/Large%20Test%20Suite.zip/download" -o "$tmp/lts.zip"
unzip -qj "$tmp/lts.zip" '*.xsb' -d "$tmp/packs"
mv "$tmp"/packs/*.xsb lts/
curl -fsSL "https://raw.githubusercontent.com/healeycodes/soksolv/main/benchmark/results.tsv" -o lts/rivals.tsv
rm -r "$tmp"
ls lts/*.xsb | wc -l
