"""Text, Markdown and JSON renderers for scan, clean and rules output."""

from __future__ import annotations

import json
from pathlib import Path

from .clean import GLOBAL_CACHE_HINT, CleanPlan
from .rules import CATEGORIES, RULES, SAFETY_CAUTION, SAFETY_SAFE
from .scan import ArtifactItem, ScanResult, format_bytes

TOOL = "uv-cache-slim"
FORMATS = ("text", "json", "markdown")
MARKDOWN_EXTENSIONS = (".md", ".markdown")
JSON_EXTENSIONS = (".json",)


def infer_format(output: str | None) -> str:
    """Infer the report format from an output file extension (default: text)."""
    if not output:
        return "text"
    suffix = Path(output).suffix.lower()
    if suffix in JSON_EXTENSIONS:
        return "json"
    if suffix in MARKDOWN_EXTENSIONS:
        return "markdown"
    return "text"


def resolve_format(explicit: str | None, output: str | None) -> str:
    if explicit:
        return explicit
    return infer_format(output)


def _filters_label(filters: dict) -> str:
    parts: list[str] = []
    if filters.get("min_mb") is not None:
        parts.append(f"min_mb={filters['min_mb']:g}")
    if filters.get("older_than_days") is not None:
        parts.append(f"older_than_days={filters['older_than_days']}")
    if filters.get("categories"):
        parts.append("categories=" + ",".join(filters["categories"]))
    if filters.get("max_depth") is not None:
        parts.append(f"max_depth={filters['max_depth']}")
    if filters.get("exclude"):
        parts.append("exclude=" + ",".join(filters["exclude"]))
    return " ".join(parts) if parts else "none"


def _summary_dict(result: ScanResult) -> dict:
    largest = result.largest
    return {
        "items": len(result.items),
        "total_bytes": result.total_bytes,
        "total": format_bytes(result.total_bytes),
        "safe_bytes": result.safe_bytes,
        "safe_items": len(result.safe_items),
        "caution_bytes": result.caution_bytes,
        "caution_items": len(result.caution_items),
        "largest": (
            {"path": largest.path, "bytes": largest.bytes, "size": format_bytes(largest.bytes)}
            if largest is not None
            else None
        ),
    }


def _fold_warnings(result: ScanResult, errors: list[str], warnings: list[str]) -> list[str]:
    lines: list[str] = []
    for err in errors:
        lines.append(f"unreadable: {err}")
    lines.extend(warnings)
    if result.skipped_symlinks:
        lines.append(f"skipped {result.skipped_symlinks} symlink(s) (never followed)")
    return lines


def render_scan(result: ScanResult, version: str, fmt: str) -> str:
    if fmt == "json":
        return _scan_json(result, version)
    if fmt == "markdown":
        return _scan_markdown(result, version)
    return _scan_text(result, version)


def _scan_json(result: ScanResult, version: str) -> str:
    payload = {
        "tool": TOOL,
        "version": version,
        "command": "scan",
        "root": result.root,
        "generated_at": result.generated_at.isoformat(timespec="seconds"),
        "filters": result.filters,
        "summary": _summary_dict(result),
        "by_category": [
            {"category": cat, "items": count, "bytes": size, "size": format_bytes(size)}
            for cat, count, size in result.category_totals()
        ],
        "by_project": [
            {"project": proj, "items": count, "bytes": size, "size": format_bytes(size)}
            for proj, count, size in result.project_totals()
        ],
        "items": [item.to_dict() for item in result.items],
        "scanned_dirs": result.scanned_dirs,
        "skipped_symlinks": result.skipped_symlinks,
        "errors": result.errors,
    }
    return json.dumps(payload, indent=2, ensure_ascii=False) + "\n"


def _item_table_rows(items: list[ArtifactItem]) -> list[tuple[str, str, str, str, str, str]]:
    return [
        (
            format_bytes(item.bytes),
            item.mtime_date,
            f"{item.stale_days}d",
            item.safety,
            item.category,
            item.path,
        )
        for item in items
    ]


def _scan_text(result: ScanResult, version: str) -> str:
    out: list[str] = []
    out.append(f"{TOOL} {version} — scan report (read-only)")
    out.append(f"Root    : {result.root}")
    out.append(f"Scanned : {result.generated_at.isoformat(timespec='seconds')}")
    out.append(f"Filters : {_filters_label(result.filters)}")
    out.append("")
    summary = _summary_dict(result)
    out.append("Summary")
    out.append(f"  Items                  : {summary['items']}")
    out.append(f"  Estimated reclaimable  : {summary['total']}")
    out.append(
        f"    safe (auto-recreated): {format_bytes(result.safe_bytes)} ({summary['safe_items']} items)"
    )
    out.append(
        f"    caution (rebuild)    : {format_bytes(result.caution_bytes)} ({summary['caution_items']} items)"
    )
    if summary["largest"]:
        largest = summary["largest"]
        out.append(f"  Largest                : {largest['path']} ({largest['size']})")
    out.append("")
    if not result.items:
        out.append("No regenerable cache artifacts matched.")
    else:
        out.append("By category")
        cat_rows = [(cat, f"{count} items", format_bytes(size)) for cat, count, size in result.category_totals()]
        w0 = max(len("CATEGORY"), *(len(r[0]) for r in cat_rows))
        w1 = max(len("ITEMS"), *(len(r[1]) for r in cat_rows))
        out.append(f"  {'CATEGORY'.ljust(w0)}  {'ITEMS'.rjust(w1)}  {'SIZE':>9}")
        for cat, count, size in cat_rows:
            out.append(f"  {cat.ljust(w0)}  {count.rjust(w1)}  {size:>9}")
        out.append("")
        out.append("By project")
        proj_rows = [(p, f"{count} items", format_bytes(size)) for p, count, size in result.project_totals()]
        w0 = max(len("PROJECT"), *(len(r[0]) for r in proj_rows))
        w1 = max(len("ITEMS"), *(len(r[1]) for r in proj_rows))
        out.append(f"  {'PROJECT'.ljust(w0)}  {'ITEMS'.rjust(w1)}  {'SIZE':>9}")
        for proj, count, size in proj_rows:
            out.append(f"  {proj.ljust(w0)}  {count.rjust(w1)}  {size:>9}")
        out.append("")
        out.append("Items")
        rows = _item_table_rows(result.items)
        headers = ("SIZE", "MODIFIED", "STALE", "SAFETY", "CATEGORY", "PATH")
        widths = [max(len(headers[i]), *(len(r[i]) for r in rows)) for i in range(5)]
        out.append("  " + "  ".join(headers[i].ljust(widths[i]) for i in range(5)) + "  " + headers[5])
        for row in rows:
            out.append("  " + "  ".join(row[i].ljust(widths[i]) for i in range(5)) + "  " + row[5])
    warnings = _fold_warnings(result, result.errors, [])
    if warnings:
        out.append("")
        out.append("Warnings")
        for line in warnings:
            out.append(f"  {line}")
    return "\n".join(out) + "\n"


def _scan_markdown(result: ScanResult, version: str) -> str:
    out: list[str] = []
    summary = _summary_dict(result)
    out.append("# uv-cache-slim scan report")
    out.append("")
    out.append(f"**Root:** `{result.root}` · **Scanned:** {result.generated_at.isoformat(timespec='seconds')} · read-only")
    out.append(f"**Filters:** {_filters_label(result.filters)}")
    out.append("")
    out.append(
        f"> **Estimated reclaimable: {summary['total']}** — {summary['items']} item(s) · "
        f"safe {format_bytes(result.safe_bytes)} ({summary['safe_items']}) · "
        f"caution {format_bytes(result.caution_bytes)} ({summary['caution_items']})"
    )
    out.append("")
    if not result.items:
        out.append("No regenerable cache artifacts matched.")
        warnings = _fold_warnings(result, result.errors, [])
        if warnings:
            out.append("")
            out.append("## Warnings")
            out.append("")
            for line in warnings:
                out.append(f"- {line}")
        return "\n".join(out) + "\n"
    if summary["largest"]:
        largest = summary["largest"]
        out.append(f"Largest item: `{largest['path']}` ({largest['size']})")
        out.append("")
    out.append("## By category")
    out.append("")
    out.append("| Category | Items | Size |")
    out.append("|---|---:|---:|")
    for cat, count, size in result.category_totals():
        out.append(f"| {cat} | {count} | {format_bytes(size)} |")
    out.append("")
    out.append("## By project")
    out.append("")
    out.append("| Project | Items | Size |")
    out.append("|---|---:|---:|")
    for proj, count, size in result.project_totals():
        out.append(f"| {proj} | {count} | {format_bytes(size)} |")
    out.append("")
    out.append("## Items")
    out.append("")
    out.append("| Size | Modified | Stale | Safety | Category | Path | Recreate |")
    out.append("|---:|---|---:|---|---|---|---|")
    for item in result.items:
        out.append(
            f"| {format_bytes(item.bytes)} | {item.mtime_date} | {item.stale_days}d | {item.safety} | "
            f"{item.category} | `{item.path}` | {item.advice} |"
        )
    warnings = _fold_warnings(result, result.errors, [])
    if warnings:
        out.append("")
        out.append("## Warnings")
        out.append("")
        for line in warnings:
            out.append(f"- {line}")
    return "\n".join(out) + "\n"


def _clean_json(plan: CleanPlan, version: str) -> str:
    result = plan.scan
    summary = _summary_dict(result)
    items = []
    for item in result.items:
        status, error = plan.status_of(item)
        entry = item.to_dict()
        entry["command"] = plan.command_for(item)
        entry["status"] = status
        if error:
            entry["error"] = error
        items.append(entry)
    summary.update(
        {
            "dry_run": not plan.apply,
            "removed": len(plan.removed),
            "failed": len(plan.failed),
            "freed_bytes": plan.freed_bytes,
            "freed": format_bytes(plan.freed_bytes),
        }
    )
    payload = {
        "tool": TOOL,
        "version": version,
        "command": "clean",
        "root": result.root,
        "generated_at": result.generated_at.isoformat(timespec="seconds"),
        "dry_run": not plan.apply,
        "filters": result.filters,
        "summary": summary,
        "by_category": [
            {"category": cat, "items": count, "bytes": size, "size": format_bytes(size)}
            for cat, count, size in result.category_totals()
        ],
        "by_project": [
            {"project": proj, "items": count, "bytes": size, "size": format_bytes(size)}
            for proj, count, size in result.project_totals()
        ],
        "items": items,
        "global_cache_hint": GLOBAL_CACHE_HINT,
        "errors": result.errors,
    }
    return json.dumps(payload, indent=2, ensure_ascii=False) + "\n"


def render_clean(plan: CleanPlan, version: str, fmt: str) -> str:
    if fmt == "json":
        return _clean_json(plan, version)
    if fmt == "markdown":
        return _clean_markdown(plan, version)
    return _clean_text(plan, version)


def _clean_text(plan: CleanPlan, version: str) -> str:
    result = plan.scan
    out: list[str] = []
    if plan.apply:
        out.append(f"{TOOL} {version} — clean report (APPLIED)")
    else:
        out.append(f"{TOOL} {version} — clean plan (DRY RUN — nothing deleted)")
    out.append(f"Root    : {result.root}")
    out.append(f"Scanned : {result.generated_at.isoformat(timespec='seconds')}")
    out.append(f"Filters : {_filters_label(result.filters)}")
    if plan.apply:
        out.append(
            f"Applied : {len(plan.removed)} removed, {len(plan.failed)} failed · {format_bytes(plan.freed_bytes)} freed"
        )
    else:
        out.append(
            f"Selected: {len(result.items)} item(s) · {format_bytes(result.total_bytes)} reclaimable "
            f"(safe {format_bytes(result.safe_bytes)}, caution {format_bytes(result.caution_bytes)})"
        )
    out.append("")
    if not result.items:
        out.append("Nothing to clean — no regenerable cache artifacts matched.")
        return "\n".join(out) + "\n"
    if plan.apply:
        for item in result.items:
            status, error = plan.status_of(item)
            if status == "removed":
                out.append(f"  REMOVED  {format_bytes(item.bytes):>9}  {item.path}  — recreate: {item.advice}")
            else:
                out.append(
                    f"  FAILED   {format_bytes(item.bytes):>9}  {item.path}  — {error or 'deletion failed'}"
                )
        if plan.failed:
            out.append("")
            out.append(
                f"{len(plan.failed)} item(s) could not be removed. Nothing outside the scan root was touched."
            )
    else:
        out.append("Commands (review before running)")
        for item in result.items:
            out.append(f"  {plan.command_for(item)}  # recreate: {item.advice}")
        out.append("")
        out.append("Notes")
        out.append("  - Recreate hints follow each command as a shell comment.")
        out.append(f"  - To also clear uv's shared package cache (outside this scan root): {GLOBAL_CACHE_HINT}")
        out.append("")
        out.append("Nothing was deleted. Re-run with --apply to remove these paths.")
    return "\n".join(out) + "\n"


def _clean_markdown(plan: CleanPlan, version: str) -> str:
    result = plan.scan
    out: list[str] = []
    if plan.apply:
        out.append("# uv-cache-slim clean report (applied)")
        out.append("")
        out.append(
            f"**Root:** `{result.root}` · **Scanned:** {result.generated_at.isoformat(timespec='seconds')} · "
            f"**Removed:** {len(plan.removed)} · **Failed:** {len(plan.failed)} · "
            f"**Freed:** {format_bytes(plan.freed_bytes)}"
        )
    else:
        out.append("# uv-cache-slim clean plan (dry run)")
        out.append("")
        out.append("> **DRY RUN — nothing was deleted.** Re-run with `--apply` to remove the paths below.")
        out.append("")
        out.append(
            f"**Root:** `{result.root}` · **Scanned:** {result.generated_at.isoformat(timespec='seconds')} · "
            f"**Filters:** {_filters_label(result.filters)}"
        )
        out.append(
            f"**Selected:** {len(result.items)} item(s) · **Estimated reclaimable:** {format_bytes(result.total_bytes)} "
            f"(safe {format_bytes(result.safe_bytes)} · caution {format_bytes(result.caution_bytes)})"
        )
    out.append("")
    if not result.items:
        out.append("Nothing to clean — no regenerable cache artifacts matched.")
        return "\n".join(out) + "\n"
    if plan.apply:
        out.append("| Status | Size | Path | Note |")
        out.append("|---|---:|---|---|")
        for item in result.items:
            status, error = plan.status_of(item)
            note = error if status == "failed" else f"recreate: {item.advice}"
            out.append(f"| {status} | {format_bytes(item.bytes)} | `{item.path}` | {note or ''} |")
    else:
        out.append("```bash")
        for item in result.items:
            out.append(f"{plan.command_for(item)}  # recreate: {item.advice}")
        out.append("```")
        out.append("")
        out.append(f"To also clear uv's shared package cache: `{GLOBAL_CACHE_HINT}`")
    return "\n".join(out) + "\n"


def render_rules(version: str, fmt: str) -> str:
    if fmt == "json":
        payload = {
            "tool": TOOL,
            "version": version,
            "categories": list(CATEGORIES),
            "safety": {
                SAFETY_SAFE: "recreated automatically at little cost (caches, build output)",
                SAFETY_CAUTION: "needs a dependency install or rebuild (venvs, node_modules, .next)",
            },
            "rules": [
                {
                    "pattern": rule.pattern,
                    "category": rule.category,
                    "safety": rule.safety,
                    "kind": rule.kind,
                    "description": rule.description,
                    "recreate": rule.advice,
                }
                for rule in RULES
            ],
        }
        return json.dumps(payload, indent=2, ensure_ascii=False) + "\n"
    rows = [(r.pattern, r.category, r.safety, r.kind, r.advice) for r in RULES]
    headers = ("PATTERN", "CATEGORY", "SAFETY", "KIND", "RECREATE")
    widths = [max(len(headers[i]), *(len(row[i]) for row in rows)) for i in range(4)]
    out = [f"{TOOL} {version} — artifact catalog ({len(RULES)} rules)", ""]
    out.append("  " + "  ".join(headers[i].ljust(widths[i]) for i in range(4)) + "  " + headers[4])
    for row in rows:
        out.append("  " + "  ".join(row[i].ljust(widths[i]) for i in range(4)) + "  " + row[4])
    out.append("")
    out.append("Categories: " + ", ".join(CATEGORIES))
    out.append("Safety: safe = recreated automatically at little cost; caution = needs dependency install or rebuild")
    out.append("Sizes are apparent sizes (st_size); symlinks are never followed or counted.")
    return "\n".join(out) + "\n"
