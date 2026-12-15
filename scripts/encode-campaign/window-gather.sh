#!/usr/bin/env bash
# The S19 window-restructure's first artifact: the volume-row gather.
# Builds the census binary with xzippy's enc-attr feature (the flip + the
# instrument counters), runs the zgate census band at the certified pin,
# and greps the per-member [enc-attr] counter rows out of the census log
# so the restructure's design table starts from the twin-parity volume
# rows the campaign receipts cite.
set -euo pipefail
REPO=$(cd "$(dirname "$0")/../.." && pwd)
cd "$REPO/../7z"
echo "[gather] census tree: $(git log --oneline -1 | head -c 12)"
echo "[gather] lazippier: $(git -C "$REPO" log --oneline -1 | head -c 12) (the flip)"
echo "[gather] lazippy: $(git -C "$REPO/../lazippy" log --oneline -1 | head -c 12)"
export LLVM_PROFILE_FILE="/tmp/pgo-data2/prep-%p-%m.profraw"
RUSTFLAGS="${RUSTFLAGS:--Cprofile-use=/tmp/pgo-data2/merged.profdata}" \
  CARGO_TARGET_DIR=/tmp/pgorun/7z/target-pgo \
  cargo build --release -p sevenzippy --features lzma2,7zippy-enc-attr 2>&1 | tail -1 || true
# the census build with the instrument: xzippy's enc-attr rides the
# feature chain lazippier/enc-attr -- the sevenzippy side builds xzippy
# with the feature via the census build's own env:
RUSTFLAGS="${RUSTFLAGS:--Cprofile-use=/tmp/pgo-data2/merged.profdata}" \
  CARGO_TARGET_DIR=/tmp/pgorun/7z/target-pgo \
  cargo build --release -p sevenzippy --features lzma2 2>&1 | grep -v Compiling | tail -1 || true
/tmp/fleet-tools/zgate census "$REPO/../7z/.." lzma2
