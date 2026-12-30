# uv-cache-slim

[![CI](https://github.com/partrita/uv-cache-slim/actions/workflows/ci.yml/badge.svg)](https://github.com/partrita/uv-cache-slim/actions/workflows/ci.yml)
[![GitHub release](https://img.shields.io/github/v/release/partrita/uv-cache-slim?color=blue)](https://github.com/partrita/uv-cache-slim/releases)
[![Rust 1.80+](https://img.shields.io/badge/rust-1.80%2B-orange.svg?logo=rust&logoColor=white)](Cargo.toml)
[![pure Rust](https://img.shields.io/badge/pure%20Rust-single%20binary-brightgreen.svg)](Cargo.toml)
[![License: MIT](https://img.shields.io/badge/license-MIT-yellow.svg)](LICENSE)

**Three gigabytes of `node_modules`, `.venv` and `__pycache__` are hiding in your projects folder —
and you are not sure which ones you still need.**

`uv-cache-slim` **v0.2.0 — a pure Rust rewrite (single static binary)** — walks a directory tree
**offline and read-only by default**, finds regenerable cache/build artifacts, and shows how much disk space you could get back — by **category**, by
**project**, and by **artifact** — with apparent size, last-modified date, stale days and a
`safe` / `caution` rating. `clean` only prints a deletion plan (`rm -rf` commands plus a recreate
hint and the `uv cache clean` hint) unless you pass `--apply`, which deletes only paths proven to
sit inside the scan root and never follows symlinks.

<sub>v0.2.0 is a pure Rust rewrite of the v0.1.0 Python CLI (the Python baseline is preserved at git tag `v0.1.0`).
The Rust crate has **zero dependencies** — no C compiler, no Python runtime, no libc (the release asset is a
~0.66 MB statically linked x86_64 Linux musl binary). Everything is processed offline; nothing is uploaded anywhere.</sub>

## What it finds

| Pattern | Category | Safety | Recreate with |
|---|---|---|---|
| `.venv`, `venv`, `.tox` | `python-env` | caution | `uv sync` / `python -m venv` / `tox --recreate` |
| `__pycache__`, `.pytest_cache`, `.ruff_cache`, `.mypy_cache` | `python-cache` | safe | recreated automatically |
| `dist`, `build`, `*.egg-info` | `build` | safe | `python -m build` / `uv build` / `pip install -e .` |
| `node_modules` | `node` | caution | `npm ci` / `pnpm install` / `yarn install` |
| `.next` | `node-build` | caution | `npm run build` |
| `htmlcov`, `.coverage` (file) | `coverage` | safe | `pytest --cov` |

- **safe** = recreated automatically at little cost (caches, build output, coverage reports).
- **caution** = needs a dependency install or rebuild (venvs, `node_modules`, `.next`).
- Matching is **by name** anywhere in the tree (case-sensitive, shell-style glob for `*.egg-info`).
  The scan **never descends into a matched artifact**, so nested `node_modules`/`.venv` inside one
  are not counted twice.
- **Sizes are apparent sizes** (the sum of `st_size`, like `du --apparent-size`), never disk blocks.
  **Symlinks are never followed and never counted** — neither when walking nor when measuring an
  artifact.
- `last modified` = the newest mtime of any file or directory inside the artifact; `stale days`
  = whole days between that mtime and now (future mtimes clamp to `0`). `--now ISO8601` overrides
  "now" so reports are reproducible.
- All filters are applied **before** totals are computed, so the summary always describes exactly
  the items listed.

## Install

**Prebuilt static binary (Linux x86_64, musl — no libc, no Python):** download the
`uv-cache-slim-x86_64-unknown-linux-musl` asset from the
[v0.2.0 release](https://github.com/partrita/uv-cache-slim/releases/tag/v0.2.0), `chmod +x` it and run it:

```bash
curl -LO https://github.com/partrita/uv-cache-slim/releases/download/v0.2.0/uv-cache-slim-x86_64-unknown-linux-musl
chmod +x uv-cache-slim-x86_64-unknown-linux-musl
mv uv-cache-slim-x86_64-unknown-linux-musl ~/.local/bin/uv-cache-slim
uv-cache-slim scan .
```

**From source** (Rust 1.80+):

```bash
git clone https://github.com/partrita/uv-cache-slim && cd uv-cache-slim
cargo build --release            # target/release/uv-cache-slim
# or a fully static musl build:
rustup target add x86_64-unknown-linux-musl
cargo build --release --target x86_64-unknown-linux-musl
```

## Quick start

```bash
uv-cache-slim [scan] [PATH] [--min-mb N] [--older-than-days N] [--category CAT]... [--max-depth N]
                          [--exclude GLOB]... [--now ISO8601] [--fail-over-mb N]
                          [--format text|json|markdown] [--output FILE]
uv-cache-slim clean [PATH] [same filters] [--apply] [--format text|json|markdown] [--output FILE]
uv-cache-slim rules [--format text|json]
uv-cache-slim version
```

`scan` is the **default subcommand**: `uv-cache-slim .` and `uv-cache-slim --format json .` are
shorthand for `uv-cache-slim scan ...`. With no arguments it scans the current directory.

```bash
# 1) What is taking space here? (read-only report)
uv-cache-slim scan ~/work

# 2) Only big, stale items — candidates for a cleanup
uv-cache-slim scan ~/work --min-mb 50 --older-than-days 30

# 3) Only one kind of artifact, skipping a vendored folder
uv-cache-slim scan ~/work --category node --category python-env --exclude legacy

# 4) Review the deletion plan (dry-run — nothing is deleted)
uv-cache-slim clean ~/work
uv-cache-slim clean ~/work --min-mb 50 --older-than-days 30

# 5) Actually delete the selected artifacts (guarded; paths inside PATH only, symlinks never followed)
uv-cache-slim clean ~/work --min-mb 50 --older-than-days 30 --apply

# 6) CI / shared machine gate: fail when reclaimable space exceeds 1 GiB, write Markdown + JSON
uv-cache-slim scan ~/work --fail-over-mb 1024 --format markdown --output cache-report.md
uv-cache-slim scan ~/work --format json --output cache-report.json
```

- `--min-mb N` keeps items of at least `N` MiB (inclusive; `0` keeps everything, default `0`).
- `--older-than-days N` keeps items whose `stale days` is at least `N` (inclusive).
- `--category` accepts a category name, repeatable or comma-separated
  (`python-env`, `python-cache`, `build`, `node`, `node-build`, `coverage`).
- `--max-depth N` limits the search depth: `PATH/.venv` is depth `1`, `PATH/api/.venv` is depth `2`.
- `--exclude GLOB` is matched against the root-relative POSIX path **and** the entry name;
  an excluded directory is pruned entirely. Repeatable.
- `--format` defaults to `text`, or is inferred from `--output` (`.json` → JSON,
  `.md`/`.markdown` → Markdown). An explicit `--format` wins over inference.

### Exit codes

| Code | Meaning |
|---:|---|
| `0` | Success (report printed/written) |
| `1` | `--fail-over-mb N` and the selected total exceeds `N` MiB (the report is still emitted) |
| `2` | Invalid input: missing/non-directory path, bad option value, unknown category, unwritable `--output`, or a `clean --apply` item that failed to delete |

### `clean` safety

- **Dry-run is the default.** Without `--apply`, `clean` never touches the filesystem; it prints
  one `rm -rf -- <path>` command per selected artifact with the recreate hint as a trailing shell
  comment, plus the note that uv's shared download cache can be emptied with `uv cache clean`.
- With `--apply`, every target is checked before deletion:
  1. the artifact path is relative, has no `..`, and is not `.`;
  2. the target itself is **not a symlink**;
  3. the target's **resolved** path (following any symlinked parent) is strictly inside the
     resolved scan root — a symlinked parent that points outside is refused;
  4. directories are removed with `shutil.rmtree`, which unlinks symlinks inside them and never
     follows them, so a symlink inside `node_modules` pointing at your home directory just
     disappears with the folder.
- A failed deletion is reported as `FAILED` and makes the command exit `2` (other items are still
  processed). Note that `rmtree` may have emptied a directory before failing to unlink it from a
  read-only parent.
- `--fail-over-mb` also works on `clean` (checked against the selected total).

## Example output (from the bundled demo)

`examples/build_demo_tree.py` builds a deterministic fake workspace (three projects: `api`, `web`,
`legacy`, plus a root-level `.pytest_cache`; sparse files with fixed apparent sizes and fixed UTC
mtimes). `examples/run_demo.sh` runs the Rust CLI with `--now 2026-12-30T04:00:00+09:00` and regenerates
every committed output byte-for-byte; CI verifies `git diff --exit-code -- examples/`.

```text
$ uv-cache-slim scan demo --now 2026-12-30T04:00:00+09:00
uv-cache-slim 0.2.0 — scan report (read-only)
Root    : demo
Scanned : 2026-12-30T04:00:00+09:00
Filters : none

Summary
  Items                  : 15
  Estimated reclaimable  : 362.5 MB
    safe (auto-recreated): 4.5 MB (10 items)
    caution (rebuild)    : 358.0 MB (5 items)
  Largest                : api/.venv (223.8 MB)

By category
  CATEGORY        ITEMS       SIZE
  python-env    3 items   303.9 MB
  node          1 items    45.0 MB
  node-build    1 items     9.1 MB
  build         3 items     2.7 MB
  python-cache  5 items     1.6 MB
  coverage      2 items   268.0 KB

By project
  PROJECT     ITEMS       SIZE
  api      10 items   228.3 MB
  legacy    2 items    80.1 MB
  web       2 items    54.1 MB
  (root)    1 items      316 B

Items
  SIZE      MODIFIED    STALE  SAFETY   CATEGORY      PATH
  223.8 MB  2026-12-28  1d     caution  python-env    api/.venv
  80.0 MB   2026-07-15  167d   caution  python-env    legacy/.tox
  45.0 MB   2026-12-26  3d     caution  node          web/node_modules
  9.1 MB    2026-12-24  5d     caution  node-build    web/.next
  2.7 MB    2026-12-05  24d    safe     build         api/dist
  1.5 MB    2026-12-22  7d     safe     python-cache  api/.mypy_cache
  148.0 KB  2026-12-18  11d    safe     coverage      api/htmlcov
  132.0 KB  2026-08-02  149d   caution  python-env    legacy/venv
  120.0 KB  2026-12-18  11d    safe     coverage      api/.coverage
  48.0 KB   2026-10-12  78d    safe     python-cache  api/app/__pycache__
  12.4 KB   2026-12-18  11d    safe     python-cache  api/.pytest_cache
  7.5 KB    2026-12-05  24d    safe     build         api/build
  3.1 KB    2026-11-20  39d    safe     build         api/api.egg-info
  3.0 KB    2026-12-15  14d    safe     python-cache  api/.ruff_cache
  316 B     2026-12-29  0d     safe     python-cache  .pytest_cache
```

Filtered — only items ≥ 5 MiB and at least 2 days stale (`examples/scan_filtered.txt`):

```text
$ uv-cache-slim scan demo --now 2026-12-30T04:00:00+09:00 --min-mb 5 --older-than-days 2
...
Filters : min_mb=5 older_than_days=2

Summary
  Items                  : 3
  Estimated reclaimable  : 134.1 MB
    safe (auto-recreated): 0 B (0 items)
    caution (rebuild)    : 134.1 MB (3 items)
  Largest                : legacy/.tox (80.0 MB)
...
  80.0 MB  2026-07-15  167d   caution  python-env  legacy/.tox
  45.0 MB  2026-12-26  3d     caution  node        web/node_modules
  9.1 MB   2026-12-24  5d     caution  node-build  web/.next
```

Clean — dry-run plan by default (`examples/clean_dryrun.txt`):

```text
$ uv-cache-slim clean demo --now 2026-12-30T04:00:00+09:00
uv-cache-slim 0.2.0 — clean plan (DRY RUN — nothing deleted)
Root    : demo
Scanned : 2026-12-30T04:00:00+09:00
Filters : none
Selected: 15 item(s) · 362.5 MB reclaimable (safe 4.5 MB, caution 358.0 MB)

Commands (review before running)
  rm -rf -- demo/api/.venv  # recreate: uv sync  (or: python -m venv .venv && pip install -r requirements.txt)
  rm -rf -- demo/legacy/.tox  # recreate: tox --recreate
  rm -rf -- demo/web/node_modules  # recreate: npm ci  (or: pnpm install / yarn install)
  ... (one command per selected item) ...

Notes
  - Recreate hints follow each command as a shell comment.
  - To also clear uv's shared package cache (outside this scan root): uv cache clean

Nothing was deleted. Re-run with --apply to remove these paths.
```

Clean — after `--apply` on a fresh copy of the same tree (`examples/clean_apply.txt`):

```text
$ uv-cache-slim clean demo --now 2026-12-30T04:00:00+09:00 --apply
uv-cache-slim 0.2.0 — clean report (APPLIED)
Root    : demo
Scanned : 2026-12-30T04:00:00+09:00
Filters : none
Applied : 15 removed, 0 failed · 362.5 MB freed

  REMOVED   223.8 MB  api/.venv  — recreate: uv sync  (or: python -m venv .venv && pip install -r requirements.txt)
  REMOVED    80.0 MB  legacy/.tox  — recreate: tox --recreate
  ...
  REMOVED      316 B  .pytest_cache  — recreate: recreated automatically by pytest
```

More committed outputs: `examples/scan.md` (GitHub Step Summary-ready Markdown tables),
`examples/scan.json` (machine-readable: `summary`, `by_category[]`, `by_project[]`, `items[]`
with `bytes` + human `size`, `last_modified`, `stale_days`, `recreate`, `filters`, `errors`),
`examples/rules.txt` (artifact catalog).

## In CI (GitHub Actions)

```yaml
- name: Cache-size gate + report
  run: |
    curl -Ls https://github.com/partrita/uv-cache-slim/releases/download/v0.2.0/uv-cache-slim-x86_64-unknown-linux-musl \
      -o /usr/local/bin/uv-cache-slim && chmod +x /usr/local/bin/uv-cache-slim
    uv-cache-slim scan . --fail-over-mb 1024 --format markdown --output cache-report.md
    cat cache-report.md >> "$GITHUB_STEP_SUMMARY"
```

The step exits `1` when reclaimable artifacts exceed the threshold, while still writing the
report. `examples/scan.json` is ready for dashboards or trend tracking.

### Enabling the bundled CI workflow

GitHub Actions workflows cannot be pushed with the Pickle GitHub App token (no `workflows`
permission), so the workflow lives at [`ci/ci.yml`](ci/ci.yml). To enable it, either:

1. **GitHub web UI** — *Add file → Create new file*, path `.github/workflows/ci.yml`, paste the
   contents of `ci/ci.yml`, commit on `main`; or
2. **A token with `workflow` scope**:

```bash
mkdir -p .github/workflows
cp ci/ci.yml .github/workflows/ci.yml
git add .github/workflows/ci.yml
git commit -m "ci: enable GitHub Actions workflow"
git push
```

## Design notes & limitations

- **Read-only by default.** `scan` and dry-run `clean` never write to the tree. Only
  `clean --apply` deletes, and only after the root-containment + symlink checks above.
- **Name-based catalog.** Any directory called `build` or `dist` matches, even if it holds
  hand-written source; review the dry-run plan (or use `--exclude`/`--category`) before `--apply`.
  Git-ignored state is not consulted, and other tools' caches (`.cargo`, `.gradle`, `.cache`,
  `target`, `coverage.xml`, `*.tsbuildinfo`) are not in the catalog.
- **Apparent size, not disk usage.** Sparse files report their logical size; hard links are
  counted once per path; filesystem block overhead and compression are not measured.
- **Symlinks are invisible** to the scan: a symlinked `node_modules` or project directory is
  skipped (and reported as `skipped N symlink(s)` in the warnings/JSON), so it cannot be selected
  for deletion.
- Unreadable subdirectories are recorded under `Warnings` / `errors` and the scan continues.
- `uv cache clean` clears uv's shared global package cache, which is outside any scan root —
  the tool only prints that hint; it never runs it.
- **Rust rewrite notes (v0.2.0)**: a zero-dependency Rust crate. The walker uses `DirEntry::file_type`
  (readdir `d_type`, no extra `lstat`), Python `fnmatchcase`-compatible glob matching is implemented
  in-crate with pre-compiled patterns, ISO-8601 `--now` parsing / fixed-offset formatting mirrors
  `datetime.fromisoformat` / `isoformat(timespec="seconds")`, and JSON reports are written with a
  Python-compatible serializer (insertion order, `:`/`, ` default separators, 2-space indent).
  A 81-case Python-v0.1.0-vs-Rust-v0.2.0 parity harness produces byte-identical stdout, stderr,
  exit codes and resulting file trees (only the embedded version string was normalised to `0.1.0`).
  Only long options must be spelled out (argparse's unambiguous-prefix abbreviation is not supported).

## Benchmarks — Python v0.1.0 vs Rust v0.2.0

Warm median of 3 runs, byte-identical output verified on every run (stdout and exit code; only the
embedded version string is normalised). Synthetic deterministic project tree (seed 20261230): 140
projects with deep nesting — 10,713 files, 5,127 directories, 1,613 artifacts (`.venv`, `__pycache__`,
`.pytest_cache`/`.ruff_cache`/`.mypy_cache`, `dist`, `build`, `*.egg-info`, `htmlcov`, `.coverage`,
`node_modules`, `.next`, `.tox`), 649 MB apparent size. The workload is dominated by filesystem
metadata syscalls, so the speed-up is modest. Scripts and raw results live in
`work/rust-migration/benchmarks/` of the workspace that built this release.

| Workload | Python v0.1.0 | Rust v0.2.0 | Speed-up |
|---|---:|---:|---:|
| `scan` bench_tree, text (134 KB output) | 0.101 s | 0.052 s | **1.9×** |
| `scan` bench_tree, JSON (588 KB output) | 0.106 s | 0.054 s | **2.0×** |
| `scan` bench_tree, Markdown (192 KB output) | 0.099 s | 0.051 s | **2.0×** |
| `scan` bench_tree `--min-mb 1 --older-than-days 7`, JSON | 0.090 s | 0.054 s | **1.7×** |
| `scan` bench_tree `--category python-cache --category build --exclude '*/vendor'` | 0.080 s | 0.038 s | **2.1×** |
| `scan` bench_tree `--max-depth 4`, JSON | 0.090 s | 0.042 s | **2.1×** |
| `clean` bench_tree (dry-run, text) | 0.094 s | 0.053 s | **1.8×** |
| `clean` bench_tree (dry-run, JSON, 737 KB output) | 0.111 s | 0.055 s | **2.0×** |

## Roadmap

- [ ] `--sort` option (`size`, `stale`, `path`) and `--top N` for reports
- [ ] Config file (`.uv-cache-slim.toml`) for per-repo excludes and extra artifact patterns
- [ ] `--json` diff mode against a previous report to track cache growth over time
- [ ] Optional `--follow-symlinks-report` that lists (but never deletes) symlinked artifacts
- [ ] Windows path/junction checks in the deletion guard

## Development

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test                  # 115 tests (unit + CLI + bundled demo)
bash examples/run_demo.sh   # regenerate examples/ (then `git diff --exit-code -- examples/`)
cargo build --release       # target/release/uv-cache-slim
```

## License

MIT © 2026 Taeyoon Kim — see [LICENSE](LICENSE).
