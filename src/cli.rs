//! Command-line interface for uv-cache-slim (argparse-compatible flags, help and exit codes).

use std::fs;
use std::io::Write;

use crate::clean::{build_clean_plan, CleanPlan};
use crate::helptext::{
    CLEAN_HELP, CLEAN_USAGE, RULES_HELP, RULES_USAGE, SCAN_HELP, SCAN_USAGE, TOP_HELP, TOP_USAGE,
    VERSION_HELP,
};
use crate::isotime::{parse_iso_datetime, ParsedNow};
use crate::render::{render_clean, render_rules, render_scan, resolve_format, FORMATS};
use crate::rules::py_repr_str;
use crate::scan::{format_bytes, scan_path, ScanOptions, MIB};
use crate::{TOOL_NAME, VERSION};

pub const EXIT_OK: i32 = 0;
pub const EXIT_OVER: i32 = 1;
pub const EXIT_ERROR: i32 = 2;
pub const COMMANDS: [&str; 4] = ["scan", "clean", "rules", "version"];

#[derive(Debug, Clone, Default)]
pub struct FilterArgs {
    pub min_mb: f64,
    pub older_than_days: Option<i64>,
    pub categories: Vec<String>,
    pub max_depth: Option<i64>,
    pub exclude: Vec<String>,
    pub now: Option<ParsedNow>,
}

impl FilterArgs {
    fn to_scan_options(&self, root: &str) -> ScanOptions {
        ScanOptions {
            root: root.to_string(),
            min_mb: self.min_mb,
            older_than_days: self.older_than_days,
            categories: self.categories.clone(),
            max_depth: self.max_depth,
            exclude: self.exclude.clone(),
            now: self.now,
        }
    }
}

#[derive(Debug)]
pub enum Command {
    Scan {
        path: String,
        filters: FilterArgs,
        format: Option<String>,
        output: Option<String>,
        fail_over_mb: Option<f64>,
    },
    Clean {
        path: String,
        filters: FilterArgs,
        apply: bool,
        format: Option<String>,
        output: Option<String>,
        fail_over_mb: Option<f64>,
    },
    Rules {
        format: String,
    },
    Version,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Action {
    Run(Command),
    Help(String),
    VersionFlag,
}

#[derive(Debug)]
pub struct ParseError {
    pub prog: String,
    pub usage: String,
    pub message: String,
}

impl ParseError {
    fn sub(subcommand: &str, usage: &str, message: String) -> ParseError {
        ParseError {
            prog: format!("{} {}", TOOL_NAME, subcommand),
            usage: usage.to_string(),
            message,
        }
    }

    fn top(message: String) -> ParseError {
        ParseError {
            prog: TOOL_NAME.to_string(),
            usage: TOP_USAGE.to_string(),
            message,
        }
    }
}

/// Make `scan` the default subcommand: `uv-cache-slim .` == `uv-cache-slim scan .`.
pub fn normalize_argv(argv: &[String]) -> Vec<String> {
    if argv.is_empty() {
        return vec!["scan".to_string(), ".".to_string()];
    }
    let first = argv[0].as_str();
    if COMMANDS.contains(&first) || first == "-h" || first == "--help" || first == "--version" {
        return argv.to_vec();
    }
    let mut out = vec!["scan".to_string()];
    out.extend(argv.iter().cloned());
    out
}

fn split_option(arg: &str) -> (&str, Option<&str>) {
    if arg.starts_with("--") {
        if let Some((name, value)) = arg.split_once('=') {
            return (name, Some(value));
        }
    }
    (arg, None)
}

fn take_value(
    sub: &str,
    inline: Option<&str>,
    args: &[String],
    index: &mut usize,
    option: &str,
    usage: &str,
) -> Result<String, ParseError> {
    if let Some(value) = inline {
        return Ok(value.to_string());
    }
    if *index + 1 < args.len() {
        let next = &args[*index + 1];
        if next.starts_with('-') && next.len() > 1 {
            let looks_negative_number = next[1..].chars().all(|c| c.is_ascii_digit() || c == '.');
            if !looks_negative_number {
                return Err(ParseError::sub(
                    sub,
                    usage,
                    format!("argument {}: expected one argument", option),
                ));
            }
        }
        *index += 1;
        return Ok(args[*index].clone());
    }
    Err(ParseError::sub(
        sub,
        usage,
        format!("argument {}: expected one argument", option),
    ))
}

fn type_error(sub: &str, option: &str, message: String, usage: &str) -> ParseError {
    ParseError::sub(sub, usage, format!("argument {}: {}", option, message))
}

fn parse_non_negative_float(
    sub: &str,
    option: &str,
    text: &str,
    usage: &str,
) -> Result<f64, ParseError> {
    let trimmed = text.trim();
    // Python float() accepts "inf"/"nan"/"Infinity" and surrounding whitespace.
    let parsed: Result<f64, _> = trimmed.parse::<f64>();
    let value = match parsed {
        Ok(v) => v,
        Err(_) => {
            return Err(type_error(
                sub,
                option,
                format!("not a number: {}", py_repr_str(text)),
                usage,
            ));
        }
    };
    if value < 0.0 || value.is_nan() {
        return Err(type_error(
            sub,
            option,
            format!("must be >= 0: {}", py_repr_str(text)),
            usage,
        ));
    }
    Ok(value)
}

fn parse_int(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let cleaned = trimmed.replace('_', "");
    cleaned.parse::<i64>().ok()
}

fn parse_non_negative_int(
    sub: &str,
    option: &str,
    text: &str,
    usage: &str,
) -> Result<i64, ParseError> {
    let value = match parse_int(text) {
        Some(v) => v,
        None => {
            return Err(type_error(
                sub,
                option,
                format!("not an integer: {}", py_repr_str(text)),
                usage,
            ));
        }
    };
    if value < 0 {
        return Err(type_error(
            sub,
            option,
            format!("must be >= 0: {}", py_repr_str(text)),
            usage,
        ));
    }
    Ok(value)
}

fn parse_positive_int(sub: &str, option: &str, text: &str, usage: &str) -> Result<i64, ParseError> {
    let value = match parse_int(text) {
        Some(v) => v,
        None => {
            return Err(type_error(
                sub,
                option,
                format!("not an integer: {}", py_repr_str(text)),
                usage,
            ));
        }
    };
    if value < 1 {
        return Err(type_error(
            sub,
            option,
            format!("must be >= 1: {}", py_repr_str(text)),
            usage,
        ));
    }
    Ok(value)
}

fn parse_now_arg(sub: &str, text: &str, usage: &str) -> Result<ParsedNow, ParseError> {
    parse_iso_datetime(text).map_err(|_| {
        type_error(
            sub,
            "--now",
            format!("not an ISO-8601 datetime: {}", py_repr_str(text)),
            usage,
        )
    })
}

fn parse_scan_or_clean(sub: &str, args: &[String]) -> Result<Action, ParseError> {
    let is_clean = sub == "clean";
    let usage = if is_clean { CLEAN_USAGE } else { SCAN_USAGE };
    let mut filters = FilterArgs::default();
    let mut path: Option<String> = None;
    let mut format: Option<String> = None;
    let mut output: Option<String> = None;
    let mut fail_over_mb: Option<f64> = None;
    let mut apply = false;
    let mut unrecognized: Vec<String> = Vec::new();
    let mut only_positional = false;
    let mut i = 0usize;

    while i < args.len() {
        let arg = &args[i];
        if only_positional {
            if path.is_none() {
                path = Some(arg.clone());
            } else {
                unrecognized.push(arg.clone());
            }
            i += 1;
            continue;
        }
        if arg == "--" {
            only_positional = true;
            i += 1;
            continue;
        }
        if arg == "-h" || arg == "--help" {
            return Ok(Action::Help(
                if is_clean { CLEAN_HELP } else { SCAN_HELP }.to_string(),
            ));
        }
        if arg.starts_with("--") {
            let (name, inline) = split_option(arg);
            match name {
                "--min-mb" => {
                    let value = take_value(sub, inline, args, &mut i, "--min-mb", usage)?;
                    filters.min_mb = parse_non_negative_float(sub, "--min-mb", &value, usage)?;
                }
                "--older-than-days" => {
                    let value = take_value(sub, inline, args, &mut i, "--older-than-days", usage)?;
                    filters.older_than_days = Some(parse_non_negative_int(
                        sub,
                        "--older-than-days",
                        &value,
                        usage,
                    )?);
                }
                "--category" => {
                    let value = take_value(sub, inline, args, &mut i, "--category", usage)?;
                    filters.categories.push(value);
                }
                "--max-depth" => {
                    let value = take_value(sub, inline, args, &mut i, "--max-depth", usage)?;
                    filters.max_depth =
                        Some(parse_positive_int(sub, "--max-depth", &value, usage)?);
                }
                "--exclude" => {
                    let value = take_value(sub, inline, args, &mut i, "--exclude", usage)?;
                    filters.exclude.push(value);
                }
                "--now" => {
                    let value = take_value(sub, inline, args, &mut i, "--now", usage)?;
                    filters.now = Some(parse_now_arg(sub, &value, usage)?);
                }
                "--fail-over-mb" => {
                    let value = take_value(sub, inline, args, &mut i, "--fail-over-mb", usage)?;
                    fail_over_mb = Some(parse_non_negative_float(
                        sub,
                        "--fail-over-mb",
                        &value,
                        usage,
                    )?);
                }
                "--apply" if is_clean => {
                    if let Some(v) = inline {
                        return Err(ParseError::sub(
                            sub,
                            usage,
                            format!("argument --apply: ignored explicit argument '{}'", v),
                        ));
                    }
                    apply = true;
                }
                "--format" => {
                    let value = take_value(sub, inline, args, &mut i, "--format", usage)?;
                    if !FORMATS.contains(&value.as_str()) {
                        return Err(ParseError::sub(
                            sub,
                            usage,
                            format!(
                                "argument --format: invalid choice: '{}' (choose from {})",
                                value,
                                FORMATS.join(", ")
                            ),
                        ));
                    }
                    format = Some(value);
                }
                "--output" => {
                    let value = take_value(sub, inline, args, &mut i, "--output", usage)?;
                    output = Some(value);
                }
                _ => unrecognized.push(arg.clone()),
            }
            i += 1;
            continue;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            unrecognized.push(arg.clone());
            i += 1;
            continue;
        }
        if path.is_none() {
            path = Some(arg.clone());
        } else {
            unrecognized.push(arg.clone());
        }
        i += 1;
    }

    if !unrecognized.is_empty() {
        return Err(ParseError::top(format!(
            "unrecognized arguments: {}",
            unrecognized.join(" ")
        )));
    }
    let path = path.unwrap_or_else(|| ".".to_string());
    if is_clean {
        Ok(Action::Run(Command::Clean {
            path,
            filters,
            apply,
            format,
            output,
            fail_over_mb,
        }))
    } else {
        Ok(Action::Run(Command::Scan {
            path,
            filters,
            format,
            output,
            fail_over_mb,
        }))
    }
}

fn parse_rules(args: &[String]) -> Result<Action, ParseError> {
    let mut format = "text".to_string();
    let mut unrecognized: Vec<String> = Vec::new();
    let mut only_positional = false;
    let mut i = 0usize;
    while i < args.len() {
        let arg = &args[i];
        if only_positional {
            unrecognized.push(arg.clone());
            i += 1;
            continue;
        }
        if arg == "--" {
            only_positional = true;
            i += 1;
            continue;
        }
        if arg == "-h" || arg == "--help" {
            return Ok(Action::Help(RULES_HELP.to_string()));
        }
        if arg.starts_with("--") {
            let (name, inline) = split_option(arg);
            match name {
                "--format" => {
                    let value = take_value("rules", inline, args, &mut i, "--format", RULES_USAGE)?;
                    if value != "text" && value != "json" {
                        return Err(ParseError::sub(
                            "rules",
                            RULES_USAGE,
                            format!(
                                "argument --format: invalid choice: '{}' (choose from text, json)",
                                value
                            ),
                        ));
                    }
                    format = value;
                }
                _ => unrecognized.push(arg.clone()),
            }
            i += 1;
            continue;
        }
        if arg.starts_with('-') && arg.len() > 1 {
            unrecognized.push(arg.clone());
            i += 1;
            continue;
        }
        unrecognized.push(arg.clone());
        i += 1;
    }
    if !unrecognized.is_empty() {
        return Err(ParseError::top(format!(
            "unrecognized arguments: {}",
            unrecognized.join(" ")
        )));
    }
    Ok(Action::Run(Command::Rules { format }))
}

fn parse_version(args: &[String]) -> Result<Action, ParseError> {
    let mut unrecognized: Vec<String> = Vec::new();
    for arg in args {
        if arg == "-h" || arg == "--help" {
            return Ok(Action::Help(VERSION_HELP.to_string()));
        }
        if arg == "--" {
            continue;
        }
        unrecognized.push(arg.clone());
    }
    if !unrecognized.is_empty() {
        return Err(ParseError::top(format!(
            "unrecognized arguments: {}",
            unrecognized.join(" ")
        )));
    }
    Ok(Action::Run(Command::Version))
}

/// Parse argv like argparse after `normalize_argv`.
pub fn parse_args(argv: &[String]) -> Result<Action, ParseError> {
    if argv.is_empty() {
        return Err(ParseError::top(
            "the following arguments are required: command".to_string(),
        ));
    }
    let first = argv[0].as_str();
    match first {
        "-h" | "--help" => Ok(Action::Help(TOP_HELP.to_string())),
        "--version" => Ok(Action::VersionFlag),
        "scan" | "clean" => parse_scan_or_clean(first, &argv[1..]),
        "rules" => parse_rules(&argv[1..]),
        "version" => parse_version(&argv[1..]),
        other if other.starts_with('-') => Err(ParseError::top(format!(
            "unrecognized arguments: {}",
            other
        ))),
        other => Err(ParseError::top(format!(
            "argument command: invalid choice: '{}' (choose from scan, clean, rules, version)",
            other
        ))),
    }
}

struct CliError(String);

fn emit(text: &str, output: Option<&str>) -> Result<(), CliError> {
    match output {
        Some(path) => {
            if let Err(err) = fs::write(path, text.as_bytes()) {
                let message = crate::scan::io_strerror(&err);
                return Err(CliError(format!("cannot write {}: {}", path, message)));
            }
            eprintln!("wrote {}", path);
            Ok(())
        }
        None => {
            let stdout = std::io::stdout();
            let mut lock = stdout.lock();
            let _ = lock.write_all(text.as_bytes());
            let _ = lock.flush();
            Ok(())
        }
    }
}

fn fail_over_message(result_total: u64, fail_over_mb: f64, phrase: &str) -> String {
    format!(
        "{}: {} {} --fail-over-mb {} ({})",
        TOOL_NAME,
        format_bytes(result_total),
        phrase,
        crate::render::py_g(fail_over_mb),
        format_bytes((fail_over_mb * MIB) as i64 as u64)
    )
}

fn cmd_scan(
    path: &str,
    filters: &FilterArgs,
    format: Option<&str>,
    output: Option<&str>,
    fail_over_mb: Option<f64>,
) -> Result<i32, CliError> {
    let result = scan_path(&filters.to_scan_options(path)).map_err(CliError)?;
    let fmt = resolve_format(format, output);
    emit(&render_scan(&result, VERSION, &fmt), output)?;
    if let Some(limit) = fail_over_mb {
        if result.total_bytes() as f64 > limit * MIB {
            eprintln!(
                "{}",
                fail_over_message(result.total_bytes(), limit, "reclaimable exceeds")
            );
            return Ok(EXIT_OVER);
        }
    }
    Ok(EXIT_OK)
}

fn cmd_clean(
    path: &str,
    filters: &FilterArgs,
    apply: bool,
    format: Option<&str>,
    output: Option<&str>,
    fail_over_mb: Option<f64>,
) -> Result<i32, CliError> {
    let result = scan_path(&filters.to_scan_options(path)).map_err(CliError)?;
    let total_bytes = result.total_bytes();
    let plan: CleanPlan = build_clean_plan(result, path, apply);
    let fmt = resolve_format(format, output);
    emit(&render_clean(&plan, VERSION, &fmt), output)?;
    if !plan.failed().is_empty() {
        for failed in plan.failed() {
            eprintln!(
                "{}: failed to remove {}: {}",
                TOOL_NAME,
                plan.scan.items[failed.index].path,
                failed.error.as_deref().unwrap_or("")
            );
        }
        return Ok(EXIT_ERROR);
    }
    if let Some(limit) = fail_over_mb {
        if total_bytes as f64 > limit * MIB {
            eprintln!(
                "{}",
                fail_over_message(total_bytes, limit, "selected exceeds")
            );
            return Ok(EXIT_OVER);
        }
    }
    Ok(EXIT_OK)
}

/// Run the CLI with `argv` (arguments after the program name) and return the exit code.
pub fn run(argv: &[String]) -> i32 {
    let normalized = normalize_argv(argv);
    let action = match parse_args(&normalized) {
        Ok(action) => action,
        Err(err) => {
            eprintln!("{}{}: error: {}", err.usage, err.prog, err.message);
            return EXIT_ERROR;
        }
    };
    match action {
        Action::Help(text) => {
            print!("{}", text);
            EXIT_OK
        }
        Action::VersionFlag | Action::Run(Command::Version) => {
            println!("{} {}", TOOL_NAME, VERSION);
            EXIT_OK
        }
        Action::Run(Command::Rules { format }) => {
            print!("{}", render_rules(VERSION, &format));
            EXIT_OK
        }
        Action::Run(Command::Scan {
            path,
            filters,
            format,
            output,
            fail_over_mb,
        }) => match cmd_scan(
            &path,
            &filters,
            format.as_deref(),
            output.as_deref(),
            fail_over_mb,
        ) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("{}: error: {}", TOOL_NAME, err.0);
                EXIT_ERROR
            }
        },
        Action::Run(Command::Clean {
            path,
            filters,
            apply,
            format,
            output,
            fail_over_mb,
        }) => match cmd_clean(
            &path,
            &filters,
            apply,
            format.as_deref(),
            output.as_deref(),
            fail_over_mb,
        ) {
            Ok(code) => code,
            Err(err) => {
                eprintln!("{}: error: {}", TOOL_NAME, err.0);
                EXIT_ERROR
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn normalize_argv_defaults_to_scan() {
        assert_eq!(normalize_argv(&args(&[])), args(&["scan", "."]));
        assert_eq!(normalize_argv(&args(&["."])), args(&["scan", "."]));
        assert_eq!(
            normalize_argv(&args(&["--format", "json", "."])),
            args(&["scan", "--format", "json", "."])
        );
        assert_eq!(normalize_argv(&args(&["scan", "."])), args(&["scan", "."]));
        assert_eq!(
            normalize_argv(&args(&["clean", "."])),
            args(&["clean", "."])
        );
        assert_eq!(normalize_argv(&args(&["rules"])), args(&["rules"]));
        assert_eq!(normalize_argv(&args(&["version"])), args(&["version"]));
        assert_eq!(normalize_argv(&args(&["-h"])), args(&["-h"]));
        assert_eq!(normalize_argv(&args(&["--help"])), args(&["--help"]));
        assert_eq!(normalize_argv(&args(&["--version"])), args(&["--version"]));
    }

    #[test]
    fn scan_parsing_filters_and_flags() {
        let action = parse_args(&args(&[
            "scan",
            "/tmp/work",
            "--min-mb",
            "50",
            "--older-than-days",
            "30",
            "--category",
            "node,python-env",
            "--category",
            "build",
            "--max-depth",
            "3",
            "--exclude",
            "legacy",
            "--now",
            "2026-12-30T04:00:00+09:00",
            "--fail-over-mb",
            "1024",
            "--format",
            "json",
            "--output",
            "cache.json",
        ]))
        .unwrap();
        match action {
            Action::Run(Command::Scan {
                path,
                filters,
                format,
                output,
                fail_over_mb,
            }) => {
                assert_eq!(path, "/tmp/work");
                assert_eq!(filters.min_mb, 50.0);
                assert_eq!(filters.older_than_days, Some(30));
                assert_eq!(filters.categories, vec!["node,python-env", "build"]);
                assert_eq!(filters.max_depth, Some(3));
                assert_eq!(filters.exclude, vec!["legacy"]);
                assert_eq!(
                    filters.now.unwrap().isoformat_seconds(),
                    "2026-12-30T04:00:00+09:00"
                );
                assert_eq!(fail_over_mb, Some(1024.0));
                assert_eq!(format.as_deref(), Some("json"));
                assert_eq!(output.as_deref(), Some("cache.json"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn clean_parsing_apply_and_default_path() {
        match parse_args(&args(&["clean", "."])).unwrap() {
            Action::Run(Command::Clean { path, apply, .. }) => {
                assert_eq!(path, ".");
                assert!(!apply);
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse_args(&args(&["clean", "--apply"])).unwrap() {
            Action::Run(Command::Clean { path, apply, .. }) => {
                assert_eq!(path, ".");
                assert!(apply);
            }
            other => panic!("unexpected {other:?}"),
        }
        match parse_args(&args(&["scan"])).unwrap() {
            Action::Run(Command::Scan { path, .. }) => assert_eq!(path, "."),
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn argparse_error_messages() {
        let err = parse_args(&args(&["scan", ".", "--format", "xml"])).unwrap_err();
        assert_eq!(
            err.message,
            "argument --format: invalid choice: 'xml' (choose from text, json, markdown)"
        );
        assert_eq!(err.prog, "uv-cache-slim scan");
        assert!(err
            .usage
            .starts_with("usage: uv-cache-slim scan [-h] [--min-mb N]"));
        let err = parse_args(&args(&["scan", ".", "--min-mb", "-1"])).unwrap_err();
        assert_eq!(err.message, "argument --min-mb: must be >= 0: '-1'");
        let err = parse_args(&args(&["scan", ".", "--min-mb", "abc"])).unwrap_err();
        assert_eq!(err.message, "argument --min-mb: not a number: 'abc'");
        let err = parse_args(&args(&["scan", ".", "--older-than-days", "-1"])).unwrap_err();
        assert_eq!(
            err.message,
            "argument --older-than-days: must be >= 0: '-1'"
        );
        let err = parse_args(&args(&["scan", ".", "--older-than-days", "x"])).unwrap_err();
        assert_eq!(
            err.message,
            "argument --older-than-days: not an integer: 'x'"
        );
        let err = parse_args(&args(&["clean", ".", "--max-depth", "0"])).unwrap_err();
        assert_eq!(err.message, "argument --max-depth: must be >= 1: '0'");
        let err = parse_args(&args(&["scan", ".", "--now", "not-a-date"])).unwrap_err();
        assert_eq!(
            err.message,
            "argument --now: not an ISO-8601 datetime: 'not-a-date'"
        );
        let err = parse_args(&args(&["scan", ".", "--fail-over-mb", "-2"])).unwrap_err();
        assert_eq!(err.message, "argument --fail-over-mb: must be >= 0: '-2'");
        let err = parse_args(&args(&["scan", "--min-mb"])).unwrap_err();
        assert_eq!(err.message, "argument --min-mb: expected one argument");
        let err = parse_args(&args(&["scan", ".", "--bogus"])).unwrap_err();
        assert_eq!(err.message, "unrecognized arguments: --bogus");
        assert_eq!(err.prog, "uv-cache-slim");
        let err = parse_args(&args(&["scan", "a", "b"])).unwrap_err();
        assert_eq!(err.message, "unrecognized arguments: b");
        let err = parse_args(&args(&["rules", "--format", "yaml"])).unwrap_err();
        assert_eq!(
            err.message,
            "argument --format: invalid choice: 'yaml' (choose from text, json)"
        );
        let err = parse_args(&args(&["rules", "extra"])).unwrap_err();
        assert_eq!(err.message, "unrecognized arguments: extra");
    }

    #[test]
    fn help_texts_for_subcommands() {
        for (sub, needle) in [
            ("scan", "usage: uv-cache-slim scan [-h] [--min-mb N]"),
            ("clean", "usage: uv-cache-slim clean [-h] [--min-mb N]"),
            (
                "rules",
                "usage: uv-cache-slim rules [-h] [--format {text,json}]",
            ),
            ("version", "usage: uv-cache-slim version [-h]"),
        ] {
            match parse_args(&args(&[sub, "--help"])).unwrap() {
                Action::Help(text) => assert!(text.starts_with(needle), "{sub}: {text}"),
                other => panic!("unexpected {other:?}"),
            }
        }
        match parse_args(&args(&["--help"])).unwrap() {
            Action::Help(text) => {
                assert!(text.starts_with(
                    "usage: uv-cache-slim [-h] [--version] {scan,clean,rules,version} ..."
                ));
            }
            other => panic!("unexpected {other:?}"),
        }
        assert!(matches!(
            parse_args(&args(&["--version"])).unwrap(),
            Action::VersionFlag
        ));
    }

    #[test]
    fn equals_form_and_integer_forms() {
        match parse_args(&args(&[
            "scan",
            "--format=json",
            "--min-mb=1.5",
            "--max-depth=2",
            ".",
        ]))
        .unwrap()
        {
            Action::Run(Command::Scan {
                path,
                filters,
                format,
                ..
            }) => {
                assert_eq!(path, ".");
                assert_eq!(filters.min_mb, 1.5);
                assert_eq!(filters.max_depth, Some(2));
                assert_eq!(format.as_deref(), Some("json"));
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
