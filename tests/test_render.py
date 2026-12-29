import json
from pathlib import Path

from helpers import NOW, make_file, sync_dir_mtimes

from uv_cache_slim.clean import CleanPlan, RemovedItem, build_clean_plan
from uv_cache_slim.render import infer_format, render_clean, render_rules, render_scan, resolve_format
from uv_cache_slim.rules import CATEGORIES
from uv_cache_slim.scan import scan_path


def small_tree(root: Path) -> None:
    make_file(root, "api/.venv/lib/site.py", 3 * 1024 * 1024, days_ago=1)
    make_file(root, "api/.coverage", 1024, days_ago=10)
    make_file(root, "web/node_modules/pkg/index.js", 1024 * 1024, days_ago=5)
    make_file(root, "api/__pycache__/m.pyc", 300, days_ago=40)
    sync_dir_mtimes(root)


def test_scan_text_contains_summary_tables_and_items(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    text = render_scan(result, "0.1.0", "text")
    assert text.startswith("uv-cache-slim 0.1.0 — scan report (read-only)")
    assert f"Root    : {tmp_path}" in text
    assert "Scanned : 2026-12-30T04:00:00+09:00" in text
    assert "Filters : none" in text
    assert "Items                  : 4" in text
    assert "Estimated reclaimable  : 4.0 MB" in text
    assert "safe (auto-recreated): 1.3 KB (2 items)" in text
    assert "caution (rebuild)    : 4.0 MB (2 items)" in text
    assert "Largest                : api/.venv (3.0 MB)" in text
    assert "By category" in text and "By project" in text and "Items" in text
    assert "api/.venv" in text and "1d" in text and "caution" in text and "python-env" in text
    assert "(root)" not in text
    assert text.endswith("\n")


def test_scan_text_filters_label(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW, min_mb=1, older_than_days=3, categories=["node"], max_depth=3, exclude=["web/keep"])
    text = render_scan(result, "0.1.0", "text")
    assert "Filters : min_mb=1 older_than_days=3 categories=node max_depth=3 exclude=web/keep" in text
    assert [i.path for i in result.items] == ["web/node_modules"]


def test_scan_text_empty(tmp_path):
    result = scan_path(tmp_path, now=NOW)
    text = render_scan(result, "0.1.0", "text")
    assert "Items                  : 0" in text
    assert "No regenerable cache artifacts matched." in text
    assert "Items\n" not in text
    assert "By category" not in text


def test_scan_text_warnings(tmp_path):
    make_file(tmp_path, "proj/__pycache__/x", 10, days_ago=1)
    (tmp_path / "proj/link").symlink_to(tmp_path)
    sync_dir_mtimes(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    result.errors.append("locked: Permission denied")
    text = render_scan(result, "0.1.0", "text")
    assert "Warnings" in text
    assert "unreadable: locked: Permission denied" in text
    assert "skipped 1 symlink(s) (never followed)" in text


def test_scan_markdown(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    md = render_scan(result, "0.1.0", "markdown")
    assert md.startswith("# uv-cache-slim scan report")
    assert "**Estimated reclaimable: 4.0 MB**" in md
    assert "| Category | Items | Size |" in md
    assert "| python-env | 1 | 3.0 MB |" in md
    assert "| api/.venv |" not in md  # path is backticked
    assert "`api/.venv`" in md
    assert "| Size | Modified | Stale | Safety | Category | Path | Recreate |" in md
    assert md.endswith("\n")


def test_scan_markdown_empty_and_warnings(tmp_path):
    result = scan_path(tmp_path, now=NOW)
    result.errors.append("gone: No such file")
    md = render_scan(result, "0.1.0", "markdown")
    assert "No regenerable cache artifacts matched." in md
    assert "## Warnings" in md
    assert "- unreadable: gone: No such file" in md


def test_scan_json(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    payload = json.loads(render_scan(result, "0.1.0", "json"))
    assert payload["tool"] == "uv-cache-slim"
    assert payload["version"] == "0.1.0"
    assert payload["command"] == "scan"
    assert payload["root"] == str(tmp_path)
    assert payload["generated_at"] == "2026-12-30T04:00:00+09:00"
    assert payload["summary"]["items"] == 4
    assert payload["summary"]["total_bytes"] == 4 * 1024 * 1024 + 1024 + 300 + 0
    assert payload["summary"]["largest"]["path"] == "api/.venv"
    assert payload["by_category"][0] == {
        "category": "python-env",
        "items": 1,
        "bytes": 3 * 1024 * 1024,
        "size": "3.0 MB",
    }
    assert payload["by_project"][0]["project"] == "api"
    item = next(i for i in payload["items"] if i["path"] == "api/.coverage")
    assert item["kind"] == "file"
    assert item["files"] == 1
    assert item["stale_days"] == 10
    assert item["bytes"] == 1024
    assert item["recreate"] == "pytest --cov"
    assert item["last_modified"].endswith("Z")
    assert payload["errors"] == []


def test_scan_json_empty(tmp_path):
    result = scan_path(tmp_path, now=NOW)
    payload = json.loads(render_scan(result, "0.1.0", "json"))
    assert payload["summary"]["items"] == 0
    assert payload["summary"]["largest"] is None
    assert payload["by_category"] == []
    assert payload["items"] == []


def test_clean_dry_run_text(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    plan = build_clean_plan(result, "demo", apply=False)
    text = render_clean(plan, "0.1.0", "text")
    assert text.startswith("uv-cache-slim 0.1.0 — clean plan (DRY RUN — nothing deleted)")
    assert "Selected: 4 item(s) · 4.0 MB reclaimable" in text
    assert "rm -rf -- demo/api/.venv" in text
    assert "rm -rf -- demo/api/.coverage" in text
    assert "# recreate: uv sync" in text
    assert "uv cache clean" in text
    assert "Nothing was deleted. Re-run with --apply to remove these paths." in text
    assert "REMOVED" not in text


def test_clean_dry_run_empty_text(tmp_path):
    result = scan_path(tmp_path, now=NOW)
    plan = build_clean_plan(result, ".", apply=False)
    text = render_clean(plan, "0.1.0", "text")
    assert "Nothing to clean — no regenerable cache artifacts matched." in text
    assert "Commands" not in text


def test_clean_apply_text(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    plan = build_clean_plan(result, tmp_path, apply=True)
    text = render_clean(plan, "0.1.0", "text")
    assert text.startswith("uv-cache-slim 0.1.0 — clean report (APPLIED)")
    assert "Applied : 4 removed, 0 failed · 4.0 MB freed" in text
    assert text.count("REMOVED") == 4
    assert "FAILED" not in text


def test_clean_apply_failed_render(tmp_path):
    # an artificial scan result with one item
    from helpers import NOW as _NOW

    from uv_cache_slim.scan import ArtifactItem, ScanResult

    item = ArtifactItem(
        path="api/.venv",
        name=".venv",
        project="api",
        category="python-env",
        safety="caution",
        bytes=2048,
        files=2,
        last_modified=0.0,
        stale_days=1,
        advice="uv sync",
        kind="dir",
    )
    scan = ScanResult(root="demo", generated_at=_NOW, items=[item], filters={})
    failed_plan = CleanPlan(scan=scan, apply=True, root="demo", results=[RemovedItem(item, "failed", "Permission denied")])
    text = render_clean(failed_plan, "0.1.0", "text")
    assert "Applied : 0 removed, 1 failed · 0 B freed" in text
    assert "FAILED" in text and "Permission denied" in text
    assert "1 item(s) could not be removed." in text


def test_clean_markdown_dry_and_apply(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    dry = render_clean(build_clean_plan(result, "demo", apply=False), "0.1.0", "markdown")
    assert dry.startswith("# uv-cache-slim clean plan (dry run)")
    assert "DRY RUN — nothing was deleted" in dry
    assert "```bash" in dry and "rm -rf -- demo/api/.venv" in dry
    assert "`uv cache clean`" in dry
    applied = build_clean_plan(result, tmp_path, apply=True)
    md = render_clean(applied, "0.1.0", "markdown")
    assert md.startswith("# uv-cache-slim clean report (applied)")
    assert "**Removed:** 4 · **Failed:** 0" in md
    assert "| removed | 3.0 MB | `api/.venv` |" in md


def test_clean_markdown_failed(tmp_path):
    from helpers import NOW as _NOW

    from uv_cache_slim.scan import ArtifactItem, ScanResult

    item = ArtifactItem("api/.venv", ".venv", "api", "python-env", "caution", 10, 1, 0.0, 1, "uv sync", "dir")
    scan = ScanResult(root="demo", generated_at=_NOW, items=[item], filters={})
    plan = CleanPlan(scan=scan, apply=True, root="demo", results=[RemovedItem(item, "failed", "boom")])
    md = render_clean(plan, "0.1.0", "markdown")
    assert "| failed | 10 B | `api/.venv` | boom |" in md
    json_payload = json.loads(render_clean(plan, "0.1.0", "json"))
    assert json_payload["items"][0]["status"] == "failed"
    assert json_payload["items"][0]["error"] == "boom"
    assert json_payload["summary"]["failed"] == 1


def test_clean_json_dry_and_apply(tmp_path):
    small_tree(tmp_path)
    result = scan_path(tmp_path, now=NOW)
    dry = json.loads(render_clean(build_clean_plan(result, "demo", apply=False), "0.1.0", "json"))
    assert dry["tool"] == "uv-cache-slim"
    assert dry["command"] == "clean"
    assert dry["dry_run"] is True
    assert dry["root"] == str(tmp_path)
    assert dry["summary"]["removed"] == 0
    assert dry["summary"]["failed"] == 0
    assert dry["summary"]["freed_bytes"] == 0
    assert dry["summary"]["dry_run"] is True
    assert dry["global_cache_hint"] == "uv cache clean"
    first = dry["items"][0]
    assert first["status"] == "planned"
    assert first["command"] == "rm -rf -- demo/api/.venv"
    applied = build_clean_plan(result, tmp_path, apply=True)
    payload = json.loads(render_clean(applied, "0.1.0", "json"))
    assert payload["dry_run"] is False
    assert payload["summary"]["removed"] == 4
    assert payload["summary"]["freed_bytes"] == result.total_bytes
    assert all(item["status"] == "removed" for item in payload["items"])


def test_clean_json_empty(tmp_path):
    result = scan_path(tmp_path, now=NOW)
    payload = json.loads(render_clean(build_clean_plan(result, ".", apply=False), "0.1.0", "json"))
    assert payload["summary"]["items"] == 0
    assert payload["items"] == []
    assert payload["by_category"] == []


def test_rules_text_and_json():
    text = render_rules("0.1.0", "text")
    assert text.startswith("uv-cache-slim 0.1.0 — artifact catalog (14 rules)")
    assert ".venv" in text and "node_modules" in text and ".coverage" in text
    assert "Categories: " + ", ".join(CATEGORIES) in text
    payload = json.loads(render_rules("0.1.0", "json"))
    assert payload["tool"] == "uv-cache-slim"
    assert payload["categories"] == list(CATEGORIES)
    assert len(payload["rules"]) == 14
    assert payload["rules"][0]["pattern"] == ".venv"
    assert set(payload["rules"][0]) == {"pattern", "category", "safety", "kind", "description", "recreate"}


def test_format_inference():
    assert infer_format(None) == "text"
    assert infer_format("report.txt") == "text"
    assert infer_format("report.json") == "json"
    assert infer_format("REPORT.JSON") == "json"
    assert infer_format("report.md") == "markdown"
    assert infer_format("report.markdown") == "markdown"
    assert resolve_format("text", "report.json") == "text"
    assert resolve_format(None, "report.json") == "json"
    assert resolve_format(None, None) == "text"
