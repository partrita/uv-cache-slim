import os
from datetime import timezone
from pathlib import Path

import pytest
from helpers import NOW, make_file, sync_dir_mtimes

from uv_cache_slim.scan import MIB, ROOT_PROJECT, ScanError, format_bytes, scan_path


def build_all_artifacts(root: Path) -> None:
    make_file(root, "app/.venv/lib/x.py", 100, days_ago=3)
    make_file(root, "app/venv/lib/y.py", 100, days_ago=3)
    make_file(root, "app/.tox/py38/lib/z.py", 100, days_ago=3)
    make_file(root, "app/__pycache__/m.pyc", 100, days_ago=3)
    make_file(root, "app/.pytest_cache/v/nodeids", 100, days_ago=3)
    make_file(root, "app/.ruff_cache/0/1", 100, days_ago=3)
    make_file(root, "app/.mypy_cache/3/x.json", 100, days_ago=3)
    make_file(root, "app/dist/pkg.whl", 100, days_ago=3)
    make_file(root, "app/build/lib/a.py", 100, days_ago=3)
    make_file(root, "app/pkg.egg-info/PKG-INFO", 100, days_ago=3)
    make_file(root, "web/node_modules/react/index.js", 100, days_ago=3)
    make_file(root, "web/.next/BUILD_ID", 100, days_ago=3)
    make_file(root, "app/htmlcov/index.html", 100, days_ago=3)
    make_file(root, "app/.coverage", 100, days_ago=3)
    sync_dir_mtimes(root)


def test_detects_every_catalog_artifact(tmp_path):
    build_all_artifacts(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    by_path = {item.path: item for item in result.items}
    assert set(by_path) == {
        "app/.venv",
        "app/venv",
        "app/.tox",
        "app/__pycache__",
        "app/.pytest_cache",
        "app/.ruff_cache",
        "app/.mypy_cache",
        "app/dist",
        "app/build",
        "app/pkg.egg-info",
        "web/node_modules",
        "web/.next",
        "app/htmlcov",
        "app/.coverage",
    }
    assert by_path["app/.coverage"].kind == "file"
    assert by_path["app/.coverage"].files == 1
    assert by_path["app/.venv"].kind == "dir"
    assert by_path["app/.venv"].category == "python-env"
    assert by_path["app/.venv"].safety == "caution"
    assert by_path["app/__pycache__"].safety == "safe"
    assert by_path["app/pkg.egg-info"].category == "build"


def test_ignores_unrelated_entries(tmp_path):
    make_file(tmp_path, "project/src/main.py", 500, days_ago=1)
    make_file(tmp_path, "project/README.md", 50, days_ago=1)
    make_file(tmp_path, "project/coverage/report.txt", 50, days_ago=1)
    (tmp_path / "project/.git").mkdir(parents=True)
    make_file(tmp_path, ".git/objects/ab/cdef", 50, days_ago=1)
    sync_dir_mtimes(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    assert result.items == []
    assert result.total_bytes == 0
    assert result.largest is None


def test_apparent_size_counts_files_and_skips_symlinks(tmp_path):
    outside = tmp_path / "outside.bin"
    outside.write_bytes(b"x" * 5000)
    root = tmp_path / "root"
    make_file(root, "proj/.venv/a.bin", 100, days_ago=2)
    make_file(root, "proj/.venv/sub/b.bin", 200, days_ago=2)
    (root / "proj/.venv/link.bin").symlink_to(outside)
    (root / "proj/.venv/linkdir").symlink_to(tmp_path)
    sync_dir_mtimes(root)
    result = scan_path(root, now=NOW)
    assert len(result.items) == 1
    item = result.items[0]
    assert item.bytes == 300
    assert item.files == 2
    assert item.kind == "dir"
    # symlinks inside an artifact directory are ignored by _measure_dir; the walk counter only
    # tracks symlinks encountered while searching (this tree has none outside the artifact)
    assert result.skipped_symlinks == 0


def test_project_grouping(tmp_path):
    make_file(tmp_path, ".venv/a", 10, days_ago=1)
    make_file(tmp_path, "api/.venv/a", 10, days_ago=1)
    make_file(tmp_path, "api/sub/web/node_modules/a", 10, days_ago=1)
    make_file(tmp_path, "api/__pycache__/a.pyc", 10, days_ago=1)
    sync_dir_mtimes(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    projects = {item.path: item.project for item in result.items}
    assert projects == {
        ".venv": ROOT_PROJECT,
        "api/.venv": "api",
        "api/sub/web/node_modules": "api",
        "api/__pycache__": "api",
    }
    totals = {proj: (count, size) for proj, count, size in result.project_totals()}
    assert totals["api"] == (3, 30)
    assert totals[ROOT_PROJECT] == (1, 10)


def test_does_not_descend_into_matched_artifacts(tmp_path):
    make_file(tmp_path, "proj/node_modules/pkg/node_modules/inner/a.js", 100, days_ago=1)
    make_file(tmp_path, "proj/node_modules/.venv/a", 100, days_ago=1)
    make_file(tmp_path, "proj/build/build/a", 100, days_ago=1)
    sync_dir_mtimes(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    assert [item.path for item in result.items] == ["proj/node_modules", "proj/build"]
    node_modules = next(item for item in result.items if item.path == "proj/node_modules")
    assert node_modules.bytes == 200
    assert node_modules.files == 2


def test_symlinked_directories_are_never_followed(tmp_path):
    external = tmp_path / "external"
    make_file(external, "node_modules/react/index.js", 2 * MIB, days_ago=1)
    make_file(external, ".venv/lib/site.py", 2 * MIB, days_ago=1)
    root = tmp_path / "root"
    root.mkdir()
    (root / ".venv").symlink_to(external / ".venv")
    (root / "linked_project").symlink_to(external)
    result = scan_path(root, now=NOW)
    assert result.items == []
    assert result.skipped_symlinks == 2
    assert result.scanned_dirs == 1


def test_symlink_loop_does_not_recurse(tmp_path):
    root = tmp_path / "root"
    make_file(root, "a/b/__pycache__/x.pyc", 10, days_ago=1)
    (root / "a/loop").symlink_to(root)
    sync_dir_mtimes(root)
    result = scan_path(root, now=NOW)
    assert [item.path for item in result.items] == ["a/b/__pycache__"]
    assert result.skipped_symlinks == 1


def test_max_depth(tmp_path):
    make_file(tmp_path, ".pytest_cache/a", 10, days_ago=1)
    make_file(tmp_path, "one/__pycache__/a", 10, days_ago=1)
    make_file(tmp_path, "one/two/__pycache__/a", 10, days_ago=1)
    make_file(tmp_path, "one/two/three/dist/a", 10, days_ago=1)
    sync_dir_mtimes(tmp_path)
    depth1 = {item.path for item in scan_path(tmp_path, now=NOW, max_depth=1).items}
    depth2 = {item.path for item in scan_path(tmp_path, now=NOW, max_depth=2).items}
    depth3 = {item.path for item in scan_path(tmp_path, now=NOW, max_depth=3).items}
    assert depth1 == {".pytest_cache"}
    assert depth2 == {".pytest_cache", "one/__pycache__"}
    assert depth3 == {".pytest_cache", "one/__pycache__", "one/two/__pycache__"}
    assert len(scan_path(tmp_path, now=NOW).items) == 4


def test_min_mb_filter(tmp_path):
    make_file(tmp_path, "small/__pycache__/a.pyc", MIB // 2, days_ago=1)
    make_file(tmp_path, "big/node_modules/a.js", 2 * MIB, days_ago=1)
    sync_dir_mtimes(tmp_path)
    assert {item.path for item in scan_path(tmp_path, now=NOW).items} == {"small/__pycache__", "big/node_modules"}
    assert {item.path for item in scan_path(tmp_path, now=NOW, min_mb=1).items} == {"big/node_modules"}
    # inclusive boundary: exactly min_mb is kept
    make_file(tmp_path, "exact/dist/a.whl", MIB, days_ago=1)
    sync_dir_mtimes(tmp_path)
    assert {item.path for item in scan_path(tmp_path, now=NOW, min_mb=1).items} == {"big/node_modules", "exact/dist"}
    result = scan_path(tmp_path, now=NOW, min_mb=1)
    assert result.total_bytes == 3 * MIB
    assert result.filters["min_mb"] == 1.0


def test_older_than_days_filter(tmp_path):
    make_file(tmp_path, "recent/__pycache__/a.pyc", 10, days_ago=5)
    make_file(tmp_path, "old/__pycache__/a.pyc", 10, days_ago=40)
    make_file(tmp_path, "edge/__pycache__/a.pyc", 10, days_ago=30.5)
    sync_dir_mtimes(tmp_path)
    result = scan_path(tmp_path, now=NOW, older_than_days=30)
    by_path = {item.path: item for item in result.items}
    assert set(by_path) == {"old/__pycache__", "edge/__pycache__"}
    assert by_path["old/__pycache__"].stale_days == 40
    assert by_path["edge/__pycache__"].stale_days == 30
    assert scan_path(tmp_path, now=NOW, older_than_days=0).items  # 0 keeps everything
    assert {i.path for i in scan_path(tmp_path, now=NOW, older_than_days=31).items} == {"old/__pycache__"}


def test_category_filter(tmp_path):
    build_all_artifacts(tmp_path)
    node_only = scan_path(tmp_path, now=NOW, categories=["node"])
    assert {item.path for item in node_only.items} == {"web/node_modules"}
    two = scan_path(tmp_path, now=NOW, categories=["node,coverage"])
    assert {item.path for item in two.items} == {"web/node_modules", "app/htmlcov", "app/.coverage"}
    assert two.filters["categories"] == ["node", "coverage"]
    with pytest.raises(ScanError) as exc:
        scan_path(tmp_path, now=NOW, categories=["nope"])
    assert "unknown category" in str(exc.value)


def test_exclude_by_name_glob_and_path(tmp_path):
    build_all_artifacts(tmp_path)
    assert "app/.venv" not in {i.path for i in scan_path(tmp_path, now=NOW, exclude=["app"]).items}
    no_dist = scan_path(tmp_path, now=NOW, exclude=["*/dist"])
    assert "app/dist" not in {i.path for i in no_dist.items}
    assert "app/htmlcov" in {i.path for i in no_dist.items}
    no_venv = scan_path(tmp_path, now=NOW, exclude=[".venv"])
    assert "app/.venv" not in {i.path for i in no_venv.items}
    no_pycache = scan_path(tmp_path, now=NOW, exclude=["app/*"])
    assert not any(i.path.startswith("app/") for i in no_pycache.items)
    assert no_pycache.filters["exclude"] == ["app/*"]


def test_sorted_by_size_desc_then_path(tmp_path):
    make_file(tmp_path, "b/__pycache__/x", 100, days_ago=1)
    make_file(tmp_path, "a/__pycache__/x", 100, days_ago=1)
    make_file(tmp_path, "c/node_modules/x", 300, days_ago=1)
    sync_dir_mtimes(tmp_path)
    assert [i.path for i in scan_path(tmp_path, now=NOW).items] == ["c/node_modules", "a/__pycache__", "b/__pycache__"]


def test_empty_artifact_directory(tmp_path):
    (tmp_path / "proj/__pycache__").mkdir(parents=True)
    os.utime(tmp_path / "proj/__pycache__", (NOW.timestamp() - 10 * 86400,) * 2)
    sync_dir_mtimes(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    assert len(result.items) == 1
    item = result.items[0]
    assert item.bytes == 0
    assert item.files == 0
    assert item.stale_days == 10


def test_future_mtime_clamps_stale_days_to_zero(tmp_path):
    make_file(tmp_path, "proj/__pycache__/x", 10, days_ago=-3)
    sync_dir_mtimes(tmp_path)
    assert scan_path(tmp_path, now=NOW).items[0].stale_days == 0


def test_sparse_file_apparent_size(tmp_path):
    make_file(tmp_path, "proj/dist/big.whl", 5 * MIB, days_ago=1)
    sync_dir_mtimes(tmp_path)
    assert scan_path(tmp_path, now=NOW).items[0].bytes == 5 * MIB


def test_naive_now_is_treated_as_utc(tmp_path):
    make_file(tmp_path, "proj/__pycache__/x", 10, days_ago=2)
    sync_dir_mtimes(tmp_path)
    naive = NOW.astimezone(timezone.utc).replace(tzinfo=None)
    result = scan_path(tmp_path, now=naive)
    assert result.generated_at.tzinfo is not None
    assert result.items[0].stale_days == 2


def test_default_path_is_current_directory(tmp_path, monkeypatch):
    make_file(tmp_path, "proj/__pycache__/x", 10, days_ago=1)
    sync_dir_mtimes(tmp_path)
    monkeypatch.chdir(tmp_path)
    result = scan_path(now=NOW)
    assert result.root == "."
    assert [i.path for i in result.items] == ["proj/__pycache__"]


def test_scan_is_read_only(tmp_path):
    build_all_artifacts(tmp_path)
    before = sorted(str(p.relative_to(tmp_path)) for p in tmp_path.rglob("*"))
    scan_path(tmp_path, now=NOW)
    after = sorted(str(p.relative_to(tmp_path)) for p in tmp_path.rglob("*"))
    assert before == after


def test_totals_and_breakdowns(tmp_path):
    build_all_artifacts(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    assert result.total_bytes == 1400
    assert len(result.items) == 14
    assert result.safe_bytes + result.caution_bytes == result.total_bytes
    cat = {c: (n, b) for c, n, b in result.category_totals()}
    assert cat["python-env"] == (3, 300)
    assert cat["python-cache"] == (4, 400)
    assert cat["build"] == (3, 300)
    assert cat["node"] == (1, 100)
    assert cat["node-build"] == (1, 100)
    assert cat["coverage"] == (2, 200)
    assert result.largest.bytes == 100


@pytest.mark.parametrize(
    ("kwargs", "message"),
    [
        ({"min_mb": -1}, "--min-mb"),
        ({"older_than_days": -1}, "--older-than-days"),
        ({"max_depth": 0}, "--max-depth"),
    ],
)
def test_invalid_filter_values(tmp_path, kwargs, message):
    with pytest.raises(ScanError) as exc:
        scan_path(tmp_path, now=NOW, **kwargs)
    assert message in str(exc.value)


def test_invalid_paths(tmp_path):
    with pytest.raises(ScanError) as exc:
        scan_path(tmp_path / "missing", now=NOW)
    assert "does not exist" in str(exc.value)
    file_path = make_file(tmp_path, "file.txt", 10)
    with pytest.raises(ScanError) as exc:
        scan_path(file_path, now=NOW)
    assert "not a directory" in str(exc.value)


@pytest.mark.skipif(hasattr(os, "geteuid") and os.geteuid() == 0, reason="root can read chmod 000 dirs")
def test_unreadable_directory_is_recorded(tmp_path):
    make_file(tmp_path, "proj/__pycache__/x", 10, days_ago=1)
    locked = tmp_path / "locked"
    locked.mkdir()
    make_file(locked, "__pycache__/y", 10, days_ago=1)
    sync_dir_mtimes(tmp_path)
    os.chmod(locked, 0)
    try:
        result = scan_path(tmp_path, now=NOW)
    finally:
        os.chmod(locked, 0o755)
    assert [i.path for i in result.items] == ["proj/__pycache__"]
    assert len(result.errors) == 1
    assert result.errors[0].startswith("locked:")


@pytest.mark.parametrize(
    ("num", "text"),
    [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1.0 KB"),
        (1536, "1.5 KB"),
        (MIB, "1.0 MB"),
        (380120405, "362.5 MB"),
        (1024**3, "1.0 GB"),
        (2 * 1024**4, "2.0 TB"),
    ],
)
def test_format_bytes(num, text):
    assert format_bytes(num) == text
