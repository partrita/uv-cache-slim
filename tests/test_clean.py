import os
from pathlib import Path

import pytest
from helpers import NOW, make_file, sync_dir_mtimes

from uv_cache_slim.clean import GLOBAL_CACHE_HINT, CleanError, assert_safe_target, build_clean_plan, remove_item
from uv_cache_slim.scan import ArtifactItem, scan_path


def make_item(path: str, kind: str = "dir") -> ArtifactItem:
    return ArtifactItem(
        path=path,
        name=Path(path).name,
        project="(root)",
        category="python-cache",
        safety="safe",
        bytes=10,
        files=1,
        last_modified=NOW.timestamp(),
        stale_days=1,
        advice="recreate it",
        kind=kind,
    )


def fixture_tree(root: Path) -> None:
    make_file(root, "api/.venv/lib/site.py", 100, days_ago=2)
    make_file(root, "api/.venv/bin/python", 50, days_ago=2)
    make_file(root, "api/.coverage", 30, days_ago=2)
    make_file(root, "api/__pycache__/m.pyc", 20, days_ago=2)
    make_file(root, "api/src/main.py", 10, days_ago=2)
    make_file(root, "web/node_modules/pkg/index.js", 70, days_ago=2)
    sync_dir_mtimes(root)


def test_dry_run_plans_without_deleting(tmp_path):
    fixture_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    plan = build_clean_plan(result, tmp_path, apply=False)
    assert plan.apply is False
    assert plan.results == []
    assert plan.removed == []
    assert plan.failed == []
    assert plan.freed_bytes == 0
    statuses = {item.path: plan.status_of(item) for item in result.items}
    assert statuses["api/.venv"] == ("planned", None)
    assert (tmp_path / "api/.venv/lib/site.py").exists()
    assert (tmp_path / "api/.coverage").exists()
    assert (tmp_path / "web/node_modules/pkg/index.js").exists()
    assert (tmp_path / "api/src/main.py").exists()


def test_apply_removes_only_selected_artifacts(tmp_path):
    fixture_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    plan = build_clean_plan(result, tmp_path, apply=True)
    assert plan.failed == []
    assert len(plan.removed) == len(result.items) == 4
    assert plan.freed_bytes == result.total_bytes == 270
    for rel in ("api/.venv", "api/.coverage", "api/__pycache__", "web/node_modules"):
        assert not (tmp_path / rel).exists()
        assert not (tmp_path / rel).is_symlink()
    assert (tmp_path / "api/src/main.py").exists()
    assert (tmp_path / "api").is_dir()
    assert (tmp_path / "web").is_dir()
    assert scan_path(tmp_path, now=NOW).items == []


def test_apply_with_filters_keeps_unselected(tmp_path):
    fixture_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW, categories=["node"])
    plan = build_clean_plan(result, tmp_path, apply=True)
    assert [r.item.path for r in plan.removed] == ["web/node_modules"]
    assert not (tmp_path / "web/node_modules").exists()
    assert (tmp_path / "api/.venv/lib/site.py").exists()


def test_apply_with_no_items(tmp_path):
    result = scan_path(tmp_path, now=NOW)
    plan = build_clean_plan(result, tmp_path, apply=True)
    assert plan.results == []
    assert plan.freed_bytes == 0


def test_apply_does_not_follow_symlink_inside_removed_dir(tmp_path):
    outside = tmp_path / "outside"
    make_file(outside, "keep.txt", 50)
    root = tmp_path / "root"
    make_file(root, "node_modules/pkg/a.js", 10, days_ago=1)
    (root / "node_modules/escape").symlink_to(outside)
    (root / "node_modules/escape_file").symlink_to(outside / "keep.txt")
    sync_dir_mtimes(root)
    result = scan_path(root, now=NOW)
    plan = build_clean_plan(result, root, apply=True)
    assert plan.failed == []
    assert not (root / "node_modules").exists()
    assert (outside / "keep.txt").exists()
    assert (outside / "keep.txt").stat().st_size == 50


@pytest.mark.parametrize("bad_path", ["../outside", "api/../../outside", "/etc/passwd", ".", "", "a/../b"])
def test_remove_item_rejects_escaping_paths(tmp_path, bad_path):
    outside = tmp_path / "outside"
    make_file(outside, "file.txt", 10)
    root = tmp_path / "root"
    root.mkdir()
    item = make_item(bad_path)
    with pytest.raises(CleanError):
        remove_item(root, item)
    assert (outside / "file.txt").exists()


def test_remove_item_rejects_symlink_target(tmp_path):
    outside = tmp_path / "outside"
    make_file(outside, "precious.txt", 10)
    root = tmp_path / "root"
    root.mkdir()
    (root / "node_modules").symlink_to(outside)
    with pytest.raises(CleanError) as exc:
        remove_item(root, make_item("node_modules"))
    assert "symlink" in str(exc.value)
    assert (outside / "precious.txt").exists()
    assert (root / "node_modules").is_symlink()


def test_remove_item_rejects_symlinked_parent(tmp_path):
    outside = tmp_path / "outside"
    make_file(outside, "node_modules/x.js", 10)
    root = tmp_path / "root"
    root.mkdir()
    (root / "linked").symlink_to(outside)
    with pytest.raises(CleanError) as exc:
        remove_item(root, make_item("linked/node_modules"))
    assert "outside" in str(exc.value)
    assert (outside / "node_modules/x.js").exists()


def test_assert_safe_target_rejects_root_itself(tmp_path):
    with pytest.raises(CleanError) as exc:
        assert_safe_target(tmp_path, tmp_path)
    assert "scan root" in str(exc.value)


def test_assert_safe_target_accepts_nested_target(tmp_path):
    target = tmp_path / "a/b"
    target.mkdir(parents=True)
    assert_safe_target(tmp_path, target)


def test_remove_item_missing_target_raises_clean_error(tmp_path):
    with pytest.raises(CleanError):
        remove_item(tmp_path, make_item("does-not-exist"))


def test_apply_records_failure_and_continues(tmp_path):
    if hasattr(os, "geteuid") and os.geteuid() == 0:
        pytest.skip("root ignores directory permissions")
    make_file(tmp_path, "locked/__pycache__/x.pyc", 10, days_ago=1)
    make_file(tmp_path, "ok/.pytest_cache/y", 20, days_ago=1)
    sync_dir_mtimes(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    os.chmod(tmp_path / "locked", 0o555)
    try:
        plan = build_clean_plan(result, tmp_path, apply=True)
    finally:
        os.chmod(tmp_path / "locked", 0o755)
    assert [r.item.path for r in plan.failed] == ["locked/__pycache__"]
    assert plan.failed[0].error
    assert [r.item.path for r in plan.removed] == ["ok/.pytest_cache"]
    assert plan.freed_bytes == 20
    assert plan.status_of(plan.failed[0].item)[0] == "failed"
    # rmtree may have emptied the directory before failing to unlink it from the read-only parent
    assert (tmp_path / "locked").is_dir()
    assert not (tmp_path / "ok/.pytest_cache").exists()


def test_commands_and_joined_paths(tmp_path):
    fixture_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    plan = build_clean_plan(result, "demo", apply=False)
    commands = {item.path: plan.command_for(item) for item in result.items}
    assert commands["api/.venv"] == "rm -rf -- demo/api/.venv"
    dot_plan = build_clean_plan(result, ".", apply=False)
    assert dot_plan.command_for(result.items[0]).startswith("rm -rf -- ./")
    slash_plan = build_clean_plan(result, "demo/", apply=False)
    assert slash_plan.joined_path(result.items[0]) == "demo/" + result.items[0].path
    assert GLOBAL_CACHE_HINT == "uv cache clean"


def test_command_quotes_paths_with_spaces():
    from uv_cache_slim.clean import CleanPlan
    from uv_cache_slim.scan import ScanResult

    item = make_item("my project/.venv")
    scan = ScanResult(root="work dir", generated_at=NOW, items=[item], filters={})
    plan = CleanPlan(scan=scan, apply=False, root="work dir")
    assert plan.command_for(item) == "rm -rf -- 'work dir/my project/.venv'"
