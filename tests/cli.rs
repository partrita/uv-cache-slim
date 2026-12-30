//! End-to-end CLI tests against the compiled binary (stdout, stderr, exit codes, files).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use uv_cache_slim::json::{self, JsonValue};

const BIN: &str = env!("CARGO_BIN_EXE_uv-cache-slim");
const NOW_ARG: &str = "2026-12-30T04:00:00+09:00";
const NOW_EPOCH: f64 = 1798570800.0;

static COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TempTree {
    path: PathBuf,
}

impl TempTree {
    fn new(tag: &str) -> TempTree {
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("uvcs_cli_{}_{}_{}", std::process::id(), tag, n));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempTree { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn make_file(&self, rel: &str, size: u64, days_ago: Option<f64>) -> PathBuf {
        let path = self.path.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        let f = fs::File::create(&path).unwrap();
        if size > 0 {
            f.set_len(size).unwrap();
        }
        drop(f);
        if let Some(days) = days_ago {
            let secs = (NOW_EPOCH - days * 86400.0).floor() as i64;
            let _ = Command::new("touch")
                .arg("-d")
                .arg(format!("@{}", secs))
                .arg(&path)
                .status();
        }
        path
    }

    fn sync_dir_mtimes(&self) {
        sync_dirs(&self.path);
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        // restore permissions of any locked directory so cleanup succeeds
        unlock(self.path());
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn unlock(dir: &Path) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                let _ = Command::new("chmod").arg("u+rwx").arg(&p).status();
                unlock(&p);
            }
        }
    }
}

fn sync_dirs(dir: &Path) {
    let mut children = Vec::new();
    let mut newest: Option<f64> = None;
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                sync_dirs(&p);
            }
            children.push(p);
        }
    }
    for p in &children {
        if let Ok(meta) = fs::symlink_metadata(p) {
            if let Ok(m) = meta.modified() {
                let t = m
                    .duration_since(std::time::SystemTime::UNIX_EPOCH)
                    .map(|d| d.as_secs() as f64)
                    .unwrap_or(0.0);
                newest = Some(newest.map_or(t, |n: f64| n.max(t)));
            }
        }
    }
    if let Some(t) = newest {
        let _ = Command::new("touch")
            .arg("-d")
            .arg(format!("@{}", t.floor() as i64))
            .arg(dir)
            .status();
    }
}

fn run(args: &[&str], cwd: &Path) -> Output {
    Command::new(BIN)
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("binary runs")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap_or(-1)
}

#[test]
fn scan_default_path_and_subcommand() {
    let tree = TempTree::new("default");
    tree_fn(&tree);
    // no-args form scans "." in the current directory
    let out = run(&["--now", NOW_ARG], tree.path());
    assert_eq!(code(&out), 0, "stderr: {}", stderr(&out));
    let text = stdout(&out);
    assert!(text.contains("uv-cache-slim 0.2.0 — scan report"));
    assert!(text.contains("Root    : ."));
    assert!(text.contains("api/.venv"));

    let out = run(&["--now", NOW_ARG, "--format", "json"], tree.path());
    assert_eq!(code(&out), 0);
    let payload = json::parse(&stdout(&out)).unwrap();
    assert_eq!(
        payload.get("summary").unwrap().get("items"),
        Some(&JsonValue::Int(3))
    );
}

fn tree_fn(tree: &TempTree) {
    tree.make_file("api/.venv/lib/site.py", 2 * 1024 * 1024, Some(1.0));
    tree.make_file("api/__pycache__/m.pyc", 1024, Some(20.0));
    tree.make_file("web/node_modules/a.js", 1024 * 1024, Some(10.0));
    tree.make_file("api/src/app.py", 10, Some(1.0));
    tree.sync_dir_mtimes();
}

#[test]
fn scan_exit_codes_and_errors() {
    let tree = TempTree::new("exits");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();

    let out = run(
        &["scan", &root, "--now", NOW_ARG, "--fail-over-mb", "1"],
        tree.path(),
    );
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("exceeds --fail-over-mb 1"));
    assert!(stdout(&out).contains("Estimated reclaimable"));

    let out = run(
        &["scan", &root, "--now", NOW_ARG, "--fail-over-mb", "10"],
        tree.path(),
    );
    assert_eq!(code(&out), 0);

    let missing = tree.path().join("missing");
    let out = run(&["scan", missing.to_str().unwrap()], tree.path());
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("path does not exist"));

    let out = run(&["scan", &root, "--category", "bogus"], tree.path());
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("unknown category"));

    let out = run(&["scan", &root, "--now", "not-a-date"], tree.path());
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("not an ISO-8601"));

    let out = run(&["scan", &root, "--min-mb", "-1"], tree.path());
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("must be >= 0"));
}

#[test]
fn scan_output_file_and_format_inference() {
    let tree = TempTree::new("output");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();

    let out = run(
        &["scan", &root, "--now", NOW_ARG, "--output", "report.json"],
        tree.path(),
    );
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).is_empty());
    assert!(stderr(&out).contains("wrote report.json"));
    let payload =
        json::parse(&fs::read_to_string(tree.path().join("report.json")).unwrap()).unwrap();
    assert_eq!(
        payload.get("command"),
        Some(&JsonValue::Str("scan".to_string()))
    );

    let out = run(
        &["scan", &root, "--now", NOW_ARG, "--output", "report.md"],
        tree.path(),
    );
    assert_eq!(code(&out), 0);
    assert!(fs::read_to_string(tree.path().join("report.md"))
        .unwrap()
        .starts_with("# uv-cache-slim scan report"));

    let out = run(
        &[
            "scan",
            &root,
            "--now",
            NOW_ARG,
            "--output",
            "report.txt",
            "--format",
            "json",
        ],
        tree.path(),
    );
    assert_eq!(code(&out), 0);
    let payload =
        json::parse(&fs::read_to_string(tree.path().join("report.txt")).unwrap()).unwrap();
    assert_eq!(
        payload.get("tool"),
        Some(&JsonValue::Str("uv-cache-slim".to_string()))
    );
}

#[test]
fn scan_unwritable_output() {
    let tree = TempTree::new("unwritable");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();
    let out = run(
        &["scan", &root, "--output", "no-such-dir/report.json"],
        tree.path(),
    );
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("cannot write"));
}

#[test]
fn clean_dry_run_does_not_delete() {
    let tree = TempTree::new("dryrun");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();
    let out = run(&["clean", &root, "--now", NOW_ARG], tree.path());
    assert_eq!(code(&out), 0);
    let text = stdout(&out);
    assert!(text.contains("clean plan (DRY RUN — nothing deleted)"));
    assert!(text.contains("rm -rf --"));
    assert!(tree.path().join("api/.venv").exists());
    assert!(tree.path().join("web/node_modules").exists());
}

#[test]
fn clean_apply_deletes_and_checks_exit_codes() {
    let tree = TempTree::new("apply");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();
    let out = run(
        &[
            "clean", &root, "--now", NOW_ARG, "--apply", "--format", "json",
        ],
        tree.path(),
    );
    assert_eq!(code(&out), 0, "stderr: {}", stderr(&out));
    let payload = json::parse(&stdout(&out)).unwrap();
    assert_eq!(payload.get("dry_run"), Some(&JsonValue::Bool(false)));
    assert_eq!(
        payload.get("summary").unwrap().get("removed"),
        Some(&JsonValue::Int(3))
    );
    assert!(payload
        .get("items")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i.get("path").is_some()));
    assert!(!tree.path().join("api/.venv").exists());
    assert!(!tree.path().join("web/node_modules").exists());
    assert!(!tree.path().join("api/__pycache__").exists());
    assert!(tree.path().join("api/src/app.py").exists());

    let out = run(
        &["clean", &root, "--apply", "--fail-over-mb", "0"],
        tree.path(),
    );
    assert_eq!(code(&out), 0);

    let missing = tree.path().join("missing");
    let out = run(&["clean", missing.to_str().unwrap()], tree.path());
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("path does not exist"));
}

#[test]
fn clean_fail_over_mb_on_dry_run() {
    let tree = TempTree::new("cleandryover");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();
    let out = run(
        &["clean", &root, "--now", NOW_ARG, "--fail-over-mb", "1"],
        tree.path(),
    );
    assert_eq!(code(&out), 1);
    assert!(stderr(&out).contains("selected exceeds --fail-over-mb 1"));
    assert!(tree.path().join("api/.venv").exists());
}

#[test]
fn clean_output_file() {
    let tree = TempTree::new("cleanout");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();
    let out = run(
        &["clean", &root, "--now", NOW_ARG, "--output", "clean.json"],
        tree.path(),
    );
    assert_eq!(code(&out), 0);
    let payload =
        json::parse(&fs::read_to_string(tree.path().join("clean.json")).unwrap()).unwrap();
    assert_eq!(payload.get("dry_run"), Some(&JsonValue::Bool(true)));
    assert!(tree.path().join("api/.venv").exists());
}

#[test]
fn rules_and_version_commands() {
    let tree = TempTree::new("rules");
    let out = run(&["rules"], tree.path());
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).starts_with("uv-cache-slim 0.2.0 — artifact catalog"));
    let out = run(&["rules", "--format", "json"], tree.path());
    assert_eq!(code(&out), 0);
    let payload = json::parse(&stdout(&out)).unwrap();
    assert_eq!(payload.get("rules").unwrap().as_array().unwrap().len(), 14);
    let out = run(&["version"], tree.path());
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out).trim(), "uv-cache-slim 0.2.0");
}

#[test]
fn help_and_version_flags_exit_zero() {
    let tree = TempTree::new("help");
    let out = run(&["--help"], tree.path());
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).contains("uv-cache-slim"));
    let out = run(&["scan", "--help"], tree.path());
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).starts_with("usage: uv-cache-slim scan"));
    let out = run(&["--version"], tree.path());
    assert_eq!(code(&out), 0);
    assert_eq!(stdout(&out).trim(), "uv-cache-slim 0.2.0");
}

#[test]
fn invalid_option_exits_2() {
    let tree = TempTree::new("invalid");
    let out = run(&["scan", ".", "--format", "xml"], tree.path());
    assert_eq!(code(&out), 2);
    let out = run(&["clean", ".", "--max-depth", "0"], tree.path());
    assert_eq!(code(&out), 2);
    let out = run(&["scan", ".", "--bogus"], tree.path());
    assert_eq!(code(&out), 2);
    assert!(stderr(&out).contains("unrecognized arguments: --bogus"));
}

#[test]
fn clean_apply_failure_exits_2() {
    let tree = TempTree::new("cleanfail");
    tree.make_file("locked/__pycache__/x.pyc", 10, Some(1.0));
    tree.sync_dir_mtimes();
    let locked = tree.path().join("locked");
    let root = tree.path().to_string_lossy().into_owned();
    Command::new("chmod")
        .arg("555")
        .arg(&locked)
        .status()
        .unwrap();
    let out = run(&["clean", &root, "--apply", "--now", NOW_ARG], tree.path());
    Command::new("chmod")
        .arg("755")
        .arg(&locked)
        .status()
        .unwrap();
    assert_eq!(code(&out), 2);
    let err = stderr(&out);
    assert!(err.contains("failed to remove locked/__pycache__"), "{err}");
    assert!(stdout(&out).contains("FAILED"));
}

#[test]
fn unreadable_directory_is_recorded_as_warning() {
    let tree = TempTree::new("unreadable");
    tree.make_file("proj/__pycache__/x", 10, Some(1.0));
    tree.make_file("locked/__pycache__/y", 10, Some(1.0));
    tree.sync_dir_mtimes();
    let locked = tree.path().join("locked");
    let root = tree.path().to_string_lossy().into_owned();
    Command::new("chmod")
        .arg("000")
        .arg(&locked)
        .status()
        .unwrap();
    let out = run(
        &["scan", &root, "--now", NOW_ARG, "--format", "json"],
        tree.path(),
    );
    Command::new("chmod")
        .arg("755")
        .arg(&locked)
        .status()
        .unwrap();
    assert_eq!(code(&out), 0);
    let payload = json::parse(&stdout(&out)).unwrap();
    let items = payload.get("items").unwrap().as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].get("path"),
        Some(&JsonValue::Str("proj/__pycache__".to_string()))
    );
    let errors = payload.get("errors").unwrap().as_array().unwrap();
    assert_eq!(errors.len(), 1);
    assert!(errors[0].as_str().unwrap().starts_with("locked:"));
}

#[test]
fn symlink_warnings_and_safety() {
    let tree = TempTree::new("symlink");
    tree.make_file("proj/__pycache__/x", 10, Some(1.0));
    std::os::unix::fs::symlink(tree.path(), tree.path().join("proj/link")).unwrap();
    tree.sync_dir_mtimes();
    let root = tree.path().to_string_lossy().into_owned();
    let out = run(&["scan", &root, "--now", NOW_ARG], tree.path());
    assert_eq!(code(&out), 0);
    assert!(stdout(&out).contains("skipped 1 symlink(s) (never followed)"));
}

#[test]
fn json_report_contains_filters_and_summary() {
    let tree = TempTree::new("jsonfields");
    tree_fn(&tree);
    let root = tree.path().to_string_lossy().into_owned();
    let out = run(
        &[
            "scan",
            &root,
            "--now",
            NOW_ARG,
            "--min-mb",
            "1",
            "--older-than-days",
            "0",
            "--category",
            "python-env",
            "--max-depth",
            "5",
            "--exclude",
            "legacy",
            "--format",
            "json",
        ],
        tree.path(),
    );
    assert_eq!(code(&out), 0, "{}", stderr(&out));
    let payload = json::parse(&stdout(&out)).unwrap();
    let filters = payload.get("filters").unwrap();
    assert_eq!(filters.get("min_mb"), Some(&JsonValue::Float(1.0)));
    assert_eq!(filters.get("older_than_days"), Some(&JsonValue::Int(0)));
    assert_eq!(
        filters.get("categories"),
        Some(&json::parse("[\"python-env\"]").unwrap())
    );
    assert_eq!(filters.get("max_depth"), Some(&JsonValue::Int(5)));
    assert_eq!(
        filters.get("exclude"),
        Some(&json::parse("[\"legacy\"]").unwrap())
    );
    let summary = payload.get("summary").unwrap();
    assert_eq!(summary.get("items"), Some(&JsonValue::Int(1)));
    assert_eq!(
        summary.get("total"),
        Some(&JsonValue::Str("2.0 MB".to_string()))
    );
    assert_eq!(
        summary.get("largest").unwrap().get("path"),
        Some(&JsonValue::Str("api/.venv".to_string()))
    );
    // JSON renders the float min_mb as 1.0
    assert!(stdout(&out).contains("\"min_mb\": 1.0"));
}
