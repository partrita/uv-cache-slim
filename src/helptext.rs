//! Verbatim `--help` texts and usage lines (Python argparse output, v0.1.0 wording).
pub const TOP_HELP: &str = r#"usage: uv-cache-slim [-h] [--version] {scan,clean,rules,version} ...

Scan Python/JS project trees for regenerable caches and build artifacts
(.venv, __pycache__, node_modules, dist, ...). Read-only by default: clean
only prints a plan unless you pass --apply.

positional arguments:
  {scan,clean,rules,version}
    scan                scan and report artifacts (read-only)
    clean               print a deletion plan (dry-run); --apply actually
                        removes the selected artifacts
    rules               list the artifact catalog
    version             print the version

options:
  -h, --help            show this help message and exit
  --version             show program's version number and exit
"#;
pub const TOP_USAGE: &str = r#"usage: uv-cache-slim [-h] [--version] {scan,clean,rules,version} ...
"#;
pub const SCAN_HELP: &str = r#"usage: uv-cache-slim scan [-h] [--min-mb N] [--older-than-days N]
                          [--category CAT] [--max-depth N] [--exclude GLOB]
                          [--now ISO8601] [--fail-over-mb N]
                          [--format {text,json,markdown}] [--output FILE]
                          [PATH]

positional arguments:
  PATH                  directory tree to scan (default: .)

options:
  -h, --help            show this help message and exit
  --min-mb N            only include artifacts of at least N MiB (default: 0)
  --older-than-days N   only include artifacts whose newest file is at least N
                        whole days old
  --category CAT        only include this category (repeatable or comma-
                        separated)
  --max-depth N         look at most N levels below PATH (PATH/.venv is depth
                        1, PATH/api/.venv is depth 2)
  --exclude GLOB        skip paths/names matching this shell-style glob
                        (repeatable)
  --now ISO8601         evaluate stale days at this time instead of now
                        (reproducible reports)
  --fail-over-mb N      exit 1 when the selected total exceeds N MiB (CI gate)
  --format {text,json,markdown}
                        output format (default: text)
  --output FILE         write the report to FILE instead of stdout
"#;
pub const SCAN_USAGE: &str = r#"usage: uv-cache-slim scan [-h] [--min-mb N] [--older-than-days N]
                          [--category CAT] [--max-depth N] [--exclude GLOB]
                          [--now ISO8601] [--fail-over-mb N]
                          [--format {text,json,markdown}] [--output FILE]
                          [PATH]
"#;
pub const CLEAN_HELP: &str = r#"usage: uv-cache-slim clean [-h] [--min-mb N] [--older-than-days N]
                           [--category CAT] [--max-depth N] [--exclude GLOB]
                           [--now ISO8601] [--fail-over-mb N] [--apply]
                           [--format {text,json,markdown}] [--output FILE]
                           [PATH]

positional arguments:
  PATH                  directory tree to scan (default: .)

options:
  -h, --help            show this help message and exit
  --min-mb N            only include artifacts of at least N MiB (default: 0)
  --older-than-days N   only include artifacts whose newest file is at least N
                        whole days old
  --category CAT        only include this category (repeatable or comma-
                        separated)
  --max-depth N         look at most N levels below PATH (PATH/.venv is depth
                        1, PATH/api/.venv is depth 2)
  --exclude GLOB        skip paths/names matching this shell-style glob
                        (repeatable)
  --now ISO8601         evaluate stale days at this time instead of now
                        (reproducible reports)
  --fail-over-mb N      exit 1 when the selected total exceeds N MiB (CI gate)
  --apply               actually delete the selected artifacts (guarded: only
                        paths inside PATH, never symlinks)
  --format {text,json,markdown}
                        output format (default: text)
  --output FILE         write the report to FILE instead of stdout
"#;
pub const CLEAN_USAGE: &str = r#"usage: uv-cache-slim clean [-h] [--min-mb N] [--older-than-days N]
                           [--category CAT] [--max-depth N] [--exclude GLOB]
                           [--now ISO8601] [--fail-over-mb N] [--apply]
                           [--format {text,json,markdown}] [--output FILE]
                           [PATH]
"#;
pub const RULES_HELP: &str = r#"usage: uv-cache-slim rules [-h] [--format {text,json}]

options:
  -h, --help            show this help message and exit
  --format {text,json}  output format (default: text)
"#;
pub const RULES_USAGE: &str = r#"usage: uv-cache-slim rules [-h] [--format {text,json}]
"#;
pub const VERSION_HELP: &str = r#"usage: uv-cache-slim version [-h]

options:
  -h, --help  show this help message and exit
"#;
pub const VERSION_USAGE: &str = r#"usage: uv-cache-slim version [-h]
"#;
