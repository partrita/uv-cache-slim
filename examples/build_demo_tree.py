#!/usr/bin/env python3
"""Build a deterministic demo workspace for uv-cache-slim's examples.

Usage: python build_demo_tree.py <parent-dir>

Creates ``<parent-dir>/demo/`` containing three small fake projects (api, web, legacy)
with regenerable artifacts of fixed apparent sizes (sparse files, so the demo costs no
real disk) and fixed UTC modification times. Sizes and mtimes are fixed, so reports
rendered with ``--now 2026-12-30T04:00:00+09:00`` are byte-for-byte reproducible.
"""

from __future__ import annotations

import os
import sys
from datetime import datetime, timezone
from pathlib import Path

MIB = 1024 * 1024
KIB = 1024


def _ts(stamp: str) -> float:
    return datetime.strptime(stamp, "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=timezone.utc).timestamp()


# (relative path, apparent size in bytes, UTC mtime)
FILES: list[tuple[str, int, str]] = [
    # --- api: a Python project ---------------------------------------------------------
    ("api/pyproject.toml", 412, "2026-11-20T09:00:00Z"),
    ("api/app/__init__.py", 215, "2026-11-20T09:00:00Z"),
    ("api/app/main.py", 980, "2026-11-20T09:00:00Z"),
    ("api/app/__pycache__/main.cpython-312.pyc", 18 * KIB, "2026-10-12T08:15:00Z"),
    ("api/app/__pycache__/db.cpython-312.pyc", 22 * KIB, "2026-10-12T08:15:00Z"),
    ("api/app/__pycache__/utils.cpython-312.pyc", 8 * KIB, "2026-10-10T11:30:00Z"),
    ("api/.venv/pyvenv.cfg", 92, "2026-12-20T12:00:00Z"),
    ("api/.venv/bin/python3.12", 1 * MIB, "2026-12-20T12:00:00Z"),
    ("api/.venv/bin/pip", 2 * KIB, "2026-12-20T12:00:00Z"),
    ("api/.venv/bin/uv", 1536 * KIB, "2026-12-20T12:00:00Z"),
    ("api/.venv/lib/python3.12/site-packages/pkg_a/__init__.py", 4 * KIB, "2026-12-28T10:00:00Z"),
    ("api/.venv/lib/python3.12/site-packages/pkg_a/core.cpython-312.pyc", 256 * KIB, "2026-12-28T10:00:00Z"),
    ("api/.venv/lib/python3.12/site-packages/pkg_b/__init__.py", 8 * KIB, "2026-12-20T12:00:00Z"),
    ("api/.venv/lib/python3.12/site-packages/pkg_b/data.json", 1 * MIB, "2026-12-20T12:00:00Z"),
    ("api/.venv/lib/python3.12/site-packages/numpy/__init__.py", 16 * KIB, "2026-12-28T10:00:00Z"),
    ("api/.venv/lib/python3.12/site-packages/numpy/_core.cpython-312.pyc", 100 * MIB, "2026-12-28T10:00:00Z"),
    (
        "api/.venv/lib/python3.12/site-packages/pandas/_libs.cpython-312.pyc",
        120 * MIB,
        "2026-12-28T10:00:00Z",
    ),
    ("api/.pytest_cache/README.md", 316, "2026-12-18T15:00:00Z"),
    ("api/.pytest_cache/v/cache/nodeids", 12 * KIB, "2026-12-18T15:00:00Z"),
    ("api/.pytest_cache/v/cache/lastfailed", 96, "2026-11-05T09:00:00Z"),
    ("api/.ruff_cache/CACHEDIR.TAG", 43, "2026-12-15T09:00:00Z"),
    ("api/.ruff_cache/0.17.8/10093565472525385716", 3 * KIB, "2026-12-15T09:00:00Z"),
    ("api/.mypy_cache/CACHEDIR.TAG", 43, "2026-12-22T18:00:00Z"),
    ("api/.mypy_cache/3.12/foo.data.json", 1536 * KIB, "2026-12-22T18:00:00Z"),
    ("api/.mypy_cache/3.12/foo.meta.json", 4 * KIB, "2026-12-22T18:00:00Z"),
    ("api/dist/api-0.4.1-py3-none-any.whl", 1536 * KIB, "2026-12-05T14:30:00Z"),
    ("api/dist/api-0.4.1.tar.gz", 1258291, "2026-12-05T14:30:00Z"),
    ("api/build/lib/api/__init__.py", 512, "2026-12-05T14:25:00Z"),
    ("api/build/lib/api/config.py", 7 * KIB, "2026-12-05T14:25:00Z"),
    ("api/api.egg-info/PKG-INFO", 1 * KIB, "2026-11-20T09:05:00Z"),
    ("api/api.egg-info/SOURCES.txt", 2 * KIB, "2026-11-20T09:05:00Z"),
    ("api/api.egg-info/requires.txt", 131, "2026-11-20T09:05:00Z"),
    ("api/.coverage", 120 * KIB, "2026-12-18T15:00:00Z"),
    ("api/htmlcov/index.html", 128 * KIB, "2026-12-18T15:00:00Z"),
    ("api/htmlcov/style.css", 16 * KIB, "2026-12-18T15:00:00Z"),
    ("api/htmlcov/status.json", 4 * KIB, "2026-12-18T15:00:00Z"),
    # --- web: a Node project -----------------------------------------------------------
    ("web/package.json", 512, "2026-12-01T09:00:00Z"),
    ("web/src/index.tsx", 2 * KIB, "2026-12-01T09:00:00Z"),
    ("web/node_modules/react/index.js", 1536 * KIB, "2026-12-26T18:00:00Z"),
    ("web/node_modules/next/dist/server.js", 12 * MIB, "2026-12-26T18:00:00Z"),
    ("web/node_modules/typescript/lib/tsc.js", 20 * MIB, "2026-12-26T18:00:00Z"),
    ("web/node_modules/eslint/lib/api.js", 10 * MIB, "2026-12-26T18:00:00Z"),
    ("web/node_modules/lodash/lodash.min.js", 1536 * KIB, "2026-12-26T18:00:00Z"),
    ("web/.next/BUILD_ID", 21, "2026-12-24T16:00:00Z"),
    ("web/.next/cache/webpack/0.pack", 8 * MIB, "2026-12-24T16:00:00Z"),
    ("web/.next/server/pages/index.html", 64 * KIB, "2026-12-24T16:00:00Z"),
    ("web/.next/static/chunks/main.js", 1 * MIB, "2026-12-24T16:00:00Z"),
    # --- legacy: an old Python project -------------------------------------------------
    ("legacy/requirements.txt", 128, "2026-07-01T08:00:00Z"),
    ("legacy/.tox/py38/lib/site-packages/oldpkg/__init__.py", 2 * KIB, "2026-07-15T10:00:00Z"),
    ("legacy/.tox/py38/lib/site-packages/oldpkg/data.bin", 40 * MIB, "2026-07-15T10:00:00Z"),
    ("legacy/.tox/py39/lib/site-packages/oldpkg/data.bin", 40 * MIB, "2026-07-15T10:00:00Z"),
    ("legacy/venv/lib/python3.8/site-packages/requests/__init__.py", 4 * KIB, "2026-08-02T09:00:00Z"),
    ("legacy/venv/lib/python3.8/site-packages/requests/api.py", 128 * KIB, "2026-08-02T09:00:00Z"),
    # --- artifact directly under the scan root (project "(root)") ----------------------
    (".pytest_cache/README.md", 316, "2026-12-29T12:00:00Z"),
]

# Directory mtimes (applied deepest-first after all files exist).  ``demo`` itself is
# the scan root and is not measured.
DIR_MTIMES: dict[str, str] = {
    "api/app/__pycache__": "2026-10-12T08:15:00Z",
    "api/app": "2026-11-20T09:00:00Z",
    "api/.venv/bin": "2026-12-28T10:00:00Z",
    "api/.venv/lib/python3.12/site-packages/pkg_a": "2026-12-28T10:00:00Z",
    "api/.venv/lib/python3.12/site-packages/pkg_b": "2026-12-20T12:00:00Z",
    "api/.venv/lib/python3.12/site-packages/numpy": "2026-12-28T10:00:00Z",
    "api/.venv/lib/python3.12/site-packages/pandas": "2026-12-28T10:00:00Z",
    "api/.venv/lib/python3.12/site-packages": "2026-12-28T10:00:00Z",
    "api/.venv/lib/python3.12": "2026-12-28T10:00:00Z",
    "api/.venv/lib": "2026-12-28T10:00:00Z",
    "api/.venv": "2026-12-28T10:00:00Z",
    "api/.pytest_cache/v/cache": "2026-12-18T15:00:00Z",
    "api/.pytest_cache/v": "2026-12-18T15:00:00Z",
    "api/.pytest_cache": "2026-12-18T15:00:00Z",
    "api/.ruff_cache/0.17.8": "2026-12-15T09:00:00Z",
    "api/.ruff_cache": "2026-12-15T09:00:00Z",
    "api/.mypy_cache/3.12": "2026-12-22T18:00:00Z",
    "api/.mypy_cache": "2026-12-22T18:00:00Z",
    "api/dist": "2026-12-05T14:30:00Z",
    "api/build/lib/api": "2026-12-05T14:25:00Z",
    "api/build/lib": "2026-12-05T14:25:00Z",
    "api/build": "2026-12-05T14:25:00Z",
    "api/api.egg-info": "2026-11-20T09:05:00Z",
    "api/htmlcov": "2026-12-18T15:00:00Z",
    "api": "2026-12-28T10:00:00Z",
    "web/node_modules/react": "2026-12-26T18:00:00Z",
    "web/node_modules/next/dist": "2026-12-26T18:00:00Z",
    "web/node_modules/next": "2026-12-26T18:00:00Z",
    "web/node_modules/typescript/lib": "2026-12-26T18:00:00Z",
    "web/node_modules/typescript": "2026-12-26T18:00:00Z",
    "web/node_modules/eslint/lib": "2026-12-26T18:00:00Z",
    "web/node_modules/eslint": "2026-12-26T18:00:00Z",
    "web/node_modules/lodash": "2026-12-26T18:00:00Z",
    "web/node_modules": "2026-12-26T18:00:00Z",
    "web/.next/cache/webpack": "2026-12-24T16:00:00Z",
    "web/.next/cache": "2026-12-24T16:00:00Z",
    "web/.next/server/pages": "2026-12-24T16:00:00Z",
    "web/.next/server": "2026-12-24T16:00:00Z",
    "web/.next/static/chunks": "2026-12-24T16:00:00Z",
    "web/.next/static": "2026-12-24T16:00:00Z",
    "web/.next": "2026-12-24T16:00:00Z",
    "web": "2026-12-26T18:00:00Z",
    "legacy/.tox/py38/lib/site-packages/oldpkg": "2026-07-15T10:00:00Z",
    "legacy/.tox/py38/lib/site-packages": "2026-07-15T10:00:00Z",
    "legacy/.tox/py38/lib": "2026-07-15T10:00:00Z",
    "legacy/.tox/py38": "2026-07-15T10:00:00Z",
    "legacy/.tox/py39/lib/site-packages/oldpkg": "2026-07-15T10:00:00Z",
    "legacy/.tox/py39/lib/site-packages": "2026-07-15T10:00:00Z",
    "legacy/.tox/py39/lib": "2026-07-15T10:00:00Z",
    "legacy/.tox/py39": "2026-07-15T10:00:00Z",
    "legacy/.tox": "2026-07-15T10:00:00Z",
    "legacy/venv/lib/python3.8/site-packages/requests": "2026-08-02T09:00:00Z",
    "legacy/venv/lib/python3.8/site-packages": "2026-08-02T09:00:00Z",
    "legacy/venv/lib/python3.8": "2026-08-02T09:00:00Z",
    "legacy/venv/lib": "2026-08-02T09:00:00Z",
    "legacy/venv": "2026-08-02T09:00:00Z",
    "legacy": "2026-08-02T09:00:00Z",
    ".pytest_cache": "2026-12-29T12:00:00Z",
}


def build(parent: str | os.PathLike[str]) -> Path:
    """Create ``<parent>/demo`` and return its path."""
    demo = Path(parent) / "demo"
    demo.mkdir(parents=True, exist_ok=True)
    for rel, size, stamp in FILES:
        target = demo / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("wb") as fh:
            if size > 0:
                fh.seek(size - 1)
                fh.write(b"\0")
        ts = _ts(stamp)
        os.utime(target, (ts, ts))
    for rel in sorted(DIR_MTIMES, key=lambda p: p.count("/"), reverse=True):
        target = demo / rel
        target.mkdir(parents=True, exist_ok=True)
        ts = _ts(DIR_MTIMES[rel])
        os.utime(target, (ts, ts))
    return demo


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: build_demo_tree.py <parent-dir>", file=sys.stderr)
        return 2
    build(argv[1])
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
