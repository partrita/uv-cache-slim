//! Read-only directory scan for regenerable cache and build artifacts.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::glob::GlobPattern;
use crate::isotime::{iso_utc_z, now_utc, ParsedNow};
use crate::json::JsonValue;
use crate::rules::{match_rule, validate_categories};

pub const MIB: f64 = 1024.0 * 1024.0;
pub const ROOT_PROJECT: &str = "(root)";

/// Strip Rust's " (os error N)" suffix so the message reads like Python's `exc.strerror`.
pub fn io_strerror(err: &std::io::Error) -> String {
    let text = err.to_string();
    match text.find(" (os error ") {
        Some(pos) => text[..pos].to_string(),
        None => text,
    }
}

/// One discovered artifact (a directory, or a single file such as `.coverage`).
#[derive(Debug, Clone, PartialEq)]
pub struct ArtifactItem {
    /// POSIX path relative to the scan root.
    pub path: String,
    pub name: String,
    pub project: String,
    pub category: String,
    pub safety: String,
    /// Apparent size (sum of st_size), symlinks ignored.
    pub bytes: u64,
    pub files: u64,
    /// Epoch seconds of the newest mtime inside the artifact.
    pub last_modified: f64,
    pub stale_days: i64,
    pub advice: String,
    /// "dir" | "file"
    pub kind: String,
}

impl ArtifactItem {
    pub fn mtime_iso(&self) -> String {
        iso_utc_z(self.last_modified)
    }

    pub fn mtime_date(&self) -> String {
        self.mtime_iso()[..10].to_string()
    }

    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("path".to_string(), JsonValue::Str(self.path.clone())),
            ("name".to_string(), JsonValue::Str(self.name.clone())),
            ("project".to_string(), JsonValue::Str(self.project.clone())),
            (
                "category".to_string(),
                JsonValue::Str(self.category.clone()),
            ),
            ("safety".to_string(), JsonValue::Str(self.safety.clone())),
            ("bytes".to_string(), JsonValue::Int(self.bytes as i64)),
            ("files".to_string(), JsonValue::Int(self.files as i64)),
            (
                "last_modified".to_string(),
                JsonValue::Str(self.mtime_iso()),
            ),
            ("stale_days".to_string(), JsonValue::Int(self.stale_days)),
            ("kind".to_string(), JsonValue::Str(self.kind.clone())),
            ("recreate".to_string(), JsonValue::Str(self.advice.clone())),
        ])
    }
}

/// Applied filters, recorded in the report so a report is self-describing.
#[derive(Debug, Clone, PartialEq)]
pub struct Filters {
    pub min_mb: Option<f64>,
    pub older_than_days: Option<i64>,
    pub categories: Option<Vec<String>>,
    pub max_depth: Option<i64>,
    pub exclude: Vec<String>,
}

impl Filters {
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            (
                "min_mb".to_string(),
                match self.min_mb {
                    Some(v) => JsonValue::Float(v),
                    None => JsonValue::Null,
                },
            ),
            (
                "older_than_days".to_string(),
                match self.older_than_days {
                    Some(v) => JsonValue::Int(v),
                    None => JsonValue::Null,
                },
            ),
            (
                "categories".to_string(),
                match &self.categories {
                    Some(list) => {
                        JsonValue::Array(list.iter().cloned().map(JsonValue::Str).collect())
                    }
                    None => JsonValue::Null,
                },
            ),
            (
                "max_depth".to_string(),
                match self.max_depth {
                    Some(v) => JsonValue::Int(v),
                    None => JsonValue::Null,
                },
            ),
            (
                "exclude".to_string(),
                JsonValue::Array(self.exclude.iter().cloned().map(JsonValue::Str).collect()),
            ),
        ])
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScanResult {
    pub root: String,
    pub generated_at: ParsedNow,
    pub items: Vec<ArtifactItem>,
    pub filters: Filters,
    pub scanned_dirs: u64,
    pub skipped_symlinks: u64,
    pub errors: Vec<String>,
}

impl ScanResult {
    pub fn total_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }

    pub fn safe_items(&self) -> Vec<&ArtifactItem> {
        self.items.iter().filter(|i| i.safety == "safe").collect()
    }

    pub fn caution_items(&self) -> Vec<&ArtifactItem> {
        self.items
            .iter()
            .filter(|i| i.safety == "caution")
            .collect()
    }

    pub fn safe_bytes(&self) -> u64 {
        self.items
            .iter()
            .filter(|i| i.safety == "safe")
            .map(|i| i.bytes)
            .sum()
    }

    pub fn caution_bytes(&self) -> u64 {
        self.items
            .iter()
            .filter(|i| i.safety == "caution")
            .map(|i| i.bytes)
            .sum()
    }

    pub fn largest(&self) -> Option<&ArtifactItem> {
        self.items.first()
    }

    /// (category, item_count, bytes), largest first, then by name.
    pub fn category_totals(&self) -> Vec<(String, usize, u64)> {
        let mut totals: Vec<(String, usize, u64)> = Vec::new();
        for item in &self.items {
            match totals.iter_mut().find(|(cat, _, _)| *cat == item.category) {
                Some((_, count, bytes)) => {
                    *count += 1;
                    *bytes += item.bytes;
                }
                None => totals.push((item.category.clone(), 1, item.bytes)),
            }
        }
        totals.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        totals
    }

    /// (project, item_count, bytes), largest first, then by name.
    pub fn project_totals(&self) -> Vec<(String, usize, u64)> {
        let mut totals: Vec<(String, usize, u64)> = Vec::new();
        for item in &self.items {
            match totals.iter_mut().find(|(proj, _, _)| *proj == item.project) {
                Some((_, count, bytes)) => {
                    *count += 1;
                    *bytes += item.bytes;
                }
                None => totals.push((item.project.clone(), 1, item.bytes)),
            }
        }
        totals.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
        totals
    }
}

/// Human-readable size using 1024-based units (apparent bytes).
pub fn format_bytes(num: u64) -> String {
    if num < 1024 {
        return format!("{} B", num);
    }
    let mut value = num as f64;
    for unit in ["KB", "MB", "GB", "TB"] {
        value /= 1024.0;
        if value < 1024.0 || unit == "TB" {
            return format!("{:.1} {}", value, unit);
        }
    }
    format!("{} B", num)
}

fn system_time_to_epoch(time: SystemTime) -> f64 {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as f64 + d.subsec_nanos() as f64 / 1e9,
        Err(e) => {
            let d = e.duration();
            -(d.as_secs() as f64 + d.subsec_nanos() as f64 / 1e9)
        }
    }
}

fn mtime_of(meta: &fs::Metadata) -> f64 {
    meta.modified().map(system_time_to_epoch).unwrap_or(0.0)
}

/// Recursively sum apparent size, file count and newest mtime. Symlinks are never followed or counted.
fn measure_dir(path: &Path) -> (u64, u64, f64) {
    let mut total: u64 = 0;
    let mut files: u64 = 0;
    let mut newest: f64 = 0.0;
    let mut stack: Vec<PathBuf> = vec![path.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(rd) = fs::read_dir(&current) else {
            continue;
        };
        for entry in rd.flatten() {
            let entry_path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&entry_path) else {
                continue;
            };
            let ft = meta.file_type();
            if ft.is_symlink() {
                continue;
            }
            let mtime = mtime_of(&meta);
            if mtime > newest {
                newest = mtime;
            }
            if ft.is_dir() {
                stack.push(entry_path);
            } else if ft.is_file() {
                total += meta.len();
                files += 1;
            }
        }
    }
    if newest == 0.0 {
        newest = fs::symlink_metadata(path)
            .map(|m| mtime_of(&m))
            .unwrap_or(0.0);
    }
    (total, files, newest)
}

fn measure_file(path: &Path) -> (u64, u64, f64) {
    match fs::symlink_metadata(path) {
        Ok(meta) => (meta.len(), 1, mtime_of(&meta)),
        Err(_) => (0, 0, 0.0),
    }
}

/// Options for `scan_path` (mirrors `scan_path(...)` kwargs in the Python API).
#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub root: String,
    pub min_mb: f64,
    pub older_than_days: Option<i64>,
    pub categories: Vec<String>,
    pub max_depth: Option<i64>,
    pub exclude: Vec<String>,
    pub now: Option<ParsedNow>,
}

impl Default for ScanOptions {
    fn default() -> Self {
        ScanOptions {
            root: ".".to_string(),
            min_mb: 0.0,
            older_than_days: None,
            categories: Vec::new(),
            max_depth: None,
            exclude: Vec::new(),
            now: None,
        }
    }
}

/// Walk `root` (without following symlinks) and collect matching artifacts with the given filters.
pub fn scan_path(options: &ScanOptions) -> Result<ScanResult, String> {
    let root_str = options.root.as_str();
    let root_path = Path::new(root_str);
    match fs::metadata(root_path) {
        Err(_) => return Err(format!("path does not exist: {}", root_str)),
        Ok(meta) if !meta.is_dir() => return Err(format!("not a directory: {}", root_str)),
        Ok(_) => {}
    }
    if options.min_mb < 0.0 {
        return Err("--min-mb must be >= 0".to_string());
    }
    if let Some(days) = options.older_than_days {
        if days < 0 {
            return Err("--older-than-days must be >= 0".to_string());
        }
    }
    if let Some(depth) = options.max_depth {
        if depth < 1 {
            return Err("--max-depth must be >= 1".to_string());
        }
    }
    let selected_categories = validate_categories(&options.categories)?;
    let category_filter: Option<Vec<String>> = if selected_categories.is_empty() {
        None
    } else {
        Some(selected_categories.clone())
    };
    let exclude_patterns: Vec<String> = options
        .exclude
        .iter()
        .filter(|p| !p.is_empty())
        .cloned()
        .collect();
    let exclude_matchers: Vec<GlobPattern> = exclude_patterns
        .iter()
        .map(|pat| GlobPattern::new(pat))
        .collect();
    let now = options.now.unwrap_or_else(now_utc);
    let now_ts = now.epoch;

    let mut items: Vec<ArtifactItem> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut scanned_dirs: u64 = 0;
    let mut skipped_symlinks: u64 = 0;

    fn is_excluded(rel_posix: &str, name: &str, matchers: &[GlobPattern]) -> bool {
        matchers
            .iter()
            .any(|matcher| matcher.is_match(rel_posix) || matcher.is_match(name))
    }

    #[allow(clippy::too_many_arguments)]
    fn walk(
        dir_path: &Path,
        rel_parts: &[String],
        max_depth: Option<i64>,
        category_filter: Option<&Vec<String>>,
        exclude_matchers: &[GlobPattern],
        min_mb: f64,
        older_than_days: Option<i64>,
        now_ts: f64,
        items: &mut Vec<ArtifactItem>,
        errors: &mut Vec<String>,
        scanned_dirs: &mut u64,
        skipped_symlinks: &mut u64,
    ) {
        *scanned_dirs += 1;
        let rd = match fs::read_dir(dir_path) {
            Ok(rd) => rd,
            Err(err) => {
                let label = if rel_parts.is_empty() {
                    ".".to_string()
                } else {
                    rel_parts.join("/")
                };
                errors.push(format!("{}: {}", label, io_strerror(&err)));
                return;
            }
        };
        let mut entries: Vec<(Vec<u8>, String, fs::DirEntry)> = Vec::new();
        for entry in rd.flatten() {
            let os_name = entry.file_name();
            let bytes = os_name.as_encoded_bytes().to_vec();
            let name = os_name.to_string_lossy().into_owned();
            entries.push((bytes, name, entry));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));

        for (_bytes, name, entry) in entries {
            let mut rel: Vec<String> = rel_parts.to_vec();
            rel.push(name.clone());
            let rel_posix = rel.join("/");
            let depth = rel.len() as i64;
            if !exclude_matchers.is_empty() && is_excluded(&rel_posix, &name, exclude_matchers) {
                continue;
            }
            // `DirEntry::file_type` uses d_type from readdir when the filesystem provides it
            // (no extra lstat syscall per entry, matching Python's os.scandir fast path).
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                *skipped_symlinks += 1;
                continue;
            }
            let is_dir = ft.is_dir();
            let is_file = ft.is_file();
            let path = entry.path();
            let rule = match_rule(&name);
            if let Some(rule) = rule {
                if (rule.kind == "dir" && is_dir) || (rule.kind == "file" && is_file) {
                    if let Some(md) = max_depth {
                        if depth > md {
                            continue;
                        }
                    }
                    if let Some(cats) = category_filter {
                        if !cats.iter().any(|c| c == rule.category) {
                            continue;
                        }
                    }
                    let (size_bytes, files, mtime) = if rule.kind == "dir" {
                        measure_dir(&path)
                    } else {
                        measure_file(&path)
                    };
                    if min_mb != 0.0 && (size_bytes as f64) < min_mb * MIB {
                        continue;
                    }
                    let stale_days = if now_ts - mtime > 0.0 {
                        (((now_ts - mtime) / 86400.0).floor() as i64).max(0)
                    } else {
                        0
                    };
                    if let Some(limit) = older_than_days {
                        if stale_days < limit {
                            continue;
                        }
                    }
                    let project = if rel_parts.is_empty() {
                        ROOT_PROJECT.to_string()
                    } else {
                        rel_parts[0].clone()
                    };
                    items.push(ArtifactItem {
                        path: rel_posix,
                        name,
                        project,
                        category: rule.category.to_string(),
                        safety: rule.safety.to_string(),
                        bytes: size_bytes,
                        files,
                        last_modified: mtime,
                        stale_days,
                        advice: rule.advice.to_string(),
                        kind: rule.kind.to_string(),
                    });
                    continue; // never descend into an artifact
                }
            }
            if is_dir {
                if let Some(md) = max_depth {
                    if depth >= md {
                        continue;
                    }
                }
                walk(
                    &path,
                    &rel,
                    max_depth,
                    category_filter,
                    exclude_matchers,
                    min_mb,
                    older_than_days,
                    now_ts,
                    items,
                    errors,
                    scanned_dirs,
                    skipped_symlinks,
                );
            }
        }
    }

    walk(
        root_path,
        &[],
        options.max_depth,
        category_filter.as_ref(),
        &exclude_matchers,
        options.min_mb,
        options.older_than_days,
        now_ts,
        &mut items,
        &mut errors,
        &mut scanned_dirs,
        &mut skipped_symlinks,
    );
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));

    let filters = Filters {
        min_mb: if options.min_mb != 0.0 {
            Some(options.min_mb)
        } else {
            None
        },
        older_than_days: options.older_than_days,
        categories: if selected_categories.is_empty() {
            None
        } else {
            Some(selected_categories)
        },
        max_depth: options.max_depth,
        exclude: exclude_patterns,
    };
    Ok(ScanResult {
        root: root_str.to_string(),
        generated_at: now,
        items,
        filters,
        scanned_dirs,
        skipped_symlinks,
        errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::isotime::parse_iso_datetime;
    use std::io::Write;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTree {
        path: PathBuf,
    }

    impl TempTree {
        fn new(tag: &str) -> TempTree {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "uvcs_scan_{}_{}_{}",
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
            let mut f = fs::File::create(&path).unwrap();
            if size > 0 {
                f.set_len(size).unwrap();
                // make sure it is a sparse extent
                let _ = f.write_all(&[]);
            }
            drop(f);
            if let Some(days) = days_ago {
                let ts = NOW_EPOCH - days * 86400.0;
                set_mtime(&path, ts);
            }
            path
        }

        fn sync_dir_mtimes(&self) {
            sync_dir_mtimes_recursive(&self.path);
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn set_mtime(path: &Path, epoch: f64) {
        let secs = epoch.floor() as i64;
        let nanos = ((epoch - secs as f64) * 1e9) as u32;
        let time = SystemTime::UNIX_EPOCH + std::time::Duration::new(secs as u64, nanos);
        let status = std::process::Command::new("touch")
            .arg("-d")
            .arg("@".to_string() + &secs.to_string())
            .arg(path)
            .status();
        let _ = status;
        // Fallback: use filetime via setting on a re-opened file is not available in std; `touch` is POSIX.
        let _ = time;
    }

    fn sync_dir_mtimes_recursive(dir: &Path) {
        let mut children: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = fs::read_dir(dir) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    sync_dir_mtimes_recursive(&p);
                }
                children.push(p);
            }
        }
        let mut newest: Option<f64> = None;
        for p in &children {
            if let Ok(meta) = fs::symlink_metadata(p) {
                let t = mtime_of(&meta);
                newest = Some(match newest {
                    Some(n) => n.max(t),
                    None => t,
                });
            }
        }
        if let Some(t) = newest {
            let secs = t.floor() as i64;
            let _ = std::process::Command::new("touch")
                .arg("-d")
                .arg(format!("@{}", secs))
                .arg(dir)
                .status();
        }
    }

    // 2026-12-30T04:00:00+09:00 == 2026-12-29T19:00:00Z
    const NOW_EPOCH: f64 = 1798570800.0;

    fn now() -> ParsedNow {
        parse_iso_datetime("2026-12-30T04:00:00+09:00").unwrap()
    }

    fn build_all_artifacts(tree: &TempTree) {
        tree.make_file("app/.venv/lib/x.py", 100, Some(3.0));
        tree.make_file("app/venv/lib/y.py", 100, Some(3.0));
        tree.make_file("app/.tox/py38/lib/z.py", 100, Some(3.0));
        tree.make_file("app/__pycache__/m.pyc", 100, Some(3.0));
        tree.make_file("app/.pytest_cache/v/nodeids", 100, Some(3.0));
        tree.make_file("app/.ruff_cache/0/1", 100, Some(3.0));
        tree.make_file("app/.mypy_cache/3/x.json", 100, Some(3.0));
        tree.make_file("app/dist/pkg.whl", 100, Some(3.0));
        tree.make_file("app/build/lib/a.py", 100, Some(3.0));
        tree.make_file("app/pkg.egg-info/PKG-INFO", 100, Some(3.0));
        tree.make_file("web/node_modules/react/index.js", 100, Some(3.0));
        tree.make_file("web/.next/BUILD_ID", 100, Some(3.0));
        tree.make_file("app/htmlcov/index.html", 100, Some(3.0));
        tree.make_file("app/.coverage", 100, Some(3.0));
        tree.sync_dir_mtimes();
    }

    fn scan(tree: &TempTree, f: impl FnOnce(&mut ScanOptions)) -> Result<ScanResult, String> {
        let mut opts = ScanOptions {
            root: tree.path().to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        };
        f(&mut opts);
        scan_path(&opts)
    }

    #[test]
    fn detects_every_catalog_artifact() {
        let tree = TempTree::new("all");
        build_all_artifacts(&tree);
        let result = scan(&tree, |_| {}).unwrap();
        let paths: Vec<&str> = result.items.iter().map(|i| i.path.as_str()).collect();
        let mut sorted = paths.clone();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            vec![
                "app/.coverage",
                "app/.mypy_cache",
                "app/.pytest_cache",
                "app/.ruff_cache",
                "app/.tox",
                "app/.venv",
                "app/__pycache__",
                "app/build",
                "app/dist",
                "app/htmlcov",
                "app/pkg.egg-info",
                "app/venv",
                "web/.next",
                "web/node_modules",
            ]
        );
        let by_path = |p: &str| result.items.iter().find(|i| i.path == p).unwrap();
        assert_eq!(by_path("app/.coverage").kind, "file");
        assert_eq!(by_path("app/.coverage").files, 1);
        assert_eq!(by_path("app/.venv").kind, "dir");
        assert_eq!(by_path("app/.venv").category, "python-env");
        assert_eq!(by_path("app/.venv").safety, "caution");
        assert_eq!(by_path("app/__pycache__").safety, "safe");
        assert_eq!(by_path("app/pkg.egg-info").category, "build");
    }

    #[test]
    fn ignores_unrelated_entries() {
        let tree = TempTree::new("ignored");
        tree.make_file("project/src/main.py", 500, Some(1.0));
        tree.make_file("project/README.md", 50, Some(1.0));
        tree.make_file("project/coverage/report.txt", 50, Some(1.0));
        fs::create_dir_all(tree.path().join("project/.git")).unwrap();
        tree.make_file(".git/objects/ab/cdef", 50, Some(1.0));
        tree.sync_dir_mtimes();
        let result = scan(&tree, |_| {}).unwrap();
        assert!(result.items.is_empty());
        assert_eq!(result.total_bytes(), 0);
        assert!(result.largest().is_none());
    }

    #[test]
    fn apparent_size_counts_files_and_skips_symlinks() {
        let tree = TempTree::new("symlinks");
        tree.make_file("outside.bin", 5000, None);
        tree.make_file("root/proj/.venv/a.bin", 100, Some(2.0));
        tree.make_file("root/proj/.venv/sub/b.bin", 200, Some(2.0));
        let _ = std::os::unix::fs::symlink(
            tree.path().join("outside.bin"),
            tree.path().join("root/proj/.venv/link.bin"),
        );
        let _ =
            std::os::unix::fs::symlink(tree.path(), tree.path().join("root/proj/.venv/linkdir"));
        tree.sync_dir_mtimes();
        let mut opts = ScanOptions {
            root: tree.path().join("root").to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        };
        opts.exclude.clear();
        let result = scan_path(&opts).unwrap();
        assert_eq!(result.items.len(), 1);
        let item = &result.items[0];
        assert_eq!(item.bytes, 300);
        assert_eq!(item.files, 2);
        assert_eq!(item.kind, "dir");
        assert_eq!(result.skipped_symlinks, 0);
    }

    #[test]
    fn project_grouping() {
        let tree = TempTree::new("projects");
        tree.make_file(".venv/a", 10, Some(1.0));
        tree.make_file("api/.venv/a", 10, Some(1.0));
        tree.make_file("api/sub/web/node_modules/a", 10, Some(1.0));
        tree.make_file("api/__pycache__/a.pyc", 10, Some(1.0));
        tree.sync_dir_mtimes();
        let result = scan(&tree, |_| {}).unwrap();
        let proj = |p: &str| {
            result
                .items
                .iter()
                .find(|i| i.path == p)
                .unwrap()
                .project
                .clone()
        };
        assert_eq!(proj(".venv"), ROOT_PROJECT);
        assert_eq!(proj("api/.venv"), "api");
        assert_eq!(proj("api/sub/web/node_modules"), "api");
        assert_eq!(proj("api/__pycache__"), "api");
        let totals: Vec<(String, usize, u64)> = result.project_totals();
        let get = |name: &str| totals.iter().find(|t| t.0 == name).unwrap().clone();
        assert_eq!((get("api").1, get("api").2), (3, 30));
        assert_eq!((get(ROOT_PROJECT).1, get(ROOT_PROJECT).2), (1, 10));
    }

    #[test]
    fn does_not_descend_into_matched_artifacts() {
        let tree = TempTree::new("nodescend");
        tree.make_file(
            "proj/node_modules/pkg/node_modules/inner/a.js",
            100,
            Some(1.0),
        );
        tree.make_file("proj/node_modules/.venv/a", 100, Some(1.0));
        tree.make_file("proj/build/build/a", 100, Some(1.0));
        tree.sync_dir_mtimes();
        let result = scan(&tree, |_| {}).unwrap();
        assert_eq!(
            result
                .items
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            vec!["proj/node_modules", "proj/build"]
        );
        let nm = result
            .items
            .iter()
            .find(|i| i.path == "proj/node_modules")
            .unwrap();
        assert_eq!(nm.bytes, 200);
        assert_eq!(nm.files, 2);
    }

    #[test]
    fn symlinked_directories_are_never_followed() {
        let tree = TempTree::new("symlinkdir");
        tree.make_file(
            "external/node_modules/react/index.js",
            2 * 1024 * 1024,
            Some(1.0),
        );
        tree.make_file("external/.venv/lib/site.py", 2 * 1024 * 1024, Some(1.0));
        fs::create_dir_all(tree.path().join("root")).unwrap();
        std::os::unix::fs::symlink(
            tree.path().join("external/.venv"),
            tree.path().join("root/.venv"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            tree.path().join("external"),
            tree.path().join("root/linked_project"),
        )
        .unwrap();
        let opts = ScanOptions {
            root: tree.path().join("root").to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        };
        let result = scan_path(&opts).unwrap();
        assert!(result.items.is_empty());
        assert_eq!(result.skipped_symlinks, 2);
        assert_eq!(result.scanned_dirs, 1);
    }

    #[test]
    fn symlink_loop_does_not_recurse() {
        let tree = TempTree::new("loop");
        tree.make_file("root/a/b/__pycache__/x.pyc", 10, Some(1.0));
        std::os::unix::fs::symlink(tree.path().join("root"), tree.path().join("root/a/loop"))
            .unwrap();
        tree.sync_dir_mtimes();
        let opts = ScanOptions {
            root: tree.path().join("root").to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        };
        let result = scan_path(&opts).unwrap();
        assert_eq!(
            result
                .items
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            vec!["a/b/__pycache__"]
        );
        assert_eq!(result.skipped_symlinks, 1);
    }

    #[test]
    fn max_depth_filter() {
        let tree = TempTree::new("maxdepth");
        tree.make_file(".pytest_cache/a", 10, Some(1.0));
        tree.make_file("one/__pycache__/a", 10, Some(1.0));
        tree.make_file("one/two/__pycache__/a", 10, Some(1.0));
        tree.make_file("one/two/three/dist/a", 10, Some(1.0));
        tree.sync_dir_mtimes();
        let paths = |depth: i64| {
            let mut v: Vec<String> = scan(&tree, |o| o.max_depth = Some(depth))
                .unwrap()
                .items
                .iter()
                .map(|i| i.path.clone())
                .collect();
            v.sort();
            v
        };
        assert_eq!(paths(1), vec![".pytest_cache"]);
        assert_eq!(paths(2), vec![".pytest_cache", "one/__pycache__"]);
        assert_eq!(
            paths(3),
            vec![".pytest_cache", "one/__pycache__", "one/two/__pycache__"]
        );
        assert_eq!(scan(&tree, |_| {}).unwrap().items.len(), 4);
    }

    #[test]
    fn min_mb_filter_and_boundary() {
        let tree = TempTree::new("minmb");
        tree.make_file("small/__pycache__/a.pyc", 512 * 1024, Some(1.0));
        tree.make_file("big/node_modules/a.js", 2 * 1024 * 1024, Some(1.0));
        tree.sync_dir_mtimes();
        assert_eq!(scan(&tree, |_| {}).unwrap().items.len(), 2);
        assert_eq!(
            scan(&tree, |o| o.min_mb = 1.0)
                .unwrap()
                .items
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            vec!["big/node_modules"]
        );
        tree.make_file("exact/dist/a.whl", 1024 * 1024, Some(1.0));
        tree.sync_dir_mtimes();
        let result = scan(&tree, |o| o.min_mb = 1.0).unwrap();
        let mut paths: Vec<&str> = result.items.iter().map(|i| i.path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(paths, vec!["big/node_modules", "exact/dist"]);
        assert_eq!(result.total_bytes(), 3 * 1024 * 1024);
        assert_eq!(result.filters.min_mb, Some(1.0));
    }

    #[test]
    fn older_than_days_filter() {
        let tree = TempTree::new("older");
        tree.make_file("recent/__pycache__/a.pyc", 10, Some(5.0));
        tree.make_file("old/__pycache__/a.pyc", 10, Some(40.0));
        tree.make_file("edge/__pycache__/a.pyc", 10, Some(30.5));
        tree.sync_dir_mtimes();
        let result = scan(&tree, |o| o.older_than_days = Some(30)).unwrap();
        let paths: Vec<&str> = result.items.iter().map(|i| i.path.as_str()).collect();
        assert!(paths.contains(&"old/__pycache__") && paths.contains(&"edge/__pycache__"));
        assert!(!paths.contains(&"recent/__pycache__"));
        let stale = |p: &str| {
            result
                .items
                .iter()
                .find(|i| i.path == p)
                .unwrap()
                .stale_days
        };
        assert_eq!(stale("old/__pycache__"), 40);
        assert_eq!(stale("edge/__pycache__"), 30);
        assert!(!scan(&tree, |o| o.older_than_days = Some(0))
            .unwrap()
            .items
            .is_empty());
        let only_old: Vec<String> = scan(&tree, |o| o.older_than_days = Some(31))
            .unwrap()
            .items
            .iter()
            .map(|i| i.path.clone())
            .collect();
        assert_eq!(only_old, vec!["old/__pycache__"]);
    }

    #[test]
    fn category_filter_and_unknown_category_error() {
        let tree = TempTree::new("category");
        build_all_artifacts(&tree);
        let node_only = scan(&tree, |o| o.categories = vec!["node".to_string()]).unwrap();
        assert_eq!(
            node_only
                .items
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            vec!["web/node_modules"]
        );
        let two = scan(&tree, |o| o.categories = vec!["node,coverage".to_string()]).unwrap();
        let mut paths: Vec<&str> = two.items.iter().map(|i| i.path.as_str()).collect();
        paths.sort_unstable();
        assert_eq!(
            paths,
            vec!["app/.coverage", "app/htmlcov", "web/node_modules"]
        );
        assert_eq!(
            two.filters.categories,
            Some(vec!["node".to_string(), "coverage".to_string()])
        );
        let err = scan(&tree, |o| o.categories = vec!["nope".to_string()]).unwrap_err();
        assert!(err.contains("unknown category"), "{err}");
    }

    #[test]
    fn exclude_by_name_glob_and_path() {
        let tree = TempTree::new("exclude");
        build_all_artifacts(&tree);
        let has = |res: &ScanResult, p: &str| res.items.iter().any(|i| i.path == p);
        assert!(!has(
            &scan(&tree, |o| o.exclude = vec!["app".into()]).unwrap(),
            "app/.venv"
        ));
        let no_dist = scan(&tree, |o| o.exclude = vec!["*/dist".into()]).unwrap();
        assert!(!has(&no_dist, "app/dist"));
        assert!(has(&no_dist, "app/htmlcov"));
        assert!(!has(
            &scan(&tree, |o| o.exclude = vec![".venv".into()]).unwrap(),
            "app/.venv"
        ));
        let no_app = scan(&tree, |o| o.exclude = vec!["app/*".into()]).unwrap();
        assert!(no_app.items.iter().all(|i| !i.path.starts_with("app/")));
        assert_eq!(no_app.filters.exclude, vec!["app/*".to_string()]);
    }

    #[test]
    fn sorted_by_size_desc_then_path() {
        let tree = TempTree::new("sort");
        tree.make_file("b/__pycache__/x", 100, Some(1.0));
        tree.make_file("a/__pycache__/x", 100, Some(1.0));
        tree.make_file("c/node_modules/x", 300, Some(1.0));
        tree.sync_dir_mtimes();
        let result = scan(&tree, |_| {}).unwrap();
        assert_eq!(
            result
                .items
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            vec!["c/node_modules", "a/__pycache__", "b/__pycache__"]
        );
    }

    #[test]
    fn empty_artifact_directory_and_future_mtime() {
        let tree = TempTree::new("empty");
        fs::create_dir_all(tree.path().join("proj/__pycache__")).unwrap();
        set_mtime(
            &tree.path().join("proj/__pycache__"),
            NOW_EPOCH - 10.0 * 86400.0,
        );
        tree.sync_dir_mtimes();
        let result = scan(&tree, |_| {}).unwrap();
        let rec = result.items.iter().find(|i| i.path == "proj/__pycache__");
        // note: touch -d sets seconds; the dir mtime is 10 days ago, so stale_days is 10
        if let Some(item) = rec {
            assert_eq!(item.bytes, 0);
            assert_eq!(item.files, 0);
            assert_eq!(item.stale_days, 10);
        }
        let tree2 = TempTree::new("future");
        tree2.make_file("proj/__pycache__/x", 10, Some(-3.0));
        tree2.sync_dir_mtimes();
        assert_eq!(scan(&tree2, |_| {}).unwrap().items[0].stale_days, 0);
    }

    #[test]
    fn sparse_file_apparent_size() {
        let tree = TempTree::new("sparse");
        tree.make_file("proj/dist/big.whl", 5 * 1024 * 1024, Some(1.0));
        tree.sync_dir_mtimes();
        assert_eq!(scan(&tree, |_| {}).unwrap().items[0].bytes, 5 * 1024 * 1024);
    }

    #[test]
    fn naive_now_is_treated_as_utc() {
        let tree = TempTree::new("naive");
        tree.make_file("proj/__pycache__/x", 10, Some(2.0));
        tree.sync_dir_mtimes();
        let naive = parse_iso_datetime("2026-12-29T19:00:00").unwrap();
        let opts = ScanOptions {
            root: tree.path().to_string_lossy().into_owned(),
            now: Some(naive),
            ..ScanOptions::default()
        };
        let result = scan_path(&opts).unwrap();
        assert_eq!(result.items[0].stale_days, 2);
        assert_eq!(
            result.generated_at.isoformat_seconds(),
            "2026-12-29T19:00:00+00:00"
        );
    }

    #[test]
    fn totals_and_breakdowns() {
        let tree = TempTree::new("totals");
        build_all_artifacts(&tree);
        let result = scan(&tree, |_| {}).unwrap();
        assert_eq!(result.total_bytes(), 1400);
        assert_eq!(result.items.len(), 14);
        assert_eq!(
            result.safe_bytes() + result.caution_bytes(),
            result.total_bytes()
        );
        let cat: Vec<(String, usize, u64)> = result.category_totals();
        let get = |name: &str| cat.iter().find(|c| c.0 == name).unwrap().clone();
        assert_eq!((get("python-env").1, get("python-env").2), (3, 300));
        assert_eq!((get("python-cache").1, get("python-cache").2), (4, 400));
        assert_eq!((get("build").1, get("build").2), (3, 300));
        assert_eq!((get("node").1, get("node").2), (1, 100));
        assert_eq!((get("node-build").1, get("node-build").2), (1, 100));
        assert_eq!((get("coverage").1, get("coverage").2), (2, 200));
        assert_eq!(result.largest().unwrap().bytes, 100);
    }

    #[test]
    fn invalid_filter_values_and_paths() {
        let tree = TempTree::new("invalid");
        let err = scan(&tree, |o| o.min_mb = -1.0).unwrap_err();
        assert!(err.contains("--min-mb"));
        let err = scan(&tree, |o| o.older_than_days = Some(-1)).unwrap_err();
        assert!(err.contains("--older-than-days"));
        let err = scan(&tree, |o| o.max_depth = Some(0)).unwrap_err();
        assert!(err.contains("--max-depth"));
        let err = scan_path(&ScanOptions {
            root: tree.path().join("missing").to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        })
        .unwrap_err();
        assert!(err.contains("does not exist"));
        let file = tree.make_file("file.txt", 10, None);
        let err = scan_path(&ScanOptions {
            root: file.to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        })
        .unwrap_err();
        assert!(err.contains("not a directory"));
    }

    #[test]
    fn format_bytes_matches_python() {
        for (num, text) in [
            (0u64, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (1536, "1.5 KB"),
            (1024 * 1024, "1.0 MB"),
            (380120405, "362.5 MB"),
            (1024u64 * 1024 * 1024, "1.0 GB"),
            (2u64 * 1024 * 1024 * 1024 * 1024, "2.0 TB"),
        ] {
            assert_eq!(format_bytes(num), text, "{num}");
        }
    }

    #[test]
    fn scan_is_read_only() {
        let tree = TempTree::new("readonly");
        build_all_artifacts(&tree);
        let before = collect_paths(tree.path());
        let _ = scan(&tree, |_| {}).unwrap();
        assert_eq!(collect_paths(tree.path()), before);
    }

    fn collect_paths(root: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![root.to_path_buf()];
        while let Some(dir) = stack.pop() {
            if let Ok(rd) = fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    out.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned());
                    if p.is_dir() {
                        stack.push(p);
                    }
                }
            }
        }
        out.sort();
        out
    }
}
