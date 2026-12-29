# uv-cache-slim scan report

**Root:** `demo` · **Scanned:** 2026-12-30T04:00:00+09:00 · read-only
**Filters:** none

> **Estimated reclaimable: 362.5 MB** — 15 item(s) · safe 4.5 MB (10) · caution 358.0 MB (5)

Largest item: `api/.venv` (223.8 MB)

## By category

| Category | Items | Size |
|---|---:|---:|
| python-env | 3 | 303.9 MB |
| node | 1 | 45.0 MB |
| node-build | 1 | 9.1 MB |
| build | 3 | 2.7 MB |
| python-cache | 5 | 1.6 MB |
| coverage | 2 | 268.0 KB |

## By project

| Project | Items | Size |
|---|---:|---:|
| api | 10 | 228.3 MB |
| legacy | 2 | 80.1 MB |
| web | 2 | 54.1 MB |
| (root) | 1 | 316 B |

## Items

| Size | Modified | Stale | Safety | Category | Path | Recreate |
|---:|---|---:|---|---|---|---|
| 223.8 MB | 2026-12-28 | 1d | caution | python-env | `api/.venv` | uv sync  (or: python -m venv .venv && pip install -r requirements.txt) |
| 80.0 MB | 2026-07-15 | 167d | caution | python-env | `legacy/.tox` | tox --recreate |
| 45.0 MB | 2026-12-26 | 3d | caution | node | `web/node_modules` | npm ci  (or: pnpm install / yarn install) |
| 9.1 MB | 2026-12-24 | 5d | caution | node-build | `web/.next` | npm run build |
| 2.7 MB | 2026-12-05 | 24d | safe | build | `api/dist` | python -m build  /  uv build |
| 1.5 MB | 2026-12-22 | 7d | safe | python-cache | `api/.mypy_cache` | recreated automatically by mypy |
| 148.0 KB | 2026-12-18 | 11d | safe | coverage | `api/htmlcov` | pytest --cov |
| 132.0 KB | 2026-08-02 | 149d | caution | python-env | `legacy/venv` | python -m venv venv && pip install -r requirements.txt |
| 120.0 KB | 2026-12-18 | 11d | safe | coverage | `api/.coverage` | pytest --cov |
| 48.0 KB | 2026-10-12 | 78d | safe | python-cache | `api/app/__pycache__` | recreated automatically on next import |
| 12.4 KB | 2026-12-18 | 11d | safe | python-cache | `api/.pytest_cache` | recreated automatically by pytest |
| 7.5 KB | 2026-12-05 | 24d | safe | build | `api/build` | python -m build  /  uv build |
| 3.1 KB | 2026-11-20 | 39d | safe | build | `api/api.egg-info` | pip install -e .  (or: uv sync) |
| 3.0 KB | 2026-12-15 | 14d | safe | python-cache | `api/.ruff_cache` | recreated automatically by ruff |
| 316 B | 2026-12-29 | 0d | safe | python-cache | `.pytest_cache` | recreated automatically by pytest |
