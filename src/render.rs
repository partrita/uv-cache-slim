//! Text, Markdown and JSON renderers for scan, clean and rules output.

use crate::clean::{clean_item_json, CleanPlan, GLOBAL_CACHE_HINT};
use crate::json::{self, JsonValue};
use crate::rules::{CATEGORIES, RULES, SAFETY_CAUTION, SAFETY_SAFE};
use crate::scan::{format_bytes, ArtifactItem, Filters, ScanResult};
use crate::TOOL_NAME;

pub const FORMATS: [&str; 3] = ["text", "json", "markdown"];

fn ljust(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        let mut out = text.to_string();
        out.push_str(&" ".repeat(width - len));
        out
    }
}

fn rjust(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        let mut out = " ".repeat(width - len);
        out.push_str(text);
        out
    }
}

/// Python `PurePosixPath(output).suffix` (lowercased).
fn suffix_lower(output: &str) -> String {
    let name = output.rsplit('/').next().unwrap_or(output);
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < name.len() => name[idx..].to_lowercase(),
        _ => String::new(),
    }
}

/// Infer the report format from an output file extension (default: text).
pub fn infer_format(output: Option<&str>) -> String {
    let Some(output) = output else {
        return "text".to_string();
    };
    if output.is_empty() {
        return "text".to_string();
    }
    let suffix = suffix_lower(output);
    if suffix == ".json" {
        return "json".to_string();
    }
    if suffix == ".md" || suffix == ".markdown" {
        return "markdown".to_string();
    }
    "text".to_string()
}

pub fn resolve_format(explicit: Option<&str>, output: Option<&str>) -> String {
    match explicit {
        Some(fmt) if !fmt.is_empty() => fmt.to_string(),
        _ => infer_format(output),
    }
}

/// Python `format(value, "g")` (6 significant digits, trailing zeros stripped).
pub fn py_g(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_string();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.to_string();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_string();
    }
    let exp = value.abs().log10().floor() as i32;
    if !(-4..6).contains(&exp) {
        let s = format!("{:.5e}", value);
        if let Some((mant, e)) = s.split_once('e') {
            let mut m = mant.to_string();
            if m.contains('.') {
                while m.ends_with('0') {
                    m.pop();
                }
                if m.ends_with('.') {
                    m.pop();
                }
            }
            let exp_num: i32 = e.parse().unwrap_or(0);
            let sign = if exp_num < 0 { '-' } else { '+' };
            return format!("{}e{}{:02}", m, sign, exp_num.abs());
        }
        return s;
    }
    let decimals = (5 - exp).max(0) as usize;
    let mut s = format!("{:.*}", decimals, value);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

fn filters_label(filters: &Filters) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(min_mb) = filters.min_mb {
        parts.push(format!("min_mb={}", py_g(min_mb)));
    }
    if let Some(days) = filters.older_than_days {
        parts.push(format!("older_than_days={}", days));
    }
    if let Some(cats) = &filters.categories {
        if !cats.is_empty() {
            parts.push(format!("categories={}", cats.join(",")));
        }
    }
    if let Some(max_depth) = filters.max_depth {
        parts.push(format!("max_depth={}", max_depth));
    }
    if !filters.exclude.is_empty() {
        parts.push(format!("exclude={}", filters.exclude.join(",")));
    }
    if parts.is_empty() {
        "none".to_string()
    } else {
        parts.join(" ")
    }
}

fn summary_json(result: &ScanResult) -> JsonValue {
    let largest = match result.largest() {
        Some(item) => JsonValue::Object(vec![
            ("path".to_string(), JsonValue::Str(item.path.clone())),
            ("bytes".to_string(), JsonValue::Int(item.bytes as i64)),
            ("size".to_string(), JsonValue::Str(format_bytes(item.bytes))),
        ]),
        None => JsonValue::Null,
    };
    JsonValue::Object(vec![
        (
            "items".to_string(),
            JsonValue::Int(result.items.len() as i64),
        ),
        (
            "total_bytes".to_string(),
            JsonValue::Int(result.total_bytes() as i64),
        ),
        (
            "total".to_string(),
            JsonValue::Str(format_bytes(result.total_bytes())),
        ),
        (
            "safe_bytes".to_string(),
            JsonValue::Int(result.safe_bytes() as i64),
        ),
        (
            "safe_items".to_string(),
            JsonValue::Int(result.safe_items().len() as i64),
        ),
        (
            "caution_bytes".to_string(),
            JsonValue::Int(result.caution_bytes() as i64),
        ),
        (
            "caution_items".to_string(),
            JsonValue::Int(result.caution_items().len() as i64),
        ),
        ("largest".to_string(), largest),
    ])
}

fn fold_warnings(result: &ScanResult) -> Vec<String> {
    let mut lines: Vec<String> = result
        .errors
        .iter()
        .map(|err| format!("unreadable: {}", err))
        .collect();
    if result.skipped_symlinks > 0 {
        lines.push(format!(
            "skipped {} symlink(s) (never followed)",
            result.skipped_symlinks
        ));
    }
    lines
}

fn by_category_json(result: &ScanResult) -> JsonValue {
    JsonValue::Array(
        result
            .category_totals()
            .into_iter()
            .map(|(cat, count, size)| {
                JsonValue::Object(vec![
                    ("category".to_string(), JsonValue::Str(cat)),
                    ("items".to_string(), JsonValue::Int(count as i64)),
                    ("bytes".to_string(), JsonValue::Int(size as i64)),
                    ("size".to_string(), JsonValue::Str(format_bytes(size))),
                ])
            })
            .collect(),
    )
}

fn by_project_json(result: &ScanResult) -> JsonValue {
    JsonValue::Array(
        result
            .project_totals()
            .into_iter()
            .map(|(proj, count, size)| {
                JsonValue::Object(vec![
                    ("project".to_string(), JsonValue::Str(proj)),
                    ("items".to_string(), JsonValue::Int(count as i64)),
                    ("bytes".to_string(), JsonValue::Int(size as i64)),
                    ("size".to_string(), JsonValue::Str(format_bytes(size))),
                ])
            })
            .collect(),
    )
}

pub fn render_scan(result: &ScanResult, version: &str, fmt: &str) -> String {
    if fmt == "json" {
        scan_json(result, version)
    } else if fmt == "markdown" {
        scan_markdown(result, version)
    } else {
        scan_text(result, version)
    }
}

fn scan_json(result: &ScanResult, version: &str) -> String {
    let payload = JsonValue::Object(vec![
        ("tool".to_string(), JsonValue::Str(TOOL_NAME.to_string())),
        ("version".to_string(), JsonValue::Str(version.to_string())),
        ("command".to_string(), JsonValue::Str("scan".to_string())),
        ("root".to_string(), JsonValue::Str(result.root.clone())),
        (
            "generated_at".to_string(),
            JsonValue::Str(result.generated_at.isoformat_seconds()),
        ),
        ("filters".to_string(), result.filters.to_json()),
        ("summary".to_string(), summary_json(result)),
        ("by_category".to_string(), by_category_json(result)),
        ("by_project".to_string(), by_project_json(result)),
        (
            "items".to_string(),
            JsonValue::Array(result.items.iter().map(|i| i.to_json()).collect()),
        ),
        (
            "scanned_dirs".to_string(),
            JsonValue::Int(result.scanned_dirs as i64),
        ),
        (
            "skipped_symlinks".to_string(),
            JsonValue::Int(result.skipped_symlinks as i64),
        ),
        (
            "errors".to_string(),
            JsonValue::Array(
                result
                    .errors
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect::<Vec<_>>(),
            ),
        ),
    ]);
    let mut out = json::dump_pretty(&payload);
    out.push('\n');
    out
}

fn item_table_rows(items: &[&ArtifactItem]) -> Vec<[String; 6]> {
    items
        .iter()
        .map(|item| {
            [
                format_bytes(item.bytes),
                item.mtime_date(),
                format!("{}d", item.stale_days),
                item.safety.clone(),
                item.category.clone(),
                item.path.clone(),
            ]
        })
        .collect()
}

fn scan_text(result: &ScanResult, version: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    out.push(format!(
        "{} {} — scan report (read-only)",
        TOOL_NAME, version
    ));
    out.push(format!("Root    : {}", result.root));
    out.push(format!(
        "Scanned : {}",
        result.generated_at.isoformat_seconds()
    ));
    out.push(format!("Filters : {}", filters_label(&result.filters)));
    out.push(String::new());
    // Summary
    out.push("Summary".to_string());
    out.push(format!("  Items                  : {}", result.items.len()));
    out.push(format!(
        "  Estimated reclaimable  : {}",
        format_bytes(result.total_bytes())
    ));
    out.push(format!(
        "    safe (auto-recreated): {} ({} items)",
        format_bytes(result.safe_bytes()),
        result.safe_items().len()
    ));
    out.push(format!(
        "    caution (rebuild)    : {} ({} items)",
        format_bytes(result.caution_bytes()),
        result.caution_items().len()
    ));
    if let Some(largest) = result.largest() {
        out.push(format!(
            "  Largest                : {} ({})",
            largest.path,
            format_bytes(largest.bytes)
        ));
    }
    out.push(String::new());
    if result.items.is_empty() {
        out.push("No regenerable cache artifacts matched.".to_string());
    } else {
        out.push("By category".to_string());
        let cat_rows: Vec<(String, String, String)> = result
            .category_totals()
            .into_iter()
            .map(|(cat, count, size)| (cat, format!("{} items", count), format_bytes(size)))
            .collect();
        let w0 = cat_rows
            .iter()
            .map(|r| r.0.chars().count())
            .max()
            .unwrap_or(0)
            .max("CATEGORY".len());
        let w1 = cat_rows
            .iter()
            .map(|r| r.1.chars().count())
            .max()
            .unwrap_or(0)
            .max("ITEMS".len());
        out.push(format!(
            "  {}  {}  {}",
            ljust("CATEGORY", w0),
            rjust("ITEMS", w1),
            rjust("SIZE", 9)
        ));
        for (cat, count, size) in &cat_rows {
            out.push(format!(
                "  {}  {}  {}",
                ljust(cat, w0),
                rjust(count, w1),
                rjust(size, 9)
            ));
        }
        out.push(String::new());
        out.push("By project".to_string());
        let proj_rows: Vec<(String, String, String)> = result
            .project_totals()
            .into_iter()
            .map(|(proj, count, size)| (proj, format!("{} items", count), format_bytes(size)))
            .collect();
        let w0 = proj_rows
            .iter()
            .map(|r| r.0.chars().count())
            .max()
            .unwrap_or(0)
            .max("PROJECT".len());
        let w1 = proj_rows
            .iter()
            .map(|r| r.1.chars().count())
            .max()
            .unwrap_or(0)
            .max("ITEMS".len());
        out.push(format!(
            "  {}  {}  {}",
            ljust("PROJECT", w0),
            rjust("ITEMS", w1),
            rjust("SIZE", 9)
        ));
        for (proj, count, size) in &proj_rows {
            out.push(format!(
                "  {}  {}  {}",
                ljust(proj, w0),
                rjust(count, w1),
                rjust(size, 9)
            ));
        }
        out.push(String::new());
        out.push("Items".to_string());
        let refs: Vec<&ArtifactItem> = result.items.iter().collect();
        let rows = item_table_rows(&refs);
        let headers = ["SIZE", "MODIFIED", "STALE", "SAFETY", "CATEGORY", "PATH"];
        let mut widths = [0usize; 5];
        for (i, width) in widths.iter_mut().enumerate() {
            let mut w = headers[i].len();
            for row in &rows {
                w = w.max(row[i].chars().count());
            }
            *width = w;
        }
        let header_cells: Vec<String> = (0..5).map(|i| ljust(headers[i], widths[i])).collect();
        out.push(format!("  {}  {}", header_cells.join("  "), headers[5]));
        for row in &rows {
            let cells: Vec<String> = (0..5).map(|i| ljust(&row[i], widths[i])).collect();
            out.push(format!("  {}  {}", cells.join("  "), row[5]));
        }
    }
    let warnings = fold_warnings(result);
    if !warnings.is_empty() {
        out.push(String::new());
        out.push("Warnings".to_string());
        for line in &warnings {
            out.push(format!("  {}", line));
        }
    }
    format!("{}\n", out.join("\n"))
}

fn scan_markdown(result: &ScanResult, _version: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    out.push("# uv-cache-slim scan report".to_string());
    out.push(String::new());
    out.push(format!(
        "**Root:** `{}` · **Scanned:** {} · read-only",
        result.root,
        result.generated_at.isoformat_seconds()
    ));
    out.push(format!("**Filters:** {}", filters_label(&result.filters)));
    out.push(String::new());
    out.push(format!(
        "> **Estimated reclaimable: {}** — {} item(s) · safe {} ({}) · caution {} ({})",
        format_bytes(result.total_bytes()),
        result.items.len(),
        format_bytes(result.safe_bytes()),
        result.safe_items().len(),
        format_bytes(result.caution_bytes()),
        result.caution_items().len()
    ));
    out.push(String::new());
    if result.items.is_empty() {
        out.push("No regenerable cache artifacts matched.".to_string());
        let warnings = fold_warnings(result);
        if !warnings.is_empty() {
            out.push(String::new());
            out.push("## Warnings".to_string());
            out.push(String::new());
            for line in &warnings {
                out.push(format!("- {}", line));
            }
        }
        return format!("{}\n", out.join("\n"));
    }
    if let Some(largest) = result.largest() {
        out.push(format!(
            "Largest item: `{}` ({})",
            largest.path,
            format_bytes(largest.bytes)
        ));
        out.push(String::new());
    }
    out.push("## By category".to_string());
    out.push(String::new());
    out.push("| Category | Items | Size |".to_string());
    out.push("|---|---:|---:|".to_string());
    for (cat, count, size) in result.category_totals() {
        out.push(format!("| {} | {} | {} |", cat, count, format_bytes(size)));
    }
    out.push(String::new());
    out.push("## By project".to_string());
    out.push(String::new());
    out.push("| Project | Items | Size |".to_string());
    out.push("|---|---:|---:|".to_string());
    for (proj, count, size) in result.project_totals() {
        out.push(format!("| {} | {} | {} |", proj, count, format_bytes(size)));
    }
    out.push(String::new());
    out.push("## Items".to_string());
    out.push(String::new());
    out.push("| Size | Modified | Stale | Safety | Category | Path | Recreate |".to_string());
    out.push("|---:|---|---:|---|---|---|---|".to_string());
    for item in &result.items {
        out.push(format!(
            "| {} | {} | {}d | {} | {} | `{}` | {} |",
            format_bytes(item.bytes),
            item.mtime_date(),
            item.stale_days,
            item.safety,
            item.category,
            item.path,
            item.advice
        ));
    }
    let warnings = fold_warnings(result);
    if !warnings.is_empty() {
        out.push(String::new());
        out.push("## Warnings".to_string());
        out.push(String::new());
        for line in &warnings {
            out.push(format!("- {}", line));
        }
    }
    format!("{}\n", out.join("\n"))
}

fn clean_json(plan: &CleanPlan, version: &str) -> String {
    let result = &plan.scan;
    let mut summary = match summary_json(result) {
        JsonValue::Object(entries) => entries,
        _ => Vec::new(),
    };
    summary.push(("dry_run".to_string(), JsonValue::Bool(!plan.apply)));
    summary.push((
        "removed".to_string(),
        JsonValue::Int(plan.removed().len() as i64),
    ));
    summary.push((
        "failed".to_string(),
        JsonValue::Int(plan.failed().len() as i64),
    ));
    summary.push((
        "freed_bytes".to_string(),
        JsonValue::Int(plan.freed_bytes() as i64),
    ));
    summary.push((
        "freed".to_string(),
        JsonValue::Str(format_bytes(plan.freed_bytes())),
    ));
    let items: Vec<JsonValue> = (0..result.items.len())
        .map(|i| clean_item_json(plan, i))
        .collect();
    let payload = JsonValue::Object(vec![
        ("tool".to_string(), JsonValue::Str(TOOL_NAME.to_string())),
        ("version".to_string(), JsonValue::Str(version.to_string())),
        ("command".to_string(), JsonValue::Str("clean".to_string())),
        ("root".to_string(), JsonValue::Str(result.root.clone())),
        (
            "generated_at".to_string(),
            JsonValue::Str(result.generated_at.isoformat_seconds()),
        ),
        ("dry_run".to_string(), JsonValue::Bool(!plan.apply)),
        ("filters".to_string(), result.filters.to_json()),
        ("summary".to_string(), JsonValue::Object(summary)),
        ("by_category".to_string(), by_category_json(result)),
        ("by_project".to_string(), by_project_json(result)),
        ("items".to_string(), JsonValue::Array(items)),
        (
            "global_cache_hint".to_string(),
            JsonValue::Str(GLOBAL_CACHE_HINT.to_string()),
        ),
        (
            "errors".to_string(),
            JsonValue::Array(
                result
                    .errors
                    .iter()
                    .cloned()
                    .map(JsonValue::Str)
                    .collect::<Vec<_>>(),
            ),
        ),
    ]);
    let mut out = json::dump_pretty(&payload);
    out.push('\n');
    out
}

pub fn render_clean(plan: &CleanPlan, version: &str, fmt: &str) -> String {
    if fmt == "json" {
        clean_json(plan, version)
    } else if fmt == "markdown" {
        clean_markdown(plan, version)
    } else {
        clean_text(plan, version)
    }
}

fn clean_text(plan: &CleanPlan, version: &str) -> String {
    let result = &plan.scan;
    let mut out: Vec<String> = Vec::new();
    if plan.apply {
        out.push(format!(
            "{} {} — clean report (APPLIED)",
            TOOL_NAME, version
        ));
    } else {
        out.push(format!(
            "{} {} — clean plan (DRY RUN — nothing deleted)",
            TOOL_NAME, version
        ));
    }
    out.push(format!("Root    : {}", result.root));
    out.push(format!(
        "Scanned : {}",
        result.generated_at.isoformat_seconds()
    ));
    out.push(format!("Filters : {}", filters_label(&result.filters)));
    if plan.apply {
        out.push(format!(
            "Applied : {} removed, {} failed · {} freed",
            plan.removed().len(),
            plan.failed().len(),
            format_bytes(plan.freed_bytes())
        ));
    } else {
        out.push(format!(
            "Selected: {} item(s) · {} reclaimable (safe {}, caution {})",
            result.items.len(),
            format_bytes(result.total_bytes()),
            format_bytes(result.safe_bytes()),
            format_bytes(result.caution_bytes())
        ));
    }
    out.push(String::new());
    if result.items.is_empty() {
        out.push("Nothing to clean — no regenerable cache artifacts matched.".to_string());
        return format!("{}\n", out.join("\n"));
    }
    if plan.apply {
        for (idx, item) in result.items.iter().enumerate() {
            let (status, error) = plan.status_of(idx);
            if status == "removed" {
                out.push(format!(
                    "  REMOVED  {}  {}  — recreate: {}",
                    rjust(&format_bytes(item.bytes), 9),
                    item.path,
                    item.advice
                ));
            } else {
                out.push(format!(
                    "  FAILED   {}  {}  — {}",
                    rjust(&format_bytes(item.bytes), 9),
                    item.path,
                    match error {
                        Some(e) if !e.is_empty() => e,
                        _ => "deletion failed",
                    }
                ));
            }
        }
        if !plan.failed().is_empty() {
            out.push(String::new());
            out.push(format!(
                "{} item(s) could not be removed. Nothing outside the scan root was touched.",
                plan.failed().len()
            ));
        }
    } else {
        out.push("Commands (review before running)".to_string());
        for item in &result.items {
            out.push(format!(
                "  {}  # recreate: {}",
                plan.command_for(item),
                item.advice
            ));
        }
        out.push(String::new());
        out.push("Notes".to_string());
        out.push("  - Recreate hints follow each command as a shell comment.".to_string());
        out.push(format!(
            "  - To also clear uv's shared package cache (outside this scan root): {}",
            GLOBAL_CACHE_HINT
        ));
        out.push(String::new());
        out.push("Nothing was deleted. Re-run with --apply to remove these paths.".to_string());
    }
    format!("{}\n", out.join("\n"))
}

fn clean_markdown(plan: &CleanPlan, _version: &str) -> String {
    let result = &plan.scan;
    let mut out: Vec<String> = Vec::new();
    if plan.apply {
        out.push("# uv-cache-slim clean report (applied)".to_string());
        out.push(String::new());
        out.push(format!(
            "**Root:** `{}` · **Scanned:** {} · **Removed:** {} · **Failed:** {} · **Freed:** {}",
            result.root,
            result.generated_at.isoformat_seconds(),
            plan.removed().len(),
            plan.failed().len(),
            format_bytes(plan.freed_bytes())
        ));
    } else {
        out.push("# uv-cache-slim clean plan (dry run)".to_string());
        out.push(String::new());
        out.push(
            "> **DRY RUN — nothing was deleted.** Re-run with `--apply` to remove the paths below."
                .to_string(),
        );
        out.push(String::new());
        out.push(format!(
            "**Root:** `{}` · **Scanned:** {} · **Filters:** {}",
            result.root,
            result.generated_at.isoformat_seconds(),
            filters_label(&result.filters)
        ));
        out.push(format!(
            "**Selected:** {} item(s) · **Estimated reclaimable:** {} (safe {} · caution {})",
            result.items.len(),
            format_bytes(result.total_bytes()),
            format_bytes(result.safe_bytes()),
            format_bytes(result.caution_bytes())
        ));
    }
    out.push(String::new());
    if result.items.is_empty() {
        out.push("Nothing to clean — no regenerable cache artifacts matched.".to_string());
        return format!("{}\n", out.join("\n"));
    }
    if plan.apply {
        out.push("| Status | Size | Path | Note |".to_string());
        out.push("|---|---:|---|---|".to_string());
        for (idx, item) in result.items.iter().enumerate() {
            let (status, error) = plan.status_of(idx);
            let note = if status == "failed" {
                error.unwrap_or("").to_string()
            } else {
                format!("recreate: {}", item.advice)
            };
            out.push(format!(
                "| {} | {} | `{}` | {} |",
                status,
                format_bytes(item.bytes),
                item.path,
                note
            ));
        }
    } else {
        out.push("```bash".to_string());
        for item in &result.items {
            out.push(format!(
                "{}  # recreate: {}",
                plan.command_for(item),
                item.advice
            ));
        }
        out.push("```".to_string());
        out.push(String::new());
        out.push(format!(
            "To also clear uv's shared package cache: `{}`",
            GLOBAL_CACHE_HINT
        ));
    }
    format!("{}\n", out.join("\n"))
}

pub fn render_rules(version: &str, fmt: &str) -> String {
    if fmt == "json" {
        let payload = JsonValue::Object(vec![
            ("tool".to_string(), JsonValue::Str(TOOL_NAME.to_string())),
            ("version".to_string(), JsonValue::Str(version.to_string())),
            (
                "categories".to_string(),
                JsonValue::Array(
                    CATEGORIES
                        .iter()
                        .map(|c| JsonValue::Str(c.to_string()))
                        .collect(),
                ),
            ),
            (
                "safety".to_string(),
                JsonValue::Object(vec![
                    (
                        SAFETY_SAFE.to_string(),
                        JsonValue::Str(
                            "recreated automatically at little cost (caches, build output)"
                                .to_string(),
                        ),
                    ),
                    (
                        SAFETY_CAUTION.to_string(),
                        JsonValue::Str(
                            "needs a dependency install or rebuild (venvs, node_modules, .next)"
                                .to_string(),
                        ),
                    ),
                ]),
            ),
            (
                "rules".to_string(),
                JsonValue::Array(
                    RULES
                        .iter()
                        .map(|rule| {
                            JsonValue::Object(vec![
                                (
                                    "pattern".to_string(),
                                    JsonValue::Str(rule.pattern.to_string()),
                                ),
                                (
                                    "category".to_string(),
                                    JsonValue::Str(rule.category.to_string()),
                                ),
                                (
                                    "safety".to_string(),
                                    JsonValue::Str(rule.safety.to_string()),
                                ),
                                ("kind".to_string(), JsonValue::Str(rule.kind.to_string())),
                                (
                                    "description".to_string(),
                                    JsonValue::Str(rule.description.to_string()),
                                ),
                                (
                                    "recreate".to_string(),
                                    JsonValue::Str(rule.advice.to_string()),
                                ),
                            ])
                        })
                        .collect(),
                ),
            ),
        ]);
        let mut out = json::dump_pretty(&payload);
        out.push('\n');
        return out;
    }
    let rows: Vec<[&str; 5]> = RULES
        .iter()
        .map(|r| [r.pattern, r.category, r.safety, r.kind, r.advice])
        .collect();
    let headers = ["PATTERN", "CATEGORY", "SAFETY", "KIND", "RECREATE"];
    let mut widths = [0usize; 4];
    for (i, width) in widths.iter_mut().enumerate() {
        let mut w = headers[i].len();
        for row in &rows {
            w = w.max(row[i].chars().count());
        }
        *width = w;
    }
    let mut out: Vec<String> = Vec::new();
    out.push(format!(
        "{} {} — artifact catalog ({} rules)",
        TOOL_NAME,
        version,
        RULES.len()
    ));
    out.push(String::new());
    let header_cells: Vec<String> = (0..4).map(|i| ljust(headers[i], widths[i])).collect();
    out.push(format!("  {}  {}", header_cells.join("  "), headers[4]));
    for row in &rows {
        let cells: Vec<String> = (0..4).map(|i| ljust(row[i], widths[i])).collect();
        out.push(format!("  {}  {}", cells.join("  "), row[4]));
    }
    out.push(String::new());
    out.push(format!("Categories: {}", CATEGORIES.join(", ")));
    out.push(
        "Safety: safe = recreated automatically at little cost; caution = needs dependency install or rebuild"
            .to_string(),
    );
    out.push(
        "Sizes are apparent sizes (st_size); symlinks are never followed or counted.".to_string(),
    );
    format!("{}\n", out.join("\n"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::field_reassign_with_default)]
    use super::*;
    use crate::clean::{build_clean_plan, RemovedItem};
    use crate::isotime::parse_iso_datetime;
    use crate::scan::{scan_path, Filters, ScanOptions, ScanResult};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    const NOW_EPOCH: f64 = 1798570800.0;

    fn now() -> crate::isotime::ParsedNow {
        parse_iso_datetime("2026-12-30T04:00:00+09:00").unwrap()
    }

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempTree {
        path: PathBuf,
    }

    impl TempTree {
        fn new(tag: &str) -> TempTree {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "uvcs_render_{}_{}_{}",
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

    fn small_tree(tree: &TempTree) {
        tree.make_file("api/.venv/lib/site.py", 3 * 1024 * 1024, Some(1.0));
        tree.make_file("api/.coverage", 1024, Some(10.0));
        tree.make_file("web/node_modules/pkg/index.js", 1024 * 1024, Some(5.0));
        tree.make_file("api/__pycache__/m.pyc", 300, Some(40.0));
        tree.sync_dir_mtimes();
    }

    fn scan(tree: &TempTree, f: impl FnOnce(&mut ScanOptions)) -> ScanResult {
        let mut opts = ScanOptions {
            root: tree.path().to_string_lossy().into_owned(),
            now: Some(now()),
            ..ScanOptions::default()
        };
        f(&mut opts);
        scan_path(&opts).unwrap()
    }

    #[test]
    fn scan_text_contains_summary_tables_and_items() {
        let tree = TempTree::new("text");
        small_tree(&tree);
        let result = scan(&tree, |_| {});
        let text = render_scan(&result, "0.2.0", "text");
        let root = tree.path().to_string_lossy().into_owned();
        assert!(text.starts_with("uv-cache-slim 0.2.0 — scan report (read-only)"));
        assert!(text.contains(&format!("Root    : {}", root)));
        assert!(text.contains("Scanned : 2026-12-30T04:00:00+09:00"));
        assert!(text.contains("Filters : none"));
        assert!(text.contains("Items                  : 4"));
        assert!(text.contains("Estimated reclaimable  : 4.0 MB"));
        assert!(text.contains("safe (auto-recreated): 1.3 KB (2 items)"));
        assert!(text.contains("caution (rebuild)    : 4.0 MB (2 items)"));
        assert!(text.contains("Largest                : api/.venv (3.0 MB)"));
        assert!(
            text.contains("By category") && text.contains("By project") && text.contains("Items")
        );
        assert!(
            text.contains("api/.venv")
                && text.contains("1d")
                && text.contains("caution")
                && text.contains("python-env")
        );
        assert!(!text.contains("(root)"));
        assert!(text.ends_with('\n'));
    }

    #[test]
    fn scan_text_filters_label() {
        let tree = TempTree::new("filters");
        small_tree(&tree);
        let result = scan(&tree, |o| {
            o.min_mb = 1.0;
            o.older_than_days = Some(3);
            o.categories = vec!["node".to_string()];
            o.max_depth = Some(3);
            o.exclude = vec!["web/keep".to_string()];
        });
        let text = render_scan(&result, "0.2.0", "text");
        assert!(text.contains(
            "Filters : min_mb=1 older_than_days=3 categories=node max_depth=3 exclude=web/keep"
        ));
        assert_eq!(
            result
                .items
                .iter()
                .map(|i| i.path.as_str())
                .collect::<Vec<_>>(),
            vec!["web/node_modules"]
        );
    }

    #[test]
    fn scan_text_empty_and_warnings() {
        let tree = TempTree::new("empty");
        let result = scan(&tree, |_| {});
        let text = render_scan(&result, "0.2.0", "text");
        assert!(text.contains("Items                  : 0"));
        assert!(text.contains("No regenerable cache artifacts matched."));
        assert!(!text.contains("By category"));

        let tree2 = TempTree::new("warn");
        tree2.make_file("proj/__pycache__/x", 10, Some(1.0));
        std::os::unix::fs::symlink(tree2.path(), tree2.path().join("proj/link")).unwrap();
        tree2.sync_dir_mtimes();
        let mut result = scan(&tree2, |_| {});
        result.errors.push("locked: Permission denied".to_string());
        let text = render_scan(&result, "0.2.0", "text");
        assert!(text.contains("Warnings"));
        assert!(text.contains("unreadable: locked: Permission denied"));
        assert!(text.contains("skipped 1 symlink(s) (never followed)"));
    }

    #[test]
    fn scan_markdown_report() {
        let tree = TempTree::new("md");
        small_tree(&tree);
        let result = scan(&tree, |_| {});
        let md = render_scan(&result, "0.2.0", "markdown");
        assert!(md.starts_with("# uv-cache-slim scan report"));
        assert!(md.contains("**Estimated reclaimable: 4.0 MB**"));
        assert!(md.contains("| Category | Items | Size |"));
        assert!(md.contains("| python-env | 1 | 3.0 MB |"));
        assert!(!md.contains("| api/.venv |"));
        assert!(md.contains("`api/.venv`"));
        assert!(md.contains("| Size | Modified | Stale | Safety | Category | Path | Recreate |"));
        assert!(md.ends_with('\n'));
    }

    #[test]
    fn scan_markdown_empty_and_warnings() {
        let tree = TempTree::new("mdempty");
        let mut result = scan(&tree, |_| {});
        result.errors.push("gone: No such file".to_string());
        let md = render_scan(&result, "0.2.0", "markdown");
        assert!(md.contains("No regenerable cache artifacts matched."));
        assert!(md.contains("## Warnings"));
        assert!(md.contains("- unreadable: gone: No such file"));
    }

    #[test]
    fn scan_json_report() {
        let tree = TempTree::new("json");
        small_tree(&tree);
        let result = scan(&tree, |_| {});
        let text = render_scan(&result, "0.2.0", "json");
        let payload = json::parse(&text).unwrap();
        assert_eq!(
            payload.get("tool"),
            Some(&JsonValue::Str("uv-cache-slim".to_string()))
        );
        assert_eq!(
            payload.get("version"),
            Some(&JsonValue::Str("0.2.0".to_string()))
        );
        assert_eq!(
            payload.get("command"),
            Some(&JsonValue::Str("scan".to_string()))
        );
        assert_eq!(
            payload.get("root"),
            Some(&JsonValue::Str(tree.path().to_string_lossy().into_owned()))
        );
        assert_eq!(
            payload.get("generated_at"),
            Some(&JsonValue::Str("2026-12-30T04:00:00+09:00".to_string()))
        );
        let summary = payload.get("summary").unwrap();
        assert_eq!(summary.get("items"), Some(&JsonValue::Int(4)));
        assert_eq!(
            summary.get("total_bytes"),
            Some(&JsonValue::Int(4 * 1024 * 1024 + 1024 + 300))
        );
        assert_eq!(
            summary.get("largest").unwrap().get("path"),
            Some(&JsonValue::Str("api/.venv".to_string()))
        );
        let by_cat = payload.get("by_category").unwrap().as_array().unwrap();
        assert_eq!(
            by_cat[0],
            json::parse(
                r#"{"category": "python-env", "items": 1, "bytes": 3145728, "size": "3.0 MB"}"#
            )
            .unwrap()
        );
        assert_eq!(
            payload.get("by_project").unwrap().as_array().unwrap()[0].get("project"),
            Some(&JsonValue::Str("api".to_string()))
        );
        let items = payload.get("items").unwrap().as_array().unwrap();
        let coverage = items
            .iter()
            .find(|i| i.get("path") == Some(&JsonValue::Str("api/.coverage".to_string())))
            .unwrap();
        assert_eq!(
            coverage.get("kind"),
            Some(&JsonValue::Str("file".to_string()))
        );
        assert_eq!(coverage.get("files"), Some(&JsonValue::Int(1)));
        assert_eq!(coverage.get("stale_days"), Some(&JsonValue::Int(10)));
        assert_eq!(coverage.get("bytes"), Some(&JsonValue::Int(1024)));
        assert_eq!(
            coverage.get("recreate"),
            Some(&JsonValue::Str("pytest --cov".to_string()))
        );
        assert!(coverage
            .get("last_modified")
            .unwrap()
            .as_str()
            .unwrap()
            .ends_with('Z'));
        assert_eq!(payload.get("errors"), Some(&JsonValue::Array(vec![])));
    }

    #[test]
    fn scan_json_empty() {
        let tree = TempTree::new("jsonempty");
        let result = scan(&tree, |_| {});
        let payload = json::parse(&render_scan(&result, "0.2.0", "json")).unwrap();
        assert_eq!(
            payload.get("summary").unwrap().get("items"),
            Some(&JsonValue::Int(0))
        );
        assert_eq!(
            payload.get("summary").unwrap().get("largest"),
            Some(&JsonValue::Null)
        );
        assert_eq!(payload.get("by_category"), Some(&JsonValue::Array(vec![])));
        assert_eq!(payload.get("items"), Some(&JsonValue::Array(vec![])));
    }

    #[test]
    fn clean_dry_run_text_rendering() {
        let tree = TempTree::new("cleantext");
        small_tree(&tree);
        let result = scan(&tree, |_| {});
        let plan = build_clean_plan(result, "demo", false);
        let text = render_clean(&plan, "0.2.0", "text");
        assert!(text.starts_with("uv-cache-slim 0.2.0 — clean plan (DRY RUN — nothing deleted)"));
        assert!(text.contains("Selected: 4 item(s) · 4.0 MB reclaimable"));
        assert!(text.contains("rm -rf -- demo/api/.venv"));
        assert!(text.contains("rm -rf -- demo/api/.coverage"));
        assert!(text.contains("# recreate: uv sync"));
        assert!(text.contains("uv cache clean"));
        assert!(text.contains("Nothing was deleted. Re-run with --apply to remove these paths."));
        assert!(!text.contains("REMOVED"));
    }

    #[test]
    fn clean_dry_run_empty_text() {
        let tree = TempTree::new("cleanimpty");
        let result = scan(&tree, |_| {});
        let plan = build_clean_plan(result, ".", false);
        let text = render_clean(&plan, "0.2.0", "text");
        assert!(text.contains("Nothing to clean — no regenerable cache artifacts matched."));
        assert!(!text.contains("Commands"));
    }

    #[test]
    fn clean_apply_text_rendering() {
        let tree = TempTree::new("cleanapply");
        small_tree(&tree);
        let result = scan(&tree, |_| {});
        let root = tree.path().to_string_lossy().into_owned();
        let plan = build_clean_plan(result, &root, true);
        let text = render_clean(&plan, "0.2.0", "text");
        assert!(text.starts_with("uv-cache-slim 0.2.0 — clean report (APPLIED)"));
        assert!(text.contains("Applied : 4 removed, 0 failed · 4.0 MB freed"));
        assert_eq!(text.matches("REMOVED").count(), 4);
        assert!(!text.contains("FAILED"));
    }

    #[test]
    fn clean_apply_failed_rendering_and_json() {
        let item = ArtifactItem {
            path: "api/.venv".to_string(),
            name: ".venv".to_string(),
            project: "api".to_string(),
            category: "python-env".to_string(),
            safety: "caution".to_string(),
            bytes: 2048,
            files: 2,
            last_modified: 0.0,
            stale_days: 1,
            advice: "uv sync".to_string(),
            kind: "dir".to_string(),
        };
        let scan_result = ScanResult {
            root: "demo".to_string(),
            generated_at: now(),
            items: vec![item],
            filters: Filters {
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
            scan: scan_result,
            apply: true,
            root: "demo".to_string(),
            results: vec![RemovedItem {
                index: 0,
                status: "failed".to_string(),
                error: Some("Permission denied".to_string()),
            }],
        };
        let text = render_clean(&plan, "0.2.0", "text");
        assert!(text.contains("Applied : 0 removed, 1 failed · 0 B freed"));
        assert!(text.contains("FAILED") && text.contains("Permission denied"));
        assert!(text.contains("1 item(s) could not be removed."));
        let md = render_clean(&plan, "0.2.0", "markdown");
        assert!(md.contains("| failed | 2.0 KB | `api/.venv` | Permission denied |"));
        let payload = json::parse(&render_clean(&plan, "0.2.0", "json")).unwrap();
        let item_json = &payload.get("items").unwrap().as_array().unwrap()[0];
        assert_eq!(
            item_json.get("status"),
            Some(&JsonValue::Str("failed".to_string()))
        );
        assert_eq!(
            item_json.get("error"),
            Some(&JsonValue::Str("Permission denied".to_string()))
        );
        assert_eq!(
            payload.get("summary").unwrap().get("failed"),
            Some(&JsonValue::Int(1))
        );
    }

    #[test]
    fn clean_markdown_dry_and_apply() {
        let tree = TempTree::new("cleanmd");
        small_tree(&tree);
        let result = scan(&tree, |_| {});
        let dry = render_clean(
            &build_clean_plan(result.clone(), "demo", false),
            "0.2.0",
            "markdown",
        );
        assert!(dry.starts_with("# uv-cache-slim clean plan (dry run)"));
        assert!(dry.contains("DRY RUN — nothing was deleted"));
        assert!(dry.contains("```bash") && dry.contains("rm -rf -- demo/api/.venv"));
        assert!(dry.contains("`uv cache clean`"));
        let root = tree.path().to_string_lossy().into_owned();
        let applied = build_clean_plan(result, &root, true);
        let md = render_clean(&applied, "0.2.0", "markdown");
        assert!(md.starts_with("# uv-cache-slim clean report (applied)"));
        assert!(md.contains("**Removed:** 4 · **Failed:** 0"));
        assert!(md.contains("| removed | 3.0 MB | `api/.venv` |"));
    }

    #[test]
    fn clean_json_dry_and_apply() {
        let tree = TempTree::new("cleanjson");
        small_tree(&tree);
        let result = scan(&tree, |_| {});
        let dry = json::parse(&render_clean(
            &build_clean_plan(result.clone(), "demo", false),
            "0.2.0",
            "json",
        ))
        .unwrap();
        assert_eq!(
            dry.get("tool"),
            Some(&JsonValue::Str("uv-cache-slim".to_string()))
        );
        assert_eq!(
            dry.get("command"),
            Some(&JsonValue::Str("clean".to_string()))
        );
        assert_eq!(dry.get("dry_run"), Some(&JsonValue::Bool(true)));
        assert_eq!(
            dry.get("root"),
            Some(&JsonValue::Str(tree.path().to_string_lossy().into_owned()))
        );
        let summary = dry.get("summary").unwrap();
        assert_eq!(summary.get("removed"), Some(&JsonValue::Int(0)));
        assert_eq!(summary.get("failed"), Some(&JsonValue::Int(0)));
        assert_eq!(summary.get("freed_bytes"), Some(&JsonValue::Int(0)));
        assert_eq!(summary.get("dry_run"), Some(&JsonValue::Bool(true)));
        assert_eq!(
            dry.get("global_cache_hint"),
            Some(&JsonValue::Str("uv cache clean".to_string()))
        );
        let first = &dry.get("items").unwrap().as_array().unwrap()[0];
        assert_eq!(
            first.get("status"),
            Some(&JsonValue::Str("planned".to_string()))
        );
        assert_eq!(
            first.get("command"),
            Some(&JsonValue::Str("rm -rf -- demo/api/.venv".to_string()))
        );
        let root = tree.path().to_string_lossy().into_owned();
        let applied = build_clean_plan(result.clone(), &root, true);
        let payload = json::parse(&render_clean(&applied, "0.2.0", "json")).unwrap();
        assert_eq!(payload.get("dry_run"), Some(&JsonValue::Bool(false)));
        assert_eq!(
            payload.get("summary").unwrap().get("removed"),
            Some(&JsonValue::Int(4))
        );
        assert_eq!(
            payload.get("summary").unwrap().get("freed_bytes"),
            Some(&JsonValue::Int(result.total_bytes() as i64))
        );
        assert!(payload
            .get("items")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i.get("status") == Some(&JsonValue::Str("removed".to_string()))));
    }

    #[test]
    fn clean_json_empty() {
        let tree = TempTree::new("cleanjsonempty");
        let result = scan(&tree, |_| {});
        let payload = json::parse(&render_clean(
            &build_clean_plan(result, ".", false),
            "0.2.0",
            "json",
        ))
        .unwrap();
        assert_eq!(
            payload.get("summary").unwrap().get("items"),
            Some(&JsonValue::Int(0))
        );
        assert_eq!(payload.get("items"), Some(&JsonValue::Array(vec![])));
        assert_eq!(payload.get("by_category"), Some(&JsonValue::Array(vec![])));
    }

    #[test]
    fn rules_text_and_json() {
        let text = render_rules("0.2.0", "text");
        assert!(text.starts_with("uv-cache-slim 0.2.0 — artifact catalog (14 rules)"));
        assert!(
            text.contains(".venv") && text.contains("node_modules") && text.contains(".coverage")
        );
        assert!(text.contains(&format!("Categories: {}", CATEGORIES.join(", "))));
        let payload = json::parse(&render_rules("0.2.0", "json")).unwrap();
        assert_eq!(
            payload.get("tool"),
            Some(&JsonValue::Str("uv-cache-slim".to_string()))
        );
        assert_eq!(
            payload.get("categories"),
            Some(&JsonValue::Array(
                CATEGORIES
                    .iter()
                    .map(|c| JsonValue::Str(c.to_string()))
                    .collect()
            ))
        );
        let rules = payload.get("rules").unwrap().as_array().unwrap();
        assert_eq!(rules.len(), 14);
        assert_eq!(
            rules[0].get("pattern"),
            Some(&JsonValue::Str(".venv".to_string()))
        );
        let keys: Vec<&str> = rules[0]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, _)| k.as_str())
            .collect();
        assert_eq!(
            keys,
            vec![
                "pattern",
                "category",
                "safety",
                "kind",
                "description",
                "recreate"
            ]
        );
    }

    #[test]
    fn format_inference_and_resolution() {
        assert_eq!(infer_format(None), "text");
        assert_eq!(infer_format(Some("report.txt")), "text");
        assert_eq!(infer_format(Some("report.json")), "json");
        assert_eq!(infer_format(Some("REPORT.JSON")), "json");
        assert_eq!(infer_format(Some("report.md")), "markdown");
        assert_eq!(infer_format(Some("report.markdown")), "markdown");
        assert_eq!(resolve_format(Some("text"), Some("report.json")), "text");
        assert_eq!(resolve_format(None, Some("report.json")), "json");
        assert_eq!(resolve_format(None, None), "text");
    }

    #[test]
    fn py_g_formatting() {
        assert_eq!(py_g(0.0), "0");
        assert_eq!(py_g(1.0), "1");
        assert_eq!(py_g(0.5), "0.5");
        assert_eq!(py_g(5.0), "5");
        assert_eq!(py_g(1e6), "1e+06");
        assert_eq!(py_g(999999.0), "999999");
        assert_eq!(py_g(0.0001), "0.0001");
        assert_eq!(py_g(0.00001), "1e-05");
        assert_eq!(py_g(1024.5), "1024.5");
    }
}
