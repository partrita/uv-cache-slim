import pytest

from uv_cache_slim.rules import CATEGORIES, RULES, SAFETY_LEVELS, match_rule, validate_categories


def test_catalog_has_expected_patterns():
    patterns = {rule.pattern for rule in RULES}
    assert patterns == {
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
    }


def test_catalog_metadata_is_valid():
    for rule in RULES:
        assert rule.category in CATEGORIES
        assert rule.safety in SAFETY_LEVELS
        assert rule.kind in ("dir", "file")
        assert rule.advice
        assert rule.description


def test_categories_order_is_stable():
    assert CATEGORIES == ("python-env", "python-cache", "build", "node", "node-build", "coverage")


def test_only_coverage_file_rule_is_kind_file():
    file_rules = [rule for rule in RULES if rule.kind == "file"]
    assert [rule.pattern for rule in file_rules] == [".coverage"]


def test_safety_classification():
    by_pattern = {rule.pattern: rule for rule in RULES}
    for caution in (".venv", "venv", ".tox", "node_modules", ".next"):
        assert by_pattern[caution].safety == "caution"
    for safe in ("__pycache__", ".pytest_cache", ".ruff_cache", ".mypy_cache", "build", "dist", "*.egg-info", "htmlcov", ".coverage"):
        assert by_pattern[safe].safety == "safe"


@pytest.mark.parametrize(
    ("name", "expected"),
    [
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
    ],
)
def test_match_rule_known_names(name, expected):
    rule = match_rule(name)
    assert rule is not None
    assert rule.pattern == expected


@pytest.mark.parametrize("name", ["src", "tests", "coverage", ".git", "README.md", ".coverage.txt", "Node_Modules", "builds"])
def test_match_rule_unknown_or_case_sensitive(name):
    assert match_rule(name) is None


def test_validate_categories_accepts_names_and_commas():
    assert validate_categories(["node", "coverage"]) == ("node", "coverage")
    assert validate_categories(["node,coverage", "node"]) == ("node", "coverage")
    assert validate_categories(None) == ()
    assert validate_categories([]) == ()
    assert validate_categories([""]) == ()


def test_validate_categories_rejects_unknown_with_valid_list():
    with pytest.raises(ValueError) as exc:
        validate_categories(["node", "bogus"])
    message = str(exc.value)
    assert "bogus" in message
    assert "python-env" in message
