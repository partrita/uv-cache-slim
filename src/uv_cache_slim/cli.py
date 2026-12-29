"""Command-line interface for uv-cache-slim."""

from __future__ import annotations

import argparse
import sys
from datetime import datetime
from pathlib import Path

from . import __version__
from .clean import CleanError, build_clean_plan
from .render import FORMATS, render_clean, render_rules, render_scan, resolve_format
from .scan import MIB, ScanError, format_bytes, scan_path

TOOL_NAME = "uv-cache-slim"
EXIT_OK = 0
EXIT_OVER = 1
EXIT_ERROR = 2
COMMANDS = ("scan", "clean", "rules", "version")


class CliError(RuntimeError):
    """Usage-level error mapped to exit code 2."""


def _non_negative_float(text: str) -> float:
    try:
        value = float(text)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"not a number: {text!r}") from exc
    if value < 0 or value != value:
        raise argparse.ArgumentTypeError(f"must be >= 0: {text!r}")
    return value


def _non_negative_int(text: str) -> int:
    try:
        value = int(text)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"not an integer: {text!r}") from exc
    if value < 0:
        raise argparse.ArgumentTypeError(f"must be >= 0: {text!r}")
    return value


def _positive_int(text: str) -> int:
    try:
        value = int(text)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"not an integer: {text!r}") from exc
    if value < 1:
        raise argparse.ArgumentTypeError(f"must be >= 1: {text!r}")
    return value


def _iso_datetime(text: str) -> datetime:
    try:
        return datetime.fromisoformat(text.replace("Z", "+00:00"))
    except ValueError as exc:
        raise argparse.ArgumentTypeError(f"not an ISO-8601 datetime: {text!r}") from exc


def normalize_argv(argv: list[str]) -> list[str]:
    """Make `scan` the default subcommand: `uv-cache-slim .` == `uv-cache-slim scan .`."""
    if not argv:
        return ["scan", "."]
    first = argv[0]
    if first in COMMANDS or first in ("-h", "--help", "--version"):
        return argv
    return ["scan", *argv]


def _emit(text: str, output: str | None) -> None:
    if output:
        try:
            Path(output).write_text(text, encoding="utf-8")
        except OSError as exc:
            raise CliError(f"cannot write {output}: {exc.strerror or exc}") from exc
        print(f"wrote {output}", file=sys.stderr)
    else:
        sys.stdout.write(text)


def _add_scan_filters(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("path", nargs="?", default=".", metavar="PATH", help="directory tree to scan (default: .)")
    parser.add_argument(
        "--min-mb",
        type=_non_negative_float,
        default=0.0,
        metavar="N",
        help="only include artifacts of at least N MiB (default: 0)",
    )
    parser.add_argument(
        "--older-than-days",
        type=_non_negative_int,
        default=None,
        metavar="N",
        help="only include artifacts whose newest file is at least N whole days old",
    )
    parser.add_argument(
        "--category",
        action="append",
        default=[],
        metavar="CAT",
        help="only include this category (repeatable or comma-separated)",
    )
    parser.add_argument(
        "--max-depth",
        type=_positive_int,
        default=None,
        metavar="N",
        help="look at most N levels below PATH (PATH/.venv is depth 1, PATH/api/.venv is depth 2)",
    )
    parser.add_argument(
        "--exclude",
        action="append",
        default=[],
        metavar="GLOB",
        help="skip paths/names matching this shell-style glob (repeatable)",
    )
    parser.add_argument(
        "--now",
        type=_iso_datetime,
        default=None,
        metavar="ISO8601",
        help="evaluate stale days at this time instead of now (reproducible reports)",
    )
    parser.add_argument(
        "--fail-over-mb",
        type=_non_negative_float,
        default=None,
        metavar="N",
        help="exit 1 when the selected total exceeds N MiB (CI gate)",
    )


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog=TOOL_NAME,
        description=(
            "Scan Python/JS project trees for regenerable caches and build artifacts "
            "(.venv, __pycache__, node_modules, dist, ...). Read-only by default: "
            "clean only prints a plan unless you pass --apply."
        ),
    )
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    sub = parser.add_subparsers(dest="command", required=True)

    scan_p = sub.add_parser("scan", help="scan and report artifacts (read-only)")
    _add_scan_filters(scan_p)
    scan_p.add_argument("--format", choices=FORMATS, default=None, help="output format (default: text)")
    scan_p.add_argument("--output", metavar="FILE", help="write the report to FILE instead of stdout")
    scan_p.set_defaults(func=_cmd_scan)

    clean_p = sub.add_parser(
        "clean",
        help="print a deletion plan (dry-run); --apply actually removes the selected artifacts",
    )
    _add_scan_filters(clean_p)
    clean_p.add_argument(
        "--apply",
        action="store_true",
        help="actually delete the selected artifacts (guarded: only paths inside PATH, never symlinks)",
    )
    clean_p.add_argument("--format", choices=FORMATS, default=None, help="output format (default: text)")
    clean_p.add_argument("--output", metavar="FILE", help="write the report to FILE instead of stdout")
    clean_p.set_defaults(func=_cmd_clean)

    rules_p = sub.add_parser("rules", help="list the artifact catalog")
    rules_p.add_argument("--format", choices=("text", "json"), default="text", help="output format (default: text)")
    rules_p.set_defaults(func=_cmd_rules)

    version_p = sub.add_parser("version", help="print the version")
    version_p.set_defaults(func=_cmd_version)

    return parser


def _cmd_scan(args: argparse.Namespace) -> int:
    result = scan_path(
        args.path,
        min_mb=args.min_mb,
        older_than_days=args.older_than_days,
        categories=args.category,
        max_depth=args.max_depth,
        exclude=args.exclude,
        now=args.now,
    )
    fmt = resolve_format(args.format, args.output)
    _emit(render_scan(result, __version__, fmt), args.output)
    if args.fail_over_mb is not None and result.total_bytes > args.fail_over_mb * MIB:
        print(
            f"{TOOL_NAME}: {format_bytes(result.total_bytes)} reclaimable exceeds --fail-over-mb "
            f"{args.fail_over_mb:g} ({format_bytes(int(args.fail_over_mb * MIB))})",
            file=sys.stderr,
        )
        return EXIT_OVER
    return EXIT_OK


def _cmd_clean(args: argparse.Namespace) -> int:
    result = scan_path(
        args.path,
        min_mb=args.min_mb,
        older_than_days=args.older_than_days,
        categories=args.category,
        max_depth=args.max_depth,
        exclude=args.exclude,
        now=args.now,
    )
    plan = build_clean_plan(result, args.path, apply=args.apply)
    fmt = resolve_format(args.format, args.output)
    _emit(render_clean(plan, __version__, fmt), args.output)
    if plan.failed:
        for result_item in plan.failed:
            print(
                f"{TOOL_NAME}: failed to remove {result_item.item.path}: {result_item.error}",
                file=sys.stderr,
            )
        return EXIT_ERROR
    if args.fail_over_mb is not None and result.total_bytes > args.fail_over_mb * MIB:
        print(
            f"{TOOL_NAME}: {format_bytes(result.total_bytes)} selected exceeds --fail-over-mb "
            f"{args.fail_over_mb:g} ({format_bytes(int(args.fail_over_mb * MIB))})",
            file=sys.stderr,
        )
        return EXIT_OVER
    return EXIT_OK


def _cmd_rules(args: argparse.Namespace) -> int:
    sys.stdout.write(render_rules(__version__, args.format))
    return EXIT_OK


def _cmd_version(_args: argparse.Namespace) -> int:
    print(f"{TOOL_NAME} {__version__}")
    return EXIT_OK


def main(argv: list[str] | None = None) -> int:
    raw = list(sys.argv[1:] if argv is None else argv)
    parser = build_parser()
    try:
        args = parser.parse_args(normalize_argv(raw))
    except SystemExit as exc:
        # argparse exits with 2 on usage errors and 0 for --help/--version; return the code instead.
        return exc.code if isinstance(exc.code, int) else EXIT_ERROR
    try:
        return args.func(args)
    except (CliError, ScanError, CleanError) as exc:
        print(f"{TOOL_NAME}: error: {exc}", file=sys.stderr)
        return EXIT_ERROR
