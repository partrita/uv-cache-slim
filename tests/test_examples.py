import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples"
OUTPUTS = (
    "scan.txt",
    "scan.md",
    "scan.json",
    "scan_filtered.txt",
    "clean_dryrun.txt",
    "clean_apply.txt",
    "rules.txt",
)


def _run_demo(tmp_path: Path) -> subprocess.CompletedProcess[str]:
    env = dict(os.environ)
    env["UV_CACHE_SLIM_DEMO_OUT"] = str(tmp_path)
    env["UV_CACHE_SLIM_BIN"] = f"{sys.executable} -m uv_cache_slim"
    env["PYTHON"] = sys.executable
    env["PYTHONPATH"] = str(ROOT / "src")
    return subprocess.run(
        ["bash", str(EXAMPLES / "run_demo.sh")],
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )


def test_run_demo_reproduces_committed_examples(tmp_path):
    result = _run_demo(tmp_path)
    assert result.returncode == 0, result.stderr
    assert "examples regenerated" in result.stdout
    for name in OUTPUTS:
        fresh = (tmp_path / name).read_text(encoding="utf-8")
        committed = (EXAMPLES / name).read_text(encoding="utf-8")
        assert fresh == committed, f"{name} is stale — rerun examples/run_demo.sh"


def test_committed_outputs_do_not_leak_machine_paths():
    for name in OUTPUTS:
        text = (EXAMPLES / name).read_text(encoding="utf-8")
        assert "/tmp" not in text, f"{name} leaks a temp path"
        assert str(ROOT) not in text, f"{name} leaks the repository path"
        assert "/workspace" not in text, f"{name} leaks the workspace path"


def test_committed_scan_json():
    payload = json.loads((EXAMPLES / "scan.json").read_text(encoding="utf-8"))
    assert payload["tool"] == "uv-cache-slim"
    assert payload["version"] == "0.1.0"
    assert payload["root"] == "demo"
    assert payload["generated_at"] == "2026-12-30T04:00:00+09:00"
    assert payload["summary"]["items"] == 15
    assert payload["summary"]["total_bytes"] == 380120405
    assert payload["summary"]["total"] == "362.5 MB"
    assert payload["summary"]["largest"] == {"path": "api/.venv", "bytes": 234649692, "size": "223.8 MB"}
    assert payload["summary"]["safe_items"] == 10
    assert payload["summary"]["caution_items"] == 5
    assert [c["category"] for c in payload["by_category"]] == [
        "python-env",
        "node",
        "node-build",
        "build",
        "python-cache",
        "coverage",
    ]
    assert [p["project"] for p in payload["by_project"]] == ["api", "legacy", "web", "(root)"]
    assert payload["items"][0]["path"] == "api/.venv"
    assert payload["items"][0]["stale_days"] == 1
    coverage = next(i for i in payload["items"] if i["path"] == "api/.coverage")
    assert coverage["kind"] == "file"
    assert coverage["stale_days"] == 11
    assert payload["errors"] == []
    assert payload["skipped_symlinks"] == 0


def test_committed_scan_text_and_markdown():
    text = (EXAMPLES / "scan.txt").read_text(encoding="utf-8")
    assert "Estimated reclaimable  : 362.5 MB" in text
    assert "Largest                : api/.venv (223.8 MB)" in text
    assert "legacy/.tox" in text and "167d" in text
    md = (EXAMPLES / "scan.md").read_text(encoding="utf-8")
    assert "**Estimated reclaimable: 362.5 MB**" in md
    assert "`api/.venv`" in md


def test_committed_filtered_scan():
    text = (EXAMPLES / "scan_filtered.txt").read_text(encoding="utf-8")
    assert "Filters : min_mb=5 older_than_days=2" in text
    assert "Items                  : 3" in text
    assert "Estimated reclaimable  : 134.1 MB" in text
    assert "legacy/.tox" in text and "web/node_modules" in text and "web/.next" in text
    assert "api/.venv" not in text


def test_committed_clean_outputs():
    dry = (EXAMPLES / "clean_dryrun.txt").read_text(encoding="utf-8")
    assert "clean plan (DRY RUN — nothing deleted)" in dry
    assert "rm -rf -- demo/api/.venv" in dry
    assert "rm -rf -- demo/api/.coverage" in dry
    assert "uv cache clean" in dry
    assert dry.count("rm -rf --") == 15
    applied = (EXAMPLES / "clean_apply.txt").read_text(encoding="utf-8")
    assert "clean report (APPLIED)" in applied
    assert "Applied : 15 removed, 0 failed · 362.5 MB freed" in applied
    assert applied.count("REMOVED") == 15


def test_committed_rules():
    text = (EXAMPLES / "rules.txt").read_text(encoding="utf-8")
    assert "artifact catalog (14 rules)" in text
    assert "node_modules" in text
    assert ".coverage" in text
