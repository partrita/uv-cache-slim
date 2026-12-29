# Changelog

All notable changes to this project are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and this project adheres to [Semantic Versioning](https://semver.org/).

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
