"""Artifact catalog: which names are regenerable cache/build output, how safe they are, and how to recreate them."""

from __future__ import annotations

from dataclasses import dataclass
from fnmatch import fnmatchcase

SAFETY_SAFE = "safe"
SAFETY_CAUTION = "caution"
SAFETY_LEVELS = (SAFETY_SAFE, SAFETY_CAUTION)


@dataclass(frozen=True)
class ArtifactRule:
    """One artifact name pattern and its metadata.

    ``kind`` is ``"dir"`` for directories and ``"file"`` for single-file artifacts
    (``.coverage``). Matching is by exact name or shell-style glob on the entry name.
    """

    pattern: str
    category: str
    safety: str
    advice: str
    kind: str = "dir"
    description: str = ""


RULES: tuple[ArtifactRule, ...] = (
    ArtifactRule(
        ".venv",
        "python-env",
        SAFETY_CAUTION,
        "uv sync  (or: python -m venv .venv && pip install -r requirements.txt)",
        description="uv / virtualenv Python environment",
    ),
    ArtifactRule(
        "venv",
        "python-env",
        SAFETY_CAUTION,
        "python -m venv venv && pip install -r requirements.txt",
        description="virtualenv named 'venv'",
    ),
    ArtifactRule(
        ".tox",
        "python-env",
        SAFETY_CAUTION,
        "tox --recreate",
        description="tox test environments",
    ),
    ArtifactRule(
        "__pycache__",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically on next import",
        description="compiled Python bytecode cache",
    ),
    ArtifactRule(
        ".pytest_cache",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically by pytest",
        description="pytest cache (lastfailed, nodeids)",
    ),
    ArtifactRule(
        ".ruff_cache",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically by ruff",
        description="ruff lint cache",
    ),
    ArtifactRule(
        ".mypy_cache",
        "python-cache",
        SAFETY_SAFE,
        "recreated automatically by mypy",
        description="mypy type-check cache",
    ),
    ArtifactRule(
        "build",
        "build",
        SAFETY_SAFE,
        "python -m build  /  uv build",
        description="Python build output directory",
    ),
    ArtifactRule(
        "dist",
        "build",
        SAFETY_SAFE,
        "python -m build  /  uv build",
        description="Python distribution output (wheels, sdist)",
    ),
    ArtifactRule(
        "*.egg-info",
        "build",
        SAFETY_SAFE,
        "pip install -e .  (or: uv sync)",
        description="setuptools editable-install metadata",
    ),
    ArtifactRule(
        "node_modules",
        "node",
        SAFETY_CAUTION,
        "npm ci  (or: pnpm install / yarn install)",
        description="npm / pnpm / yarn dependencies",
    ),
    ArtifactRule(
        ".next",
        "node-build",
        SAFETY_CAUTION,
        "npm run build",
        description="Next.js build cache",
    ),
    ArtifactRule(
        "htmlcov",
        "coverage",
        SAFETY_SAFE,
        "pytest --cov",
        description="coverage.py HTML report",
    ),
    ArtifactRule(
        ".coverage",
        "coverage",
        SAFETY_SAFE,
        "pytest --cov",
        kind="file",
        description="coverage.py data file",
    ),
)

CATEGORIES: tuple[str, ...] = tuple(dict.fromkeys(rule.category for rule in RULES))


def match_rule(name: str, rules: tuple[ArtifactRule, ...] = RULES) -> ArtifactRule | None:
    """Return the first rule whose pattern matches ``name`` (case-sensitive), or ``None``."""
    for rule in rules:
        if fnmatchcase(name, rule.pattern):
            return rule
    return None


def validate_categories(categories: list[str] | tuple[str, ...] | None) -> tuple[str, ...]:
    """Validate and de-duplicate category names, raising ``ValueError`` on unknown ones."""
    if not categories:
        return ()
    seen: list[str] = []
    for raw in categories:
        for part in str(raw).split(","):
            name = part.strip()
            if not name:
                continue
            if name not in CATEGORIES:
                raise ValueError(f"unknown category {name!r} (valid: {', '.join(CATEGORIES)})")
            if name not in seen:
                seen.append(name)
    return tuple(seen)
