#!/usr/bin/env python3
"""Repo-wide zero-exception comment and slop gate for syntax-workout-sdk."""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path
from typing import NamedTuple

_SCRIPTS_DIR = str(Path(__file__).resolve().parents[1])
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from verify_lib.comment_scanners import (  # noqa: E402
    CommentInfo,
    scan_python_lines,
    scan_shell_lines,
    scan_slash_lines,
)

CODE_EXTS = frozenset(
    {
        ".rs",
        ".swift",
        ".kt",
        ".kts",
        ".py",
        ".pyi",
        ".sh",
        ".js",
        ".mjs",
        ".ts",
        ".yml",
        ".yaml",
        ".toml",
        ".c",
        ".h",
    }
)
EXCLUDED_PARTS = frozenset(
    {
        ".git",
        "archive",
        "generated",
        "fixtures",
        ".build",
        "build",
        "dist",
        "target",
        "node_modules",
        ".venv",
        "venv",
        "__pycache__",
    }
)
EXCLUDED_PREFIXES = (
    "bindings/napi/index.d.ts",
    "bindings/napi/index.js",
    "crates/markdown/tests/oracle",
)

_BANNER_RE = re.compile(r"^(?:[-=*#~_]{4,}|[─═]{2,})")
_STEP_RE = re.compile(r"^(?:Step\s+\d+\b|\d+\.\s+\S)", re.IGNORECASE)
_CODE_DECL_RE = re.compile(
    r"^(?:pub(?:\([^)]*\))?\s+|public|private|fileprivate|internal|open|final|override|"
    r"static|async|mutating|let|var|func|struct|class|enum|actor|import|return|guard|"
    r"if|else|for|while|switch|case|def|val|fun|const|fn|use|mod|impl|trait|type)\b.*[({=:]"
)
_CODE_ASSIGN_RE = re.compile(r"""^[A-Za-z_][\w.)\]"']*\s*=\s*[^=]""")
_CODE_CALL_RE = re.compile(r"^[A-Za-z_][\w.]*\([^)]*\)\s*;?\s*$")
_BARE_SUPPRESS_RE = re.compile(
    r"(?:swiftlint:disable(?::(?:next|this|previous))?(?:\s+all)?\s*$|"
    r"^noqa\s*$|^type:\s*ignore\s*$|^shellcheck\s+disable=\s*$|"
    r"^eslint-disable(?:-next-line|-line)?\s*$|^@ts-(?:ignore|nocheck)\b)",
    re.IGNORECASE,
)
_LICENSE_RE = re.compile(
    r"\b(?:SPDX-License-Identifier|Copyright|Licensed under|Apache License|MIT License)\b",
    re.IGNORECASE,
)
_DIRECTIVE_RE = re.compile(
    r"^(?:noqa:\s*[A-Za-z0-9_,-]+|ruff:\s*noqa:\s*[A-Za-z0-9_,-]+|"
    r"type:\s*ignore\[[^\]]+\]|pyright:\s*ignore\[[^\]]+\]|"
    r"pylint:\s*disable=[A-Za-z0-9_,-]+|pragma:\s*no cover|fmt:\s*(?:off|on)|"
    r"shellcheck\s+(?:disable=SC\d+(?:,SC\d+)*|source=\S+)|"
    r"swiftlint:(?:disable|enable)(?::(?:next|this|previous))?\s+(?!all\b)\S+|"
    r"prettier-ignore|clang-format\s+(?:on|off)|rustfmt::skip|"
    r"eslint-disable(?:-next-line|-line)?\s+\S+|nolint:\S+|@ts-expect-error\s+\S+|"
    r"swift-tools-version:\s*\S+)",
    re.IGNORECASE,
)
_LINK_RE = re.compile(
    r"https?://\S+|\bRFC\s*\d+\b|\bCVE-\d{4}-\d+\b|\b(?:issue|pr|bug|ref|see)\s*#\d+\b|"
    r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+#\d+",
    re.IGNORECASE,
)
_UNFINISHED_RE = re.compile(r"^(?:(?:WHY|SAFETY|INVARIANT|WORKAROUND):\s*)?(?:TODO|FIXME)\b")
_ISSUE_RE = re.compile(r"(?:#\d+\b|/issues/\d+\b)")
_MARKER_RE = re.compile(
    r"^(?:(?:WHY|SAFETY|INVARIANT|WORKAROUND):\s+\S+|"
    r"(?:TODO|FIXME)\(#\d+\):\s+\S+|HACK\([^)]+\):\s+\S+)"
)
_FIXES = {
    "unfinished-work": "resolve the marker or reference its issue, e.g. FIXME(#123): reason.",
    "slop-banner": "delete banner/divider comment; use structure or blank lines instead.",
    "slop-step": "delete numbered step narration comment; extract a named helper instead.",
    "slop-commented-code": "delete commented-out dead code; git history keeps old code.",
    "slop-bare-suppression": (
        "fix the underlying issue or name the exact lint rule instead of a bare suppression."
    ),
    "unallowlisted-comment": (
        "remove narration comment, reshape code so it is self-explanatory, or prefix an "
        "unavoidable external constraint with 'WHY:' / 'SAFETY:' / 'INVARIANT:' or an issue/URL."
    ),
}


class Finding(NamedTuple):
    path: str
    line: int
    rule: str
    token: str

    def render(self) -> str:
        return f"{self.path}:{self.line}: [{self.rule}] {self.token!r} — {_FIXES[self.rule]}"


def _is_excluded(rel: str) -> bool:
    if any(rel == prefix or rel.startswith(prefix + "/") for prefix in EXCLUDED_PREFIXES):
        return True
    return any(part in EXCLUDED_PARTS for part in Path(rel).parts)


def _is_code_file(rel: str) -> bool:
    return Path(rel).suffix in CODE_EXTS


def _list_code_files(repo: Path) -> list[str]:
    proc = subprocess.run(
        ["git", "-C", str(repo), "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
        capture_output=True,
    )
    if proc.returncode == 0:
        items = [p for p in proc.stdout.decode("utf-8", errors="replace").split("\0") if p]
    else:
        items = [p.relative_to(repo).as_posix() for p in repo.rglob("*") if p.is_file()]
    return [
        rel
        for rel in sorted(set(items))
        if not _is_excluded(rel)
        and _is_code_file(rel)
        and (repo / rel).is_file()
        and not (repo / rel).is_symlink()
    ]


def _looks_like_code(body: str) -> bool:
    return bool(
        body
        and not body.startswith("Usage:")
        and (_CODE_DECL_RE.match(body) or _CODE_ASSIGN_RE.match(body) or _CODE_CALL_RE.match(body))
    )


def _tier1_findings(rel: str, comments: list[CommentInfo]) -> tuple[list[Finding], set[int]]:
    findings: list[Finding] = []
    flagged: set[int] = set()
    run: list[CommentInfo] = []
    prev = -10

    def flush() -> None:
        if len(run) >= 2:
            findings.append(Finding(rel, run[0].line, "slop-commented-code", run[0].raw[:60]))
            flagged.update(item.line for item in run)
        run.clear()

    for c in comments:
        if _UNFINISHED_RE.match(c.body) and not _ISSUE_RE.search(c.body):
            findings.append(Finding(rel, c.line, "unfinished-work", c.raw[:60]))
            flagged.add(c.line)
        if c.is_doc or c.is_directive:
            flush()
            prev = c.line
            continue
        if c.full_line and _BANNER_RE.match(c.body):
            findings.append(Finding(rel, c.line, "slop-banner", c.raw[:60]))
            flagged.add(c.line)
        if c.full_line and _STEP_RE.match(c.body):
            findings.append(Finding(rel, c.line, "slop-step", c.raw[:60]))
            flagged.add(c.line)
        if _BARE_SUPPRESS_RE.search(c.body):
            findings.append(Finding(rel, c.line, "slop-bare-suppression", c.raw[:60]))
            flagged.add(c.line)
        if c.full_line and not c.in_header and _looks_like_code(c.body):
            if c.line != prev + 1:
                flush()
            run.append(c)
        else:
            flush()
        prev = c.line
    flush()
    return findings, flagged


def _allowlist_kind(c: CommentInfo) -> str | None:
    if c.is_doc:
        return "doc"
    if c.is_directive or _DIRECTIVE_RE.match(c.body):
        return "directive"
    if _LICENSE_RE.search(c.body):
        return "license"
    if _LINK_RE.search(c.body):
        return "link"
    if _MARKER_RE.match(c.body):
        return "marker"
    return None


def _allowlist_findings(rel: str, comments: list[CommentInfo], tier1: set[int]) -> list[Finding]:
    allowed_blocks = {
        c.block_id for c in comments if c.block_id > 0 and _allowlist_kind(c) is not None
    }
    findings: list[Finding] = []
    prev_cont: CommentInfo | None = None
    for c in comments:
        kind = _allowlist_kind(c)
        in_ok_block = c.block_id > 0 and c.block_id in allowed_blocks
        is_cont = (
            kind is None
            and not in_ok_block
            and c.full_line
            and bool(c.body)
            and prev_cont is not None
            and c.line == prev_cont.line + 1
            and c.kind == prev_cont.kind
            and c.indent == prev_cont.indent
        )
        prev_cont = c if (kind in {"license", "link", "marker"} and c.full_line) or is_cont else None
        if c.line not in tier1 and kind is None and not in_ok_block and not is_cont:
            findings.append(Finding(rel, c.line, "unallowlisted-comment", c.raw[:60]))
    return findings


def scan_file(rel: str, text: str) -> list[Finding]:
    suffix = Path(rel).suffix
    if suffix in {".py", ".pyi"}:
        comments = scan_python_lines(text)
    elif suffix in {".sh", ".yml", ".yaml", ".toml"}:
        comments = scan_shell_lines(text)
    else:
        comments = scan_slash_lines(text, suffix)
    tier1, tier1_lines = _tier1_findings(rel, comments)
    return tier1 + _allowlist_findings(rel, comments, tier1_lines)


def evaluate(repo: Path) -> list[Finding]:
    findings: list[Finding] = []
    for rel in _list_code_files(repo):
        text = (repo / rel).read_text(encoding="utf-8", errors="replace")
        findings.extend(scan_file(rel, text))
    return findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="comment-hygiene", description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    args = parser.parse_args(argv)
    findings = evaluate(args.repo)
    if findings:
        print("comment-hygiene: FAIL", file=sys.stderr)
        print("\n".join(f.render() for f in findings), file=sys.stderr)
        return 1
    print("comment-hygiene: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
