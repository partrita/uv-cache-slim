import json
import os
import subprocess
import sys
from pathlib import Path

import pytest
from helpers import make_file, sync_dir_mtimes

from uv_cache_slim.cli import main, normalize_argv

NOW_ARG = "2026-12-30T04:00:00+09:00"


def tree(root: Path) -> None:
    make_file(root, "api/.venv/lib/site.py", 2 * 1024 * 1024, days_ago=1)
    make_file(root, "api/__pycache__/m.pyc", 1024, days_ago=20)
    make_file(root, "web/node_modules/a.js", 1024 * 1024, days_ago=10)
    make_file(root, "api/src/app.py", 10, days_ago=1)
    sync_dir_mtimes(root)


def test_normalize_argv_defaults_to_scan():
    assert normalize_argv([]) == ["scan", "."]
    assert normalize_argv(["."]) == ["scan", "."]
    assert normalize_argv(["--format", "json", "."]) == ["scan", "--format", "json", "."]
    assert normalize_argv(["scan", "."]) == ["scan", "."]
    assert normalize_argv(["clean", "."]) == ["clean", "."]
    assert normalize_argv(["rules"]) == ["rules"]
    assert normalize_argv(["version"]) == ["version"]
    assert normalize_argv(["-h"]) == ["-h"]
    assert normalize_argv(["--help"]) == ["--help"]
    assert normalize_argv(["--version"]) == ["--version"]


def test_scan_default_path_and_subcommand(tmp_path, monkeypatch, capsys):
    tree(tmp_path)
    monkeypatch.chdir(tmp_path)
    assert main(["--now", NOW_ARG]) == 0
    out = capsys.readouterr().out
    assert "uv-cache-slim 0.1.0 — scan report" in out
    assert "Root    : ." in out
    assert "api/.venv" in out

    assert main(["--now", NOW_ARG, "--format", "json"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["summary"]["items"] == 3


def test_scan_exit_codes(tmp_path, capsys):
    tree(tmp_path)
    assert main(["scan", str(tmp_path), "--now", NOW_ARG, "--fail-over-mb", "1"]) == 1
    captured = capsys.readouterr()
    assert "exceeds --fail-over-mb 1" in captured.err
    assert "Estimated reclaimable" in captured.out

    assert main(["scan", str(tmp_path), "--now", NOW_ARG, "--fail-over-mb", "10"]) == 0
    capsys.readouterr()

    assert main(["scan", str(tmp_path / "missing")]) == 2
    assert "path does not exist" in capsys.readouterr().err

    assert main(["scan", str(tmp_path), "--category", "bogus"]) == 2
    assert "unknown category" in capsys.readouterr().err

    assert main(["scan", str(tmp_path), "--now", "not-a-date"]) == 2
    assert "not an ISO-8601" in capsys.readouterr().err

    assert main(["scan", str(tmp_path), "--min-mb", "-1"]) == 2
    assert "must be >= 0" in capsys.readouterr().err


def test_scan_output_file_and_format_inference(tmp_path, capsys):
    tree(tmp_path)
    json_out = tmp_path / "report.json"
    assert main(["scan", str(tmp_path), "--now", NOW_ARG, "--output", str(json_out)]) == 0
    captured = capsys.readouterr()
    assert f"wrote {json_out}" in captured.err
    assert captured.out == ""
    payload = json.loads(json_out.read_text(encoding="utf-8"))
    assert payload["command"] == "scan"

    md_out = tmp_path / "report.md"
    assert main(["scan", str(tmp_path), "--now", NOW_ARG, "--output", str(md_out)]) == 0
    assert md_out.read_text(encoding="utf-8").startswith("# uv-cache-slim scan report")

    txt_out = tmp_path / "report.txt"
    assert main(["scan", str(tmp_path), "--now", NOW_ARG, "--output", str(txt_out), "--format", "json"]) == 0
    assert json.loads(txt_out.read_text(encoding="utf-8"))["tool"] == "uv-cache-slim"
    capsys.readouterr()


def test_scan_unwritable_output(tmp_path, capsys):
    tree(tmp_path)
    bad = tmp_path / "no-such-dir" / "report.json"
    assert main(["scan", str(tmp_path), "--output", str(bad)]) == 2
    assert "cannot write" in capsys.readouterr().err


def test_clean_dry_run_does_not_delete(tmp_path, capsys):
    tree(tmp_path)
    assert main(["clean", str(tmp_path), "--now", NOW_ARG]) == 0
    out = capsys.readouterr().out
    assert "clean plan (DRY RUN — nothing deleted)" in out
    assert "rm -rf --" in out
    assert (tmp_path / "api/.venv").exists()
    assert (tmp_path / "web/node_modules").exists()


def test_clean_apply_deletes_and_checks_exit_codes(tmp_path, capsys):
    tree(tmp_path)
    assert main(["clean", str(tmp_path), "--now", NOW_ARG, "--apply", "--format", "json"]) == 0
    payload = json.loads(capsys.readouterr().out)
    assert payload["dry_run"] is False
    assert payload["summary"]["removed"] == 3
    assert [f["path"] for f in payload["items"]]
    assert not (tmp_path / "api/.venv").exists()
    assert not (tmp_path / "web/node_modules").exists()
    assert not (tmp_path / "api/__pycache__").exists()
    assert (tmp_path / "api/src/app.py").exists()

    assert main(["clean", str(tmp_path), "--apply", "--fail-over-mb", "0"]) == 0
    capsys.readouterr()
    assert main(["clean", str(tmp_path / "missing")]) == 2
    assert "path does not exist" in capsys.readouterr().err


def test_clean_fail_over_mb_on_dry_run(tmp_path, capsys):
    tree(tmp_path)
    assert main(["clean", str(tmp_path), "--now", NOW_ARG, "--fail-over-mb", "1"]) == 1
    captured = capsys.readouterr()
    assert "selected exceeds --fail-over-mb 1" in captured.err
    assert (tmp_path / "api/.venv").exists()


@pytest.mark.skipif(hasattr(os, "geteuid") and os.geteuid() == 0, reason="root ignores directory permissions")
def test_clean_apply_failure_exits_2(tmp_path, capsys):
    make_file(tmp_path, "locked/__pycache__/x.pyc", 10, days_ago=1)
    sync_dir_mtimes(tmp_path)
    os.chmod(tmp_path / "locked", 0o555)
    try:
        assert main(["clean", str(tmp_path), "--apply", "--now", NOW_ARG]) == 2
    finally:
        os.chmod(tmp_path / "locked", 0o755)
    captured = capsys.readouterr()
    assert "failed to remove locked/__pycache__" in captured.err
    assert "FAILED" in captured.out


def test_clean_output_file(tmp_path, capsys):
    tree(tmp_path)
    out_file = tmp_path / "clean.json"
    assert main(["clean", str(tmp_path), "--now", NOW_ARG, "--output", str(out_file)]) == 0
    assert json.loads(out_file.read_text(encoding="utf-8"))["dry_run"] is True
    assert (tmp_path / "api/.venv").exists()
    capsys.readouterr()


def test_rules_and_version_commands(tmp_path, capsys):
    assert main(["rules"]) == 0
    out = capsys.readouterr().out
    assert out.startswith("uv-cache-slim 0.1.0 — artifact catalog")
    assert main(["rules", "--format", "json"]) == 0
    assert json.loads(capsys.readouterr().out)["rules"]
    assert main(["version"]) == 0
    assert capsys.readouterr().out.strip() == "uv-cache-slim 0.1.0"


def test_help_and_version_flags_exit_zero(capsys):
    assert main(["--help"]) == 0
    assert "uv-cache-slim" in capsys.readouterr().out
    assert main(["--version"]) == 0
    assert "0.1.0" in capsys.readouterr().out


def test_invalid_option_exits_2(capsys):
    assert main(["scan", ".", "--format", "xml"]) == 2
    capsys.readouterr()
    assert main(["clean", ".", "--max-depth", "0"]) == 2
    capsys.readouterr()


def test_python_module_entrypoint(tmp_path):
    tree(tmp_path)
    env = dict(os.environ)
    env["PYTHONPATH"] = str(Path(__file__).resolve().parents[1] / "src")
    result = subprocess.run(
        [sys.executable, "-m", "uv_cache_slim", str(tmp_path), "--now", NOW_ARG, "--format", "json"],
        capture_output=True,
        text=True,
        env=env,
        check=False,
    )
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout)["summary"]["items"] == 3
