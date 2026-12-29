"""Shared test helpers."""

from __future__ import annotations

import os
from datetime import datetime, timedelta, timezone
from pathlib import Path

NOW = datetime(2026, 12, 30, 4, 0, tzinfo=timezone(timedelta(hours=9)))  # = 2026-12-29T19:00:00Z


def make_file(root: Path, rel: str, size: int = 0, *, days_ago: float | None = None) -> Path:
    """Create a (sparse) file of ``size`` apparent bytes, optionally back-dated relative to NOW."""
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("wb") as fh:
        if size > 0:
            fh.seek(size - 1)
            fh.write(b"\0")
    if days_ago is not None:
        ts = NOW.timestamp() - days_ago * 86400
        os.utime(path, (ts, ts))
    return path


def sync_dir_mtimes(root: Path) -> None:
    """Set every directory's mtime to the newest mtime of its direct children (bottom-up).

    os.scandir-based scanning counts directory mtimes too, so this keeps fixture trees deterministic.
    """
    for dirpath, dirnames, filenames in os.walk(root, topdown=False):
        directory = Path(dirpath)
        children = [*filenames, *dirnames]
        times = [os.lstat(directory / name).st_mtime for name in children]
        if times:
            newest = max(times)
            os.utime(directory, (newest, newest))
