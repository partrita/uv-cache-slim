# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-30

### Changed

- **Rewritten in pure Rust** — the CLI is now a single statically linked binary (x86_64 Linux musl,
  660,120 B / 0.66 MB, stripped) with **zero dependencies**, no Python runtime, no libc and no C
  compiler needed. The v0.1.0 Python implementation remains in git history at tag `v0.1.0`.
- CLI parity preserved 1:1: every command and flag (`scan`, `clean`, `rules`, `version`, the default
  `scan` subcommand, `--min-mb`, `--older-than-days`, `--category`, `--max-depth`, `--exclude`,
  `--now`, `--fail-over-mb`, `--apply`, `--format`, `--output`, `--version`, `--help`), the
  text/Markdown/JSON report formats, help/usage/error messages and exit codes (`0`/`1`/`2`) are
  byte-identical to v0.1.0 output (only the embedded version string changed to `0.2.0`) — verified
  by an 81-case Python-vs-Rust parity harness: 81/81 identical stdout, stderr, exit codes and
  resulting file trees after `clean --apply`.
- Scan engine: the same 14-rule artifact catalog, apparent-size measurement, symlink handling
  (never followed or counted, `skipped N symlink(s)` warning), filters applied before totals,
  category/project totals and `(root)` project grouping. The directory walker uses
  `DirEntry::file_type` (readdir `d_type`, no extra `lstat`) and pre-compiled
  Python-`fnmatchcase`-compatible glob patterns for the catalog and `--exclude`.
- In-crate replacements: ISO-8601 `--now` parsing and fixed-offset `isoformat(timespec="seconds")` /
  UTC `%Y-%m-%dT%H:%M:%SZ` formatting (no chrono), Python-compatible JSON serializer (insertion
  order, 2-space indent, float `1.0`, non-ASCII preserved), Python `:g` formatting and
  `PurePosixPath` suffix inference.
- Clean guards unchanged: dry-run by default; `--apply` refuses symlinks, `..`/absolute/root targets
  and paths whose resolved location escapes the scan root; `shutil.rmtree`-style removal never
  follows symlinks inside removed directories; failed deletions are reported as `FAILED` and exit `2`.
- Crate layout: `Cargo.toml`, `src/lib.rs` + `lib`/`main`, `tests/` (Rust integration tests replace
  the pytest suite), obsolete Python packaging (`pyproject.toml`, `src/uv_cache_slim/`, pytest tests,
  wheel/sdist) removed.
- `examples/run_demo.sh` now runs the Rust binary (`UV_CACHE_SLIM_BIN` or `target/.../uv-cache-slim`;
  `examples/build_demo_tree.py` still builds the deterministic demo tree) and all committed
  `examples/` outputs were regenerated for `0.2.0` (content otherwise unchanged).
- `ci/ci.yml` rewritten for Rust CI: `cargo fmt --check`, `cargo clippy --all-targets -D warnings`,
  `cargo test --locked`, release build, demo-reproducibility diff, CLI exit-code smoke tests, and a
  static `x86_64-unknown-linux-musl` build job that uploads the binary as an artifact.

### Added

- **Benchmarks (Python v0.1.0 → Rust v0.2.0, warm median of 3 runs, byte-identical output):**
  synthetic tree with 140 projects (10,713 files, 5,127 directories, 1,613 artifacts, 649 MB
  apparent size); the workload is dominated by filesystem metadata syscalls.
  - `scan` (text, 134 KB output): **0.101 s → 0.052 s (1.9×)**
  - `scan` (JSON, 588 KB output): **0.106 s → 0.054 s (2.0×)**
  - `scan` (Markdown, 192 KB output): **0.099 s → 0.051 s (2.0×)**
  - `scan --min-mb 1 --older-than-days 7 --format json`: **0.090 s → 0.054 s (1.7×)**
  - `scan --category python-cache --category build --exclude '*/vendor'`: **0.080 s → 0.038 s (2.1×)**
  - `scan --max-depth 4 --format json`: **0.090 s → 0.042 s (2.1×)**
  - `clean` (dry-run, text): **0.094 s → 0.053 s (1.8×)**
  - `clean` (dry-run, JSON): **0.111 s → 0.055 s (2.0×)**
- 115 Rust tests (93 unit: rules/catalog, glob matching, ISO time parsing/formatting, scan, clean
  guards, renderers, JSON, CLI argument parsing; 15 CLI end-to-end tests; 7 bundled
  demo/examples tests) covering every rule, filter, symlink/unreadable-directory handling, clean
  guards, all report renderers, CLI exit codes and byte-for-byte reproduction of the committed demo
  outputs.
- Prebuilt static binary asset attached to the GitHub Release:
  `uv-cache-slim-x86_64-unknown-linux-musl`.

### Removed

- `pyproject.toml`, `src/uv_cache_slim/` (Python package), `tests/*.py` (pytest suite) and the Python
  wheel/sdist build artifacts — the Python v0.1.0 baseline lives at tag `v0.1.0`.

## [0.1.0] - 2026-12-30

### Added

- `uv-cache-slim scan [PATH]` (default subcommand; no arguments scans `.`) — walks a directory tree
  without following symlinks and reports regenerable artifacts from a 14-rule catalog
  (`.venv`, `venv`, `.tox`, `__pycache__`, `.pytest_cache`, `.ruff_cache`, `.mypy_cache`, `build`,
  `dist`, `*.egg-info`, `node_modules`, `.next`, `htmlcov`, `.coverage` file) with apparent size,
  file count, last-modified UTC timestamp, stale days and a `safe`/`caution` rating.
  Totals by category, by project (top-level directory under `PATH`, or `(root)`) and per item,
  plus an estimated reclaimable size and the largest item.
- Filters (applied before totals): `--min-mb N`, `--older-than-days N`, `--category CAT`
  (repeatable or comma-separated), `--max-depth N`, `--exclude GLOB` (repeatable;
  matches root-relative path or entry name, prunes directories), `--now ISO8601` for reproducible
  stale-day calculations.
- `--format text|json|markdown` and `--output FILE` (format inferred from `.json` / `.md`).
- `--fail-over-mb N`: exit `1` when the selected total exceeds `N` MiB (report still emitted).
- `uv-cache-slim clean [PATH]` — dry-run by default: prints one `rm -rf -- <path>` command per
  selected item with a recreate hint, plus the `uv cache clean` hint. `--apply` deletes after
  guards: relative path without `..`, target not a symlink, resolved target strictly inside the
  resolved scan root (symlinked parents that escape are refused), `shutil.rmtree` never follows
  symlinks inside removed directories. Failed deletions are reported and exit `2`.
- `uv-cache-slim rules [--format text|json]` — artifact catalog with category, safety, kind,
  description and recreate hint.
- `uv-cache-slim version`, `--version`, `python -m uv_cache_slim`.
- Deterministic demo (`examples/build_demo_tree.py` + `examples/run_demo.sh`) and committed
  outputs: `scan.txt`, `scan.md`, `scan.json`, `scan_filtered.txt`, `clean_dryrun.txt`,
  `clean_apply.txt`, `rules.txt`.
- Exit codes: `0` OK, `1` over `--fail-over-mb`, `2` invalid input/path or failed deletion.
- Test suite: 116 pytest tests (rules, scanning, filtering, symlink safety, clean guards,
  renderers, CLI exit codes) and `ruff` lint clean.
