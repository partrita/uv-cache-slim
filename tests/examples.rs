//! Bundled demo checks: committed examples/ outputs must reproduce byte-for-byte with the
//! Rust binary, must not leak machine paths, and must match the documented figures.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use uv_cache_slim::json::{self, JsonValue};

const BIN: &str = env!("CARGO_BIN_EXE_uv-cache-slim");

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn examples() -> PathBuf {
    root().join("examples")
}

fn outputs() -> Vec<&'static str> {
    vec![
        "scan.txt",
        "scan.md",
        "scan.json",
        "scan_filtered.txt",
        "clean_dryrun.txt",
        "clean_apply.txt",
        "rules.txt",
    ]
}

fn fresh_demo_dir() -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("uvcs_demo_{}_{}", std::process::id(), n));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn run_demo_reproduces_committed_examples() {
    let out_dir = fresh_demo_dir();
    let output = Command::new("bash")
        .arg(root().join("examples").join("run_demo.sh"))
        .env("UV_CACHE_SLIM_DEMO_OUT", &out_dir)
        .env("UV_CACHE_SLIM_BIN", BIN)
        .output()
        .expect("bash available");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "demo failed: {stdout}\n{stderr}");
    assert!(stdout.contains("examples regenerated"));
    for name in outputs() {
        let fresh = fs::read_to_string(out_dir.join(name)).unwrap();
        let committed = fs::read_to_string(examples().join(name)).unwrap();
        assert_eq!(
            fresh, committed,
            "{name} is stale — rerun examples/run_demo.sh"
        );
    }
    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn committed_outputs_do_not_leak_machine_paths() {
    let repo = root().to_string_lossy().to_string();
    for name in outputs() {
        let text = fs::read_to_string(examples().join(name)).unwrap();
        assert!(!text.contains("/tmp"), "{name} leaks a temp path");
        assert!(!text.contains(&repo), "{name} leaks the repository path");
        assert!(
            !text.contains("/workspace"),
            "{name} leaks the workspace path"
        );
    }
}

#[test]
fn committed_scan_json() {
    let payload = json::parse(&fs::read_to_string(examples().join("scan.json")).unwrap()).unwrap();
    assert_eq!(
        payload.get("tool"),
        Some(&JsonValue::Str("uv-cache-slim".to_string()))
    );
    assert_eq!(
        payload.get("version"),
        Some(&JsonValue::Str("0.2.0".to_string()))
    );
    assert_eq!(
        payload.get("root"),
        Some(&JsonValue::Str("demo".to_string()))
    );
    assert_eq!(
        payload.get("generated_at"),
        Some(&JsonValue::Str("2026-12-30T04:00:00+09:00".to_string()))
    );
    let summary = payload.get("summary").unwrap();
    assert_eq!(summary.get("items"), Some(&JsonValue::Int(15)));
    assert_eq!(summary.get("total_bytes"), Some(&JsonValue::Int(380120405)));
    assert_eq!(
        summary.get("total"),
        Some(&JsonValue::Str("362.5 MB".to_string()))
    );
    assert_eq!(
        summary.get("largest"),
        Some(
            &json::parse(r#"{"path": "api/.venv", "bytes": 234649692, "size": "223.8 MB"}"#)
                .unwrap()
        )
    );
    assert_eq!(summary.get("safe_items"), Some(&JsonValue::Int(10)));
    assert_eq!(summary.get("caution_items"), Some(&JsonValue::Int(5)));
    let by_cat: Vec<&str> = payload
        .get("by_category")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.get("category").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(
        by_cat,
        vec![
            "python-env",
            "node",
            "node-build",
            "build",
            "python-cache",
            "coverage"
        ]
    );
    let by_proj: Vec<&str> = payload
        .get("by_project")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.get("project").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(by_proj, vec!["api", "legacy", "web", "(root)"]);
    let items = payload.get("items").unwrap().as_array().unwrap();
    assert_eq!(
        items[0].get("path"),
        Some(&JsonValue::Str("api/.venv".to_string()))
    );
    assert_eq!(items[0].get("stale_days"), Some(&JsonValue::Int(1)));
    let coverage = items
        .iter()
        .find(|i| i.get("path") == Some(&JsonValue::Str("api/.coverage".to_string())))
        .unwrap();
    assert_eq!(
        coverage.get("kind"),
        Some(&JsonValue::Str("file".to_string()))
    );
    assert_eq!(coverage.get("stale_days"), Some(&JsonValue::Int(11)));
    assert_eq!(payload.get("errors"), Some(&JsonValue::Array(vec![])));
    assert_eq!(payload.get("skipped_symlinks"), Some(&JsonValue::Int(0)));
}

#[test]
fn committed_scan_text_and_markdown() {
    let text = fs::read_to_string(examples().join("scan.txt")).unwrap();
    assert!(text.contains("Estimated reclaimable  : 362.5 MB"));
    assert!(text.contains("Largest                : api/.venv (223.8 MB)"));
    assert!(text.contains("legacy/.tox") && text.contains("167d"));
    let md = fs::read_to_string(examples().join("scan.md")).unwrap();
    assert!(md.contains("**Estimated reclaimable: 362.5 MB**"));
    assert!(md.contains("`api/.venv`"));
}

#[test]
fn committed_filtered_scan() {
    let text = fs::read_to_string(examples().join("scan_filtered.txt")).unwrap();
    assert!(text.contains("Filters : min_mb=5 older_than_days=2"));
    assert!(text.contains("Items                  : 3"));
    assert!(text.contains("Estimated reclaimable  : 134.1 MB"));
    assert!(
        text.contains("legacy/.tox")
            && text.contains("web/node_modules")
            && text.contains("web/.next")
    );
    assert!(!text.contains("api/.venv"));
}

#[test]
fn committed_clean_outputs() {
    let dry = fs::read_to_string(examples().join("clean_dryrun.txt")).unwrap();
    assert!(dry.contains("clean plan (DRY RUN — nothing deleted)"));
    assert!(dry.contains("rm -rf -- demo/api/.venv"));
    assert!(dry.contains("rm -rf -- demo/api/.coverage"));
    assert!(dry.contains("uv cache clean"));
    assert_eq!(dry.matches("rm -rf --").count(), 15);
    let applied = fs::read_to_string(examples().join("clean_apply.txt")).unwrap();
    assert!(applied.contains("clean report (APPLIED)"));
    assert!(applied.contains("Applied : 15 removed, 0 failed · 362.5 MB freed"));
    assert_eq!(applied.matches("REMOVED").count(), 15);
}

#[test]
fn committed_rules() {
    let text = fs::read_to_string(examples().join("rules.txt")).unwrap();
    assert!(text.contains("artifact catalog (14 rules)"));
    assert!(text.contains("node_modules"));
    assert!(text.contains(".coverage"));
}

#[allow(dead_code)]
fn _path_helper(p: &Path) -> bool {
    p.exists()
}
