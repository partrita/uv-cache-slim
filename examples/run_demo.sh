#!/usr/bin/env bash
# Regenerate the committed examples/ outputs from a deterministic demo tree.
# The tree (sizes + mtimes) and --now are fixed, so every output is byte-for-byte
# reproducible. CI verifies `git diff --exit-code -- examples/` after running.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="${UV_CACHE_SLIM_DEMO_OUT:-$ROOT/examples}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
PY="${PYTHON:-python3}"
NOW="2026-12-30T04:00:00+09:00"

if [ -n "${UV_CACHE_SLIM_BIN:-}" ]; then
  BIN="$UV_CACHE_SLIM_BIN"
elif [ -x "$ROOT/target/release/uv-cache-slim" ]; then
  BIN="$ROOT/target/release/uv-cache-slim"
elif [ -x "$ROOT/target/x86_64-unknown-linux-musl/release/uv-cache-slim" ]; then
  BIN="$ROOT/target/x86_64-unknown-linux-musl/release/uv-cache-slim"
elif command -v cargo >/dev/null 2>&1; then
  cargo build --release --quiet --manifest-path "$ROOT/Cargo.toml"
  BIN="$ROOT/target/release/uv-cache-slim"
else
  echo "::error::no uv-cache-slim binary found — set UV_CACHE_SLIM_BIN or run 'cargo build --release'" >&2
  exit 1
fi

run() { $BIN "$@"; }

expect_exit() {
  local expected="$1"
  shift
  local status=0
  run "$@" >/dev/null 2>&1 || status=$?
  if [ "$status" -ne "$expected" ]; then
    echo "::error::expected exit $expected from '$*' but got $status" >&2
    exit 1
  fi
}

WORK="$(mktemp -d)"
WORK2="$(mktemp -d)"
trap 'rm -rf "$WORK" "$WORK2"' EXIT

# 1) scan reports: text, Markdown, JSON (read-only)
"$PY" "$ROOT/examples/build_demo_tree.py" "$WORK"
cd "$WORK"
run scan demo --now "$NOW" --format text --output "$OUT_DIR/scan.txt"
run scan demo --now "$NOW" --format markdown --output "$OUT_DIR/scan.md"
run scan demo --now "$NOW" --format json --output "$OUT_DIR/scan.json"

# 2) filters: only big, stale items
run scan demo --now "$NOW" --min-mb 5 --older-than-days 2 --format text --output "$OUT_DIR/scan_filtered.txt"

# 3) clean: dry-run plan (default) — nothing is deleted
run clean demo --now "$NOW" --format text --output "$OUT_DIR/clean_dryrun.txt"

# 4) artifact catalog
run rules > "$OUT_DIR/rules.txt"

# 5) exit-code checks
expect_exit 1 scan demo --now "$NOW" --fail-over-mb 100
expect_exit 0 scan demo --now "$NOW" --fail-over-mb 1024
expect_exit 2 scan demo/does-not-exist
expect_exit 2 scan demo --category nope
expect_exit 2 clean demo --max-depth 0

# 6) clean --apply on a fresh copy of the same tree
"$PY" "$ROOT/examples/build_demo_tree.py" "$WORK2"
cd "$WORK2"
run clean demo --now "$NOW" --apply --format text --output "$OUT_DIR/clean_apply.txt"
if [ -e demo/api/.venv ] || [ -e demo/.coverage ] || [ -e demo/web/node_modules ]; then
  echo "::error::--apply did not remove the expected artifacts" >&2
  exit 1
fi
expect_exit 0 scan demo --now "$NOW" --fail-over-mb 1

echo "examples regenerated in $OUT_DIR"
