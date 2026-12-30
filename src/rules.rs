//! Artifact catalog: which names are regenerable cache/build output, how safe they are,
//! and how to recreate them.

use crate::glob::GlobPattern;
use std::sync::OnceLock;

pub const SAFETY_SAFE: &str = "safe";
pub const SAFETY_CAUTION: &str = "caution";
pub const SAFETY_LEVELS: [&str; 2] = [SAFETY_SAFE, SAFETY_CAUTION];

/// One artifact name pattern and its metadata.
///
/// `kind` is `"dir"` for directories and `"file"` for single-file artifacts (`.coverage`).
/// Matching is by exact name or shell-style glob on the entry name (case-sensitive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtifactRule {
    pub pattern: &'static str,
    pub category: &'static str,
    pub safety: &'static str,
    pub advice: &'static str,
    pub kind: &'static str,
    pub description: &'static str,
}

const fn rule(
    pattern: &'static str,
    category: &'static str,
    safety: &'static str,
    advice: &'static str,
    kind: &'static str,
    description: &'static str,
) -> ArtifactRule {
    ArtifactRule {
        pattern,
        category,
        safety,
        advice,
        kind,
        description,
    }
}

pub const RULES: [ArtifactRule; 14] = [
    rule(
        ".venv",
        "python-env",
        SAFETY_CAUTION,
        "uv sync  (or: python -m venv .venv && pip install -r requirements.txt)",
        "dir",
        "uv / virtualenv Python environment",
    ),
    rule(
        "venv",
        "python-env",
        SAFETY_CAUTION,
        "python -m venv venv && pip install -r requirements.txt",
        "dir",
        "virtualenv named 'venv'",
    ),
    rule(
        ".tox",
        "python-env",
        SAFETY_CAUTION,
        "tox --recreate",
        "dir",
        "tox test environments",
    ),
    rule(
        "__pycache__",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically on next import",
        "dir",
        "compiled Python bytecode cache",
    ),
    rule(
        ".pytest_cache",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically by pytest",
        "dir",
        "pytest cache (lastfailed, nodeids)",
    ),
    rule(
        ".ruff_cache",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically by ruff",
        "dir",
        "ruff lint cache",
    ),
    rule(
        ".mypy_cache",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically by mypy",
        "dir",
        "mypy type-check cache",
    ),
    rule(
        "build",
        "build",
        SAFETY_SAFE,
        "python -m build  /  uv build",
        "dir",
        "Python build output directory",
    ),
    rule(
        "dist",
        "build",
        SAFETY_SAFE,
        "python -m build  /  uv build",
        "dir",
        "Python distribution output (wheels, sdist)",
    ),
    rule(
        "*.egg-info",
        "build",
        SAFETY_SAFE,
        "pip install -e .  (or: uv sync)",
        "dir",
        "setuptools editable-install metadata",
    ),
    rule(
        "node_modules",
        "node",
        SAFETY_CAUTION,
        "npm ci  (or: pnpm install / yarn install)",
        "dir",
        "npm / pnpm / yarn dependencies",
    ),
    rule(
        ".next",
        "node-build",
        SAFETY_CAUTION,
        "npm run build",
        "dir",
        "Next.js build cache",
    ),
    rule(
        "htmlcov",
        "coverage",
        SAFETY_SAFE,
        "pytest --cov",
        "dir",
        "coverage.py HTML report",
    ),
    rule(
        ".coverage",
        "coverage",
        SAFETY_SAFE,
        "pytest --cov",
        "file",
        "coverage.py data file",
    ),
];

/// Category names in catalog order (first appearance).
pub const CATEGORIES: [&str; 6] = [
    "python-env",
    "python-cache",
    "build",
    "node",
    "node-build",
    "coverage",
];

fn rule_matchers() -> &'static Vec<GlobPattern> {
    static MATCHERS: OnceLock<Vec<GlobPattern>> = OnceLock::new();
    MATCHERS.get_or_init(|| {
        RULES
            .iter()
            .map(|rule| GlobPattern::new(rule.pattern))
            .collect()
    })
}

/// Return the first rule whose pattern matches `name` (case-sensitive), or `None`.
pub fn match_rule(name: &str) -> Option<&'static ArtifactRule> {
    rule_matchers()
        .iter()
        .position(|matcher| matcher.is_match(name))
        .map(|index| &RULES[index])
}

/// Quote a string like Python `repr(str)` for single-line messages.
pub fn py_repr_str(text: &str) -> String {
    let has_single = text.contains('\'');
    let has_double = text.contains('"');
    let quote = if has_single && !has_double { '"' } else { '\'' };
    let mut out = String::with_capacity(text.len() + 2);
    out.push(quote);
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Validate and de-duplicate category names, returning an error message on unknown ones.
pub fn validate_categories(categories: &[String]) -> Result<Vec<String>, String> {
    if categories.is_empty() {
        return Ok(Vec::new());
    }
    let mut seen: Vec<String> = Vec::new();
    for raw in categories {
        for part in raw.split(',') {
            let name = part.trim();
            if name.is_empty() {
                continue;
            }
            if !CATEGORIES.contains(&name) {
                return Err(format!(
                    "unknown category {} (valid: {})",
                    py_repr_str(name),
                    CATEGORIES.join(", ")
                ));
            }
            if !seen.iter().any(|s| s == name) {
                seen.push(name.to_string());
            }
        }
    }
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_expected_patterns() {
        let mut patterns: Vec<&str> = RULES.iter().map(|r| r.pattern).collect();
        patterns.sort_unstable();
        let mut expected = vec![
            ".venv",
            "venv",
            ".tox",
            "__pycache__",
            ".pytest_cache",
            ".ruff_cache",
            ".mypy_cache",
            "build",
            "dist",
            "*.egg-info",
            "node_modules",
            ".next",
            "htmlcov",
            ".coverage",
        ];
        expected.sort_unstable();
        assert_eq!(patterns, expected);
        assert_eq!(RULES.len(), 14);
    }

    #[test]
    fn catalog_metadata_is_valid() {
        for r in &RULES {
            assert!(CATEGORIES.contains(&r.category), "{r:?}");
            assert!(SAFETY_LEVELS.contains(&r.safety), "{r:?}");
            assert!(r.kind == "dir" || r.kind == "file");
            assert!(!r.advice.is_empty());
            assert!(!r.description.is_empty());
        }
    }

    #[test]
    fn categories_order_is_stable() {
        assert_eq!(
            CATEGORIES,
            [
                "python-env",
                "python-cache",
                "build",
                "node",
                "node-build",
                "coverage"
            ]
        );
    }

    #[test]
    fn only_coverage_file_rule_is_kind_file() {
        let file_rules: Vec<&str> = RULES
            .iter()
            .filter(|r| r.kind == "file")
            .map(|r| r.pattern)
            .collect();
        assert_eq!(file_rules, vec![".coverage"]);
    }

    #[test]
    fn safety_classification() {
        let by_pattern = |p: &str| RULES.iter().find(|r| r.pattern == p).unwrap();
        for caution in [".venv", "venv", ".tox", "node_modules", ".next"] {
            assert_eq!(by_pattern(caution).safety, "caution", "{caution}");
        }
        for safe in [
            "__pycache__",
            ".pytest_cache",
            ".ruff_cache",
            ".mypy_cache",
            "build",
            "dist",
            "*.egg-info",
            "htmlcov",
            ".coverage",
        ] {
            assert_eq!(by_pattern(safe).safety, "safe", "{safe}");
        }
    }

    #[test]
    fn match_rule_known_names() {
        for (name, expected) in [
            (".venv", ".venv"),
            ("venv", "venv"),
            (".tox", ".tox"),
            ("__pycache__", "__pycache__"),
            (".pytest_cache", ".pytest_cache"),
            ("my_project.egg-info", "*.egg-info"),
            ("node_modules", "node_modules"),
            (".next", ".next"),
            ("htmlcov", "htmlcov"),
            (".coverage", ".coverage"),
        ] {
            let r = match_rule(name).unwrap_or_else(|| panic!("{name} should match"));
            assert_eq!(r.pattern, expected, "{name}");
        }
    }

    #[test]
    fn match_rule_unknown_or_case_sensitive() {
        for name in [
            "src",
            "tests",
            "coverage",
            ".git",
            "README.md",
            ".coverage.txt",
            "Node_Modules",
            "builds",
        ] {
            assert!(match_rule(name).is_none(), "{name}");
        }
    }

    #[test]
    fn validate_categories_accepts_names_and_commas() {
        assert_eq!(
            validate_categories(&["node".to_string(), "coverage".to_string()]).unwrap(),
            vec!["node", "coverage"]
        );
        assert_eq!(
            validate_categories(&["node,coverage".to_string(), "node".to_string()]).unwrap(),
            vec!["node", "coverage"]
        );
        assert!(validate_categories(&[]).unwrap().is_empty());
        assert!(validate_categories(&["".to_string()]).unwrap().is_empty());
    }

    #[test]
    fn validate_categories_rejects_unknown_with_valid_list() {
        let err = validate_categories(&["node".to_string(), "bogus".to_string()]).unwrap_err();
        assert!(err.contains("bogus"), "{err}");
        assert!(err.contains("python-env"), "{err}");
        assert_eq!(
            err,
            "unknown category 'bogus' (valid: python-env, python-cache, build, node, node-build, coverage)"
        );
    }

    #[test]
    fn py_repr_quotes() {
        assert_eq!(py_repr_str("abc"), "'abc'");
        assert_eq!(py_repr_str("a'b"), "\"a'b\"");
        assert_eq!(py_repr_str("a'b\"c"), "'a\\'b\"c'");
    }
}
