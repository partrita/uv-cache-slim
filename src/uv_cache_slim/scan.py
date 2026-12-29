"""Read-only directory scan for regenerable cache and build artifacts."""

from __future__ import annotations

import os
from dataclasses import dataclass, field
from datetime import datetime, timezone
from fnmatch import fnmatch
from pathlib import Path

from .rules import RULES, ArtifactRule, match_rule, validate_categories

MIB = 1024 * 1024
ROOT_PROJECT = "(root)"


class ScanError(RuntimeError):
    """Invalid input or path — the CLI maps this to exit code 2."""


@dataclass(frozen=True)
class ArtifactItem:
    """One discovered artifact (a directory, or a single file such as ``.coverage``)."""

    path: str  # POSIX path relative to the scan root
    name: str
    project: str
    category: str
    safety: str
    bytes: int  # apparent size (sum of st_size), symlinks ignored
    files: int
    last_modified: float  # epoch seconds — newest mtime inside the artifact
    stale_days: int
    advice: str
    kind: str  # "dir" | "file"

    @property
    def mtime_iso(self) -> str:
        return _iso_utc(self.last_modified)

    @property
    def mtime_date(self) -> str:
        return _iso_utc(self.last_modified)[:10]

    def to_dict(self) -> dict:
        return {
            "path": self.path,
            "name": self.name,
            "project": self.project,
            "category": self.category,
            "safety": self.safety,
            "bytes": self.bytes,
            "files": self.files,
            "last_modified": self.mtime_iso,
            "stale_days": self.stale_days,
            "kind": self.kind,
            "recreate": self.advice,
        }


@dataclass
class ScanResult:
    root: str
    generated_at: datetime
    items: list[ArtifactItem]
    filters: dict
    scanned_dirs: int = 0
    skipped_symlinks: int = 0
    errors: list[str] = field(default_factory=list)

    @property
    def total_bytes(self) -> int:
        return sum(item.bytes for item in self.items)

    @property
    def safe_items(self) -> list[ArtifactItem]:
        return [item for item in self.items if item.safety == "safe"]

    @property
    def caution_items(self) -> list[ArtifactItem]:
        return [item for item in self.items if item.safety == "caution"]

    @property
    def safe_bytes(self) -> int:
        return sum(item.bytes for item in self.safe_items)

    @property
    def caution_bytes(self) -> int:
        return sum(item.bytes for item in self.caution_items)

    @property
    def largest(self) -> ArtifactItem | None:
        return self.items[0] if self.items else None

    def category_totals(self) -> list[tuple[str, int, int]]:
        """(category, item_count, bytes), largest first, then by name."""
        totals: dict[str, list[int]] = {}
        for item in self.items:
            bucket = totals.setdefault(item.category, [0, 0])
            bucket[0] += 1
            bucket[1] += item.bytes
        return sorted(((cat, c, b) for cat, (c, b) in totals.items()), key=lambda t: (-t[2], t[0]))

    def project_totals(self) -> list[tuple[str, int, int]]:
        """(project, item_count, bytes), largest first, then by name."""
        totals: dict[str, list[int]] = {}
        for item in self.items:
            bucket = totals.setdefault(item.project, [0, 0])
            bucket[0] += 1
            bucket[1] += item.bytes
        return sorted(((proj, c, b) for proj, (c, b) in totals.items()), key=lambda t: (-t[2], t[0]))


def _iso_utc(epoch: float) -> str:
    return datetime.fromtimestamp(epoch, tz=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def format_bytes(num: int) -> str:
    """Human-readable size using 1024-based units (apparent bytes)."""
    if num < 1024:
        return f"{num} B"
    value = float(num)
    for unit in ("KB", "MB", "GB", "TB"):
        value /= 1024.0
        if value < 1024.0 or unit == "TB":
            return f"{value:.1f} {unit}"
    return f"{num} B"  # pragma: no cover


def _measure_dir(path: str) -> tuple[int, int, float]:
    """Recursively sum apparent size, file count and newest mtime. Symlinks are never followed or counted."""
    total = 0
    files = 0
    newest = 0.0
    stack = [path]
    while stack:
        current = stack.pop()
        try:
            with os.scandir(current) as it:
                entries = list(it)
        except OSError:
            continue
        for entry in entries:
            try:
                if entry.is_symlink():
                    continue
                st = entry.stat(follow_symlinks=False)
                if st.st_mtime > newest:
                    newest = st.st_mtime
                if entry.is_dir(follow_symlinks=False):
                    stack.append(entry.path)
                elif entry.is_file(follow_symlinks=False):
                    total += st.st_size
                    files += 1
            except OSError:
                continue
    if newest == 0.0:
        try:
            newest = os.lstat(path).st_mtime
        except OSError:
            newest = 0.0
    return total, files, newest


def _measure_file(path: str) -> tuple[int, int, float]:
    try:
        st = os.lstat(path)
    except OSError:
        return 0, 0, 0.0
    return st.st_size, 1, st.st_mtime


def _parse_now(now: datetime | None) -> datetime:
    if now is None:
        return datetime.now(timezone.utc)
    if now.tzinfo is None:
        return now.replace(tzinfo=timezone.utc)
    return now


def scan_path(
    root: str | os.PathLike[str] = ".",
    *,
    min_mb: float = 0.0,
    older_than_days: int | None = None,
    categories: list[str] | tuple[str, ...] | None = None,
    max_depth: int | None = None,
    exclude: list[str] | tuple[str, ...] = (),
    now: datetime | None = None,
    rules: tuple[ArtifactRule, ...] = RULES,
) -> ScanResult:
    """Walk ``root`` (without following symlinks) and collect matching artifacts with the given filters.

    Filters:
      - ``min_mb``: keep items whose apparent size is at least ``min_mb`` MiB.
      - ``older_than_days``: keep items whose newest mtime is at least that many whole days before ``now``.
      - ``categories``: keep items in these categories.
      - ``max_depth``: an artifact directly inside ``root`` has depth 1, ``api/.venv`` has depth 2.
      - ``exclude``: shell-style globs matched against the root-relative POSIX path and the entry name.
    Totals always describe the selected (post-filter) items.
    """
    root_str = str(root)
    root_path = Path(root_str)
    if not root_path.exists():
        raise ScanError(f"path does not exist: {root_str}")
    if not root_path.is_dir():
        raise ScanError(f"not a directory: {root_str}")
    if min_mb < 0:
        raise ScanError("--min-mb must be >= 0")
    if older_than_days is not None and older_than_days < 0:
        raise ScanError("--older-than-days must be >= 0")
    if max_depth is not None and max_depth < 1:
        raise ScanError("--max-depth must be >= 1")
    try:
        selected_categories = validate_categories(categories)
    except ValueError as exc:
        raise ScanError(str(exc)) from exc
    category_filter = set(selected_categories) if selected_categories else None
    exclude_patterns = tuple(str(p) for p in exclude if str(p))
    now_dt = _parse_now(now)
    now_ts = now_dt.timestamp()

    items: list[ArtifactItem] = []
    errors: list[str] = []
    counters = {"scanned_dirs": 0, "skipped_symlinks": 0}

    def is_excluded(rel_posix: str, name: str) -> bool:
        return any(fnmatch(rel_posix, pat) or fnmatch(name, pat) for pat in exclude_patterns)

    def walk(dir_path: Path, rel_parts: tuple[str, ...]) -> None:
        counters["scanned_dirs"] += 1
        try:
            with os.scandir(dir_path) as it:
                entries = sorted(it, key=lambda e: e.name)
        except OSError as exc:
            errors.append(f"{'/'.join(rel_parts) or '.'}: {exc.strerror or exc}")
            return
        for entry in entries:
            rel = rel_parts + (entry.name,)
            rel_posix = "/".join(rel)
            depth = len(rel)
            if is_excluded(rel_posix, entry.name):
                continue
            try:
                if entry.is_symlink():
                    counters["skipped_symlinks"] += 1
                    continue
                is_dir = entry.is_dir(follow_symlinks=False)
                is_file = entry.is_file(follow_symlinks=False)
            except OSError:
                continue
            rule = match_rule(entry.name, rules)
            if rule is not None and (
                (rule.kind == "dir" and is_dir) or (rule.kind == "file" and is_file)
            ):
                if max_depth is not None and depth > max_depth:
                    continue
                if category_filter is not None and rule.category not in category_filter:
                    continue
                if rule.kind == "dir":
                    size_bytes, files, mtime = _measure_dir(entry.path)
                else:
                    size_bytes, files, mtime = _measure_file(entry.path)
                if min_mb and size_bytes < min_mb * MIB:
                    continue
                stale_days = max(0, int((now_ts - mtime) // 86400))
                if older_than_days is not None and stale_days < older_than_days:
                    continue
                project = rel_parts[0] if rel_parts else ROOT_PROJECT
                items.append(
                    ArtifactItem(
                        path=rel_posix,
                        name=entry.name,
                        project=project,
                        category=rule.category,
                        safety=rule.safety,
                        bytes=size_bytes,
                        files=files,
                        last_modified=mtime,
                        stale_days=stale_days,
                        advice=rule.advice,
                        kind=rule.kind,
                    )
                )
                continue  # never descend into an artifact
            if is_dir:
                if max_depth is not None and depth >= max_depth:
                    continue
                walk(Path(entry.path), rel)

    walk(root_path, ())
    items.sort(key=lambda item: (-item.bytes, item.path))

    filters = {
        "min_mb": min_mb if min_mb else None,
        "older_than_days": older_than_days,
        "categories": list(selected_categories) if selected_categories else None,
        "max_depth": max_depth,
        "exclude": list(exclude_patterns),
    }
    return ScanResult(
        root=root_str,
        generated_at=now_dt,
        items=items,
        filters=filters,
        scanned_dirs=counters["scanned_dirs"],
        skipped_symlinks=counters["skipped_symlinks"],
        errors=errors,
    )
