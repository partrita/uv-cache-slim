//! Cleanup planning and guarded deletion.
//!
//! `build_clean_plan(..., apply=false)` never touches the filesystem. With `apply=true` each
//! selected artifact is removed only after its resolved path is proven to sit strictly inside
//! the scan root and to not be a symlink.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::json::JsonValue;
use crate::rules::py_repr_str;
use crate::scan::{ArtifactItem, ScanResult};

pub const GLOBAL_CACHE_HINT: &str = "uv cache clean";

/// A guard refused a deletion target (or deletion failed) — the CLI maps this to exit code 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanError(pub String);

impl std::fmt::Display for CleanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemovedItem {
    pub index: usize,
    /// "removed" | "failed"
    pub status: String,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CleanPlan {
    pub scan: ScanResult,
    pub apply: bool,
    pub root: String,
    pub results: Vec<RemovedItem>,
}

impl CleanPlan {
    pub fn joined_path(&self, item: &ArtifactItem) -> String {
        let base = self.root.trim_end_matches('/');
        if base.is_empty() || base == "." {
            format!("./{}", item.path)
        } else {
            format!("{}/{}", base, item.path)
        }
    }

    pub fn command_for(&self, item: &ArtifactItem) -> String {
        format!("rm -rf -- {}", shlex_quote(&self.joined_path(item)))
    }

    pub fn failed(&self) -> Vec<&RemovedItem> {
        self.results
            .iter()
            .filter(|r| r.status == "failed")
            .collect()
    }

    pub fn removed(&self) -> Vec<&RemovedItem> {
        self.results
            .iter()
            .filter(|r| r.status == "removed")
            .collect()
    }

    pub fn freed_bytes(&self) -> u64 {
        self.removed()
            .iter()
            .map(|r| self.scan.items[r.index].bytes)
            .sum()
    }

    /// `(status, error)` for the item at `index` in `scan.items` ("planned" when not applied).
    pub fn status_of(&self, index: usize) -> (&str, Option<&str>) {
        match self.results.iter().find(|r| r.index == index) {
            Some(r) => (&r.status, r.error.as_deref()),
            None => ("planned", None),
        }
    }
}

/// Python `shlex.quote` (POSIX): safe strings pass through, otherwise single-quoted.
pub fn shlex_quote(text: &str) -> String {
    if text.is_empty() {
        return "''".to_string();
    }
    let safe = text.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, '_' | '@' | '%' | '+' | '=' | ':' | ',' | '.' | '/' | '-')
    });
    if safe {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', "'\"'\"'"))
}

/// Format an OS error the way Python's `str(OSError)` does: `[Errno 2] No such file or directory: 'path'`.
pub fn py_os_error(err: &std::io::Error, filename: &str) -> String {
    let text = err.to_string();
    let message = match text.find(" (os error ") {
        Some(pos) => text[..pos].to_string(),
        None => text.clone(),
    };
    match err.raw_os_error() {
        Some(code) => format!("[Errno {}] {}: '{}'", code, message, filename),
        None => {
            if filename.is_empty() {
                message
            } else {
                format!("{}: '{}'", message, filename)
            }
        }
    }
}

/// Normalise a POSIX path the way `pathlib.PurePosixPath` does (collapse `//` and `.`, drop trailing `/`).
fn normalize_posix(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        parts.push(part);
    }
    let joined = parts.join("/");
    if absolute {
        format!("/{}", joined)
    } else if joined.is_empty() {
        ".".to_string()
    } else {
        joined
    }
}

/// Python `Path(base) / rel` for POSIX paths.
pub fn py_join(base: &str, rel: &str) -> String {
    if rel.starts_with('/') {
        return normalize_posix(rel);
    }
    let base_norm = normalize_posix(base);
    if base_norm == "." {
        return normalize_posix(rel);
    }
    normalize_posix(&format!("{}/{}", base_norm.trim_end_matches('/'), rel))
}

fn is_inside(child: &Path, parent: &Path) -> bool {
    child == parent || child.starts_with(parent)
}

/// Raise an error unless `target` is a non-symlink path strictly inside `root`.
pub fn assert_safe_target(root: &Path, target: &Path) -> Result<(), CleanError> {
    let root_resolved = fs::canonicalize(root).map_err(|err| {
        CleanError(format!(
            "cannot resolve {}: {}",
            root.display(),
            py_os_error(&err, &root.display().to_string())
        ))
    })?;
    if let Ok(meta) = fs::symlink_metadata(target) {
        if meta.file_type().is_symlink() {
            return Err(CleanError(format!(
                "refusing to remove symlink: {}",
                target.display()
            )));
        }
    }
    let target_resolved = fs::canonicalize(target).map_err(|err| {
        CleanError(format!(
            "cannot resolve {}: {}",
            target.display(),
            py_os_error(&err, &target.display().to_string())
        ))
    })?;
    if !is_inside(&target_resolved, &root_resolved) {
        return Err(CleanError(format!(
            "refusing to remove path outside the scan root: {}",
            target.display()
        )));
    }
    if target_resolved == root_resolved {
        return Err(CleanError(format!(
            "refusing to remove the scan root itself: {}",
            target.display()
        )));
    }
    // Lexical check as well: catches a symlinked parent even if the final component is missing.
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let parent_resolved = fs::canonicalize(parent).map_err(|err| {
        CleanError(format!(
            "cannot resolve parent of {}: {}",
            target.display(),
            py_os_error(&err, &parent.display().to_string())
        ))
    })?;
    if !is_inside(&parent_resolved, &root_resolved) {
        return Err(CleanError(format!(
            "refusing to remove path outside the scan root: {}",
            target.display()
        )));
    }
    Ok(())
}

fn path_has_parent_component(path: &str) -> bool {
    Path::new(path)
        .components()
        .any(|c| matches!(c, Component::ParentDir))
}

/// Delete one artifact after guard checks. Symlinks inside removed dirs are unlinked, never followed.
pub fn remove_item(root: &str, item: &ArtifactItem) -> Result<(), CleanError> {
    let rel = item.path.as_str();
    if rel.is_empty() || rel == "." || rel == "/" || path_has_parent_component(rel) {
        return Err(CleanError(format!(
            "refusing unsafe artifact path: {}",
            py_repr_str(rel)
        )));
    }
    let target_str = py_join(root, rel);
    let target = PathBuf::from(&target_str);
    let root_path = Path::new(root);
    assert_safe_target(root_path, &target)?;
    let is_dir = fs::symlink_metadata(&target)
        .map(|meta| meta.file_type().is_dir())
        .unwrap_or(false);
    if is_dir {
        fs::remove_dir_all(&target).map_err(|err| CleanError(py_os_error(&err, &target_str)))
    } else {
        fs::remove_file(&target).map_err(|err| CleanError(py_os_error(&err, &target_str)))
    }
}

/// Build a clean plan; with `apply=true` actually remove each selected artifact (guarded).
pub fn build_clean_plan(scan: ScanResult, root: &str, apply: bool) -> CleanPlan {
    let mut plan = CleanPlan {
        scan,
        apply,
        root: root.to_string(),
        results: Vec::new(),
    };
    if !apply {
        return plan;
    }
    for index in 0..plan.scan.items.len() {
        let item = plan.scan.items[index].clone();
        match remove_item(root, &item) {
            Ok(()) => plan.results.push(RemovedItem {
                index,
                status: "removed".to_string(),
                error: None,
            }),
            Err(err) => plan.results.push(RemovedItem {
                index,
                status: "failed".to_string(),
                error: Some(err.0),
            }),
        }
    }
    plan
}

/// JSON helper: `clean` report adds `command`, `status` and optional `error` to an item dict.
pub fn clean_item_json(plan: &CleanPlan, index: usize) -> JsonValue {
    let item = &plan.scan.items[index];
    let (status, error) = plan.status_of(index);
    let mut entries = match item.to_json() {
        JsonValue::Object(entries) => entries,
        other => return other,
    };
    entries.push((
        "command".to_string(),
        JsonValue::Str(plan.command_for(item)),
    ));
    entries.push(("status".to_string(), JsonValue::Str(status.to_string())));
    if let Some(err) = error {
        if !err.is_empty() {
            entries.push(("error".to_string(), JsonValue::Str(err.to_string())));
        }
    }
    JsonValue::Object(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isotime::parse_iso_datetime;
    use crate::scan::{scan_path, ScanOptions};

    const NOW_EPOCH: f64 = 1798570800.0;

    fn now() -> crate::isotime::ParsedNow {
        parse_iso_datetime("2026-12-30T04:00:00+09:00").unwrap()
    }

    struct TempTree {
        path: PathBuf,
    }

    impl TempTree {
        fn new(tag: &str) -> TempTree {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "uvcs_clean_{}_{}_{}",
                std::process::id(),
                tag,
                n
            ));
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
                let _ = std::process::Command::new("touch")
                    .arg("-d")
                    .arg(format!("@{}", secs))
                    .arg(&path)
                    .status();
            }
            path
        }
        fn sync_dir_mtimes(&self) {
            fn rec(dir: &Path) {
                let mut children = Vec::new();
                let mut newest: Option<f64> = None;
                if let Ok(rd) = fs::read_dir(dir) {
                    for e in rd.flatten() {
                        let p = e.path();
                        if p.is_dir() {
                            rec(&p);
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
                    let _ = std::process::Command::new("touch")
                        .arg("-d")
                        .arg(format!("@{}", t.floor() as i64))
                        .arg(dir)
                        .status();
                }
            }
            rec(&self.path);
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn fixture_tree(tree: &TempTree) {
        tree.make_file("api/.venv/lib/site.py", 100, Some(2.0));
        tree.make_file("api/.venv/bin/python", 50, Some(2.0));
        tree.make_file("api/.coverage", 30, Some(2.0));
        tree.make_file("api/__pycache__/m.pyc", 20, Some(2.0));
        tree.make_file("api/src/main.py", 10, Some(2.0));
        tree.make_file("web/node_modules/pkg/index.js", 70, Some(2.0));
        tree.sync_dir_mtimes();
    }

    fn scan_tree(tree: &TempTree) -> ScanResult {
        scan_path(&ScanOptions {
            root: tree.path().to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        })
        .unwrap()
    }

    fn make_item(path: &str, kind: &str) -> ArtifactItem {
        ArtifactItem {
            path: path.to_string(),
            name: Path::new(path)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            project: "(root)".to_string(),
            category: "python-cache".to_string(),
            safety: "safe".to_string(),
            bytes: 10,
            files: 1,
            last_modified: NOW_EPOCH,
            stale_days: 1,
            advice: "recreate it".to_string(),
            kind: kind.to_string(),
        }
    }

    #[test]
    fn dry_run_plans_without_deleting() {
        let tree = TempTree::new("dry");
        fixture_tree(&tree);
        let result = scan_tree(&tree);
        let root = tree.path().to_string_lossy().into_owned();
        let plan = build_clean_plan(result.clone(), &root, false);
        assert!(!plan.apply);
        assert!(plan.results.is_empty());
        assert!(plan.removed().is_empty());
        assert!(plan.failed().is_empty());
        assert_eq!(plan.freed_bytes(), 0);
        for (idx, item) in result.items.iter().enumerate() {
            assert_eq!(plan.status_of(idx).0, "planned");
            let _ = item;
        }
        assert!(tree.path().join("api/.venv/lib/site.py").exists());
        assert!(tree.path().join("api/.coverage").exists());
        assert!(tree.path().join("web/node_modules/pkg/index.js").exists());
        assert!(tree.path().join("api/src/main.py").exists());
    }

    #[test]
    fn apply_removes_only_selected_artifacts() {
        let tree = TempTree::new("apply");
        fixture_tree(&tree);
        let result = scan_tree(&tree);
        let root = tree.path().to_string_lossy().into_owned();
        let plan = build_clean_plan(result.clone(), &root, true);
        assert!(plan.failed().is_empty());
        assert_eq!(plan.removed().len(), result.items.len());
        assert_eq!(plan.removed().len(), 4);
        assert_eq!(plan.freed_bytes(), result.total_bytes());
        assert_eq!(plan.freed_bytes(), 270);
        for rel in [
            "api/.venv",
            "api/.coverage",
            "api/__pycache__",
            "web/node_modules",
        ] {
            assert!(!tree.path().join(rel).exists(), "{rel} still exists");
        }
        assert!(tree.path().join("api/src/main.py").exists());
        assert!(tree.path().join("api").is_dir());
        assert!(tree.path().join("web").is_dir());
        assert!(scan_tree(&tree).items.is_empty());
    }

    #[test]
    fn apply_with_filters_keeps_unselected() {
        let tree = TempTree::new("filtered");
        fixture_tree(&tree);
        let root = tree.path().to_string_lossy().into_owned();
        let result = scan_path(&ScanOptions {
            root: root.clone(),
            categories: vec!["node".to_string()],
            now: Some(now()),
            ..ScanOptions::default()
        })
        .unwrap();
        let plan = build_clean_plan(result, &root, true);
        let removed_paths: Vec<&str> = plan
            .removed()
            .iter()
            .map(|r| plan.scan.items[r.index].path.as_str())
            .collect();
        assert_eq!(removed_paths, vec!["web/node_modules"]);
        assert!(!tree.path().join("web/node_modules").exists());
        assert!(tree.path().join("api/.venv/lib/site.py").exists());
    }

    #[test]
    fn apply_with_no_items() {
        let tree = TempTree::new("noitems");
        let result = scan_tree(&tree);
        let root = tree.path().to_string_lossy().into_owned();
        let plan = build_clean_plan(result, &root, true);
        assert!(plan.results.is_empty());
        assert_eq!(plan.freed_bytes(), 0);
    }

    #[test]
    fn apply_does_not_follow_symlink_inside_removed_dir() {
        let tree = TempTree::new("inner_symlink");
        tree.make_file("outside/keep.txt", 50, None);
        tree.make_file("root/node_modules/pkg/a.js", 10, Some(1.0));
        std::os::unix::fs::symlink(
            tree.path().join("outside"),
            tree.path().join("root/node_modules/escape"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            tree.path().join("outside/keep.txt"),
            tree.path().join("root/node_modules/escape_file"),
        )
        .unwrap();
        tree.sync_dir_mtimes();
        let root = tree.path().join("root").to_string_lossy().into_owned();
        let result = scan_path(&ScanOptions {
            root: root.clone(),
            now: Some(now()),
            ..ScanOptions::default()
        })
        .unwrap();
        let plan = build_clean_plan(result, &root, true);
        assert!(plan.failed().is_empty());
        assert!(!tree.path().join("root/node_modules").exists());
        assert!(tree.path().join("outside/keep.txt").exists());
        assert_eq!(
            fs::metadata(tree.path().join("outside/keep.txt"))
                .unwrap()
                .len(),
            50
        );
    }

    #[test]
    fn remove_item_rejects_escaping_paths() {
        let tree = TempTree::new("escape");
        tree.make_file("outside/file.txt", 10, None);
        let root = tree.path().join("root");
        fs::create_dir_all(&root).unwrap();
        for bad in [
            "../outside",
            "api/../../outside",
            "/etc/passwd",
            ".",
            "",
            "a/../b",
        ] {
            let err = remove_item(&root.to_string_lossy(), &make_item(bad, "dir")).unwrap_err();
            let _ = err;
        }
        assert!(tree.path().join("outside/file.txt").exists());
    }

    #[test]
    fn remove_item_rejects_symlink_target() {
        let tree = TempTree::new("target_symlink");
        tree.make_file("outside/precious.txt", 10, None);
        let root = tree.path().join("root");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(tree.path().join("outside"), root.join("node_modules")).unwrap();
        let err =
            remove_item(&root.to_string_lossy(), &make_item("node_modules", "dir")).unwrap_err();
        assert!(err.0.contains("symlink"), "{err}");
        assert!(tree.path().join("outside/precious.txt").exists());
        assert!(fs::symlink_metadata(root.join("node_modules"))
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    fn remove_item_rejects_symlinked_parent() {
        let tree = TempTree::new("parent_symlink");
        tree.make_file("outside/node_modules/x.js", 10, None);
        let root = tree.path().join("root");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(tree.path().join("outside"), root.join("linked")).unwrap();
        let err = remove_item(
            &root.to_string_lossy(),
            &make_item("linked/node_modules", "dir"),
        )
        .unwrap_err();
        assert!(err.0.contains("outside"), "{err}");
        assert!(tree.path().join("outside/node_modules/x.js").exists());
    }

    #[test]
    fn assert_safe_target_rejects_root_itself() {
        let tree = TempTree::new("rootself");
        let root = tree.path();
        let err = assert_safe_target(root, root).unwrap_err();
        assert!(err.0.contains("scan root"), "{err}");
    }

    #[test]
    fn assert_safe_target_accepts_nested_target() {
        let tree = TempTree::new("nested");
        let target = tree.path().join("a/b");
        fs::create_dir_all(&target).unwrap();
        assert!(assert_safe_target(tree.path(), &target).is_ok());
    }

    #[test]
    fn remove_item_missing_target_raises_clean_error() {
        let tree = TempTree::new("missing");
        assert!(remove_item(
            &tree.path().to_string_lossy(),
            &make_item("does-not-exist", "dir")
        )
        .is_err());
    }

    #[test]
    fn commands_and_joined_paths() {
        let tree = TempTree::new("commands");
        fixture_tree(&tree);
        let result = scan_tree(&tree);
        let root = tree.path().to_string_lossy().into_owned();
        let plan = build_clean_plan(result.clone(), "demo", false);
        let cmd = |p: &str| plan.command_for(result.items.iter().find(|i| i.path == p).unwrap());
        assert_eq!(cmd("api/.venv"), "rm -rf -- demo/api/.venv");
        let dot_plan = build_clean_plan(result.clone(), ".", false);
        assert!(dot_plan
            .command_for(&result.items[0])
            .starts_with("rm -rf -- ./"));
        let slash_plan = build_clean_plan(result.clone(), "demo/", false);
        assert_eq!(
            slash_plan.joined_path(&result.items[0]),
            format!("demo/{}", result.items[0].path)
        );
        assert_eq!(GLOBAL_CACHE_HINT, "uv cache clean");
        let _ = root;
    }

    #[test]
    fn command_quotes_paths_with_spaces() {
        let item = make_item("my project/.venv", "dir");
        let scan = ScanResult {
            root: "work dir".to_string(),
            generated_at: now(),
            items: vec![item],
            filters: crate::scan::Filters {
                min_mb: None,
                older_than_days: None,
                categories: None,
                max_depth: None,
                exclude: vec![],
            },
            scanned_dirs: 1,
            skipped_symlinks: 0,
            errors: vec![],
        };
        let plan = CleanPlan {
            scan,
            apply: false,
            root: "work dir".to_string(),
            results: vec![],
        };
        assert_eq!(
            plan.command_for(&plan.scan.items[0]),
            "rm -rf -- 'work dir/my project/.venv'"
        );
    }

    #[test]
    fn shlex_quote_cases() {
        assert_eq!(shlex_quote("demo/api/.venv"), "demo/api/.venv");
        assert_eq!(shlex_quote(""), "''");
        assert_eq!(shlex_quote("a b"), "'a b'");
        assert_eq!(shlex_quote("it's"), "'it'\"'\"'s'");
        assert_eq!(shlex_quote("@%+=:,./-_"), "@%+=:,./-_");
    }

    #[test]
    fn py_join_and_posix_normalisation() {
        assert_eq!(py_join("demo", "api/.venv"), "demo/api/.venv");
        assert_eq!(py_join("demo/", "api/.venv"), "demo/api/.venv");
        assert_eq!(py_join(".", "api/.venv"), "api/.venv");
        assert_eq!(py_join("", "api/.venv"), "api/.venv");
        assert_eq!(py_join("/", "x"), "/x");
        assert_eq!(py_join("demo", "/etc/passwd"), "/etc/passwd");
        assert_eq!(py_join("./demo//x", "a/./b"), "demo/x/a/b");
    }
}
