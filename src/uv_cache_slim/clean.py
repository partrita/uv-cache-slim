"""Cleanup planning and guarded deletion.

``build_clean_plan(..., apply=False)`` never touches the filesystem.  With ``apply=True``
each selected artifact is removed only after its resolved path is proven to sit strictly
inside the scan root and to not be a symlink.
"""

from __future__ import annotations

import os
import shlex
import shutil
from dataclasses import dataclass, field
from pathlib import Path

from .scan import ArtifactItem, ScanResult

GLOBAL_CACHE_HINT = "uv cache clean"


class CleanError(RuntimeError):
    """A guard refused a deletion target (or deletion failed) — the CLI maps this to exit code 2."""


@dataclass
class RemovedItem:
    item: ArtifactItem
    status: str  # "removed" | "failed"
    error: str | None = None


@dataclass
class CleanPlan:
    scan: ScanResult
    apply: bool
    root: str
    results: list[RemovedItem] = field(default_factory=list)

    def joined_path(self, item: ArtifactItem) -> str:
        base = self.root.rstrip("/")
        if base in ("", "."):
            return f"./{item.path}"
        return f"{base}/{item.path}"

    def command_for(self, item: ArtifactItem) -> str:
        return f"rm -rf -- {shlex.quote(self.joined_path(item))}"

    @property
    def failed(self) -> list[RemovedItem]:
        return [r for r in self.results if r.status == "failed"]

    @property
    def removed(self) -> list[RemovedItem]:
        return [r for r in self.results if r.status == "removed"]

    @property
    def freed_bytes(self) -> int:
        return sum(r.item.bytes for r in self.removed)

    def status_of(self, item: ArtifactItem) -> tuple[str, str | None]:
        for result in self.results:
            if result.item is item:
                return result.status, result.error
        return "planned", None


def _is_inside(child: Path, parent: Path) -> bool:
    return child == parent or parent in child.parents


def assert_safe_target(root: Path, target: Path) -> None:
    """Raise ``CleanError`` unless ``target`` is a non-symlink path strictly inside ``root``."""
    root_resolved = root.resolve()
    if target.is_symlink():
        raise CleanError(f"refusing to remove symlink: {target}")
    try:
        target_resolved = target.resolve(strict=True)
    except OSError as exc:
        raise CleanError(f"cannot resolve {target}: {exc}") from exc
    if not _is_inside(target_resolved, root_resolved):
        raise CleanError(f"refusing to remove path outside the scan root: {target}")
    if target_resolved == root_resolved:
        raise CleanError(f"refusing to remove the scan root itself: {target}")
    # Lexical check as well: catches a symlinked parent even if the final component is missing.
    try:
        parent_resolved = target.parent.resolve(strict=True)
    except OSError as exc:
        raise CleanError(f"cannot resolve parent of {target}: {exc}") from exc
    if not _is_inside(parent_resolved, root_resolved):
        raise CleanError(f"refusing to remove path outside the scan root: {target}")


def remove_item(root: str | os.PathLike[str], item: ArtifactItem) -> None:
    """Delete one artifact after guard checks. Symlinks inside removed dirs are unlinked, never followed."""
    root_path = Path(root)
    if not item.path or item.path in (".", "/") or ".." in Path(item.path).parts:
        raise CleanError(f"refusing unsafe artifact path: {item.path!r}")
    target = root_path / item.path
    assert_safe_target(root_path, target)
    if target.is_dir() and not target.is_symlink():
        shutil.rmtree(target)
    else:
        target.unlink()


def build_clean_plan(scan: ScanResult, root: str | os.PathLike[str], *, apply: bool = False) -> CleanPlan:
    plan = CleanPlan(scan=scan, apply=apply, root=str(root))
    if not apply:
        return plan
    root_path = Path(root)
    for item in scan.items:
        try:
            remove_item(root_path, item)
        except (CleanError, OSError) as exc:
            plan.results.append(RemovedItem(item=item, status="failed", error=str(exc)))
        else:
            plan.results.append(RemovedItem(item=item, status="removed"))
    return plan
