#!/usr/bin/env python3
"""Two-tier comment and slop gate for syntax-workout-sdk source files."""

from __future__ import annotations

import argparse
import os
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
CODE_NAMES = frozenset({"justfile"})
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
_MARKER_RE = re.compile(
    r"^(?:(?:WHY|SAFETY|INVARIANT|WORKAROUND):\s+\S+|"
    r"(?:TODO|FIXME)\(#\d+\):\s+\S+|HACK\([^)]+\):\s+\S+)"
)
_HUNK_RE = re.compile(r"^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@")
_HEX40_RE = re.compile(r"^[0-9a-f]{40}$")
_FIXES = {
    "slop-banner": "delete banner/divider comment; use structure or blank lines instead.",
    "slop-step": "delete numbered step narration comment; extract a named helper instead.",
    "slop-commented-code": "delete commented-out dead code; git history keeps old code.",
    "slop-bare-suppression": (
        "fix the underlying issue or name the exact lint rule instead of a bare suppression."
    ),
    "diff-comment": (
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
    path = Path(rel)
    return path.suffix in CODE_EXTS or path.name in CODE_NAMES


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


def _tier2_findings(
    rel: str, comments: list[CommentInfo], added: set[int], tier1: set[int]
) -> list[Finding]:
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
        if c.line in added and c.line not in tier1 and kind is None and not in_ok_block and not is_cont:
            findings.append(Finding(rel, c.line, "diff-comment", c.raw[:60]))
    return findings


def _git_ok(repo: Path, *args: str) -> str | None:
    proc = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True)
    return proc.stdout.strip() if proc.returncode == 0 else None


def _is_ci_repo(repo: Path) -> bool:
    ws = os.environ.get("GITHUB_WORKSPACE", "").strip()
    return not ws or repo.resolve() == Path(ws).resolve()


def _resolve_diff_base(repo: Path, explicit: str | None) -> tuple[str | None, str | None]:
    if explicit is not None:
        ok = _git_ok(repo, "rev-parse", "--verify", explicit)
        return (explicit, None) if ok else (None, f"invalid --diff-base ref: {explicit}")
    if (val := os.environ.get("COMMENT_LINT_BASE", "").strip()) and _git_ok(repo, "rev-parse", "--verify", val):
        return _git_ok(repo, "merge-base", val, "HEAD") or val, None
    if _is_ci_repo(repo):
        if (val := os.environ.get("PR_BASE_SHA", "").strip()) and _git_ok(repo, "rev-parse", "--verify", val):
            return _git_ok(repo, "merge-base", val, "HEAD") or val, None
        if base_ref := os.environ.get("GITHUB_BASE_REF", "").strip():
            for cand in (f"origin/{base_ref}", base_ref):
                if _git_ok(repo, "rev-parse", "--verify", cand):
                    return _git_ok(repo, "merge-base", cand, "HEAD") or cand, None
            return ("HEAD^1", None) if _git_ok(repo, "rev-parse", "--verify", "HEAD^1") else (None, None)
        if os.environ.get("GITHUB_EVENT_NAME") == "push":
            before = os.environ.get("GITHUB_EVENT_BEFORE", "").strip()
            valid = _HEX40_RE.match(before) and before != "0" * 40 and _git_ok(repo, "rev-parse", "--verify", before)
            return (before, None) if valid else (None, None)
    if _git_ok(repo, "rev-parse", "--verify", "HEAD") is None:
        return None, None
    branch = _git_ok(repo, "symbolic-ref", "--short", "-q", "HEAD") or ""
    if branch and branch not in {"main", "master"}:
        for cand in ("origin/master", "master", "origin/main", "main"):
            if _git_ok(repo, "rev-parse", "--verify", cand):
                return _git_ok(repo, "merge-base", cand, "HEAD") or cand, None
        return "HEAD", None
    remote = f"origin/{branch}" if branch else ""
    if (
        remote
        and _git_ok(repo, "rev-parse", "--verify", remote)
        and _git_ok(repo, "merge-base", "--is-ancestor", remote, "HEAD") is not None
        and _git_ok(repo, "rev-parse", remote) != _git_ok(repo, "rev-parse", "HEAD")
    ):
        return remote, None
    return "HEAD", None


def _collect_added_lines(repo: Path, base: str) -> dict[str, set[int]]:
    added: dict[str, set[int]] = {}
    diff = subprocess.run(
        [
            "git", "-C", str(repo), "-c", "core.quotepath=false", "-c", "diff.noprefix=false",
            "-c", "diff.mnemonicPrefix=false", "diff", "-U0", "--no-color", "--diff-filter=AMR", base,
        ],
        capture_output=True,
        text=True,
    )
    current, in_header = None, False
    for line in diff.stdout.splitlines():
        if line.startswith("diff --git "):
            current, in_header = None, True
        elif in_header and line.startswith("+++ b/"):
            current = line[6:]
        elif line.startswith("@@ ") and current is not None and (match := _HUNK_RE.match(line)):
            in_header = False
            start = int(match.group(1))
            count = int(match.group(2)) if match.group(2) is not None else 1
            if count > 0:
                added.setdefault(current, set()).update(range(start, start + count))
    untracked = subprocess.run(
        ["git", "-C", str(repo), "ls-files", "-z", "--others", "--exclude-standard"],
        capture_output=True,
    )
    for rel in untracked.stdout.decode("utf-8", errors="replace").split("\0"):
        if rel and not _is_excluded(rel) and _is_code_file(rel) and (repo / rel).is_file():
            total = len((repo / rel).read_text(encoding="utf-8", errors="replace").splitlines())
            added.setdefault(rel, set()).update(range(1, total + 1))
    return added


def scan_file(rel: str, text: str, added_lines: set[int] | None = None) -> list[Finding]:
    path = Path(rel)
    suffix = path.suffix
    if suffix in {".py", ".pyi"}:
        comments = scan_python_lines(text)
    elif suffix in {".sh", ".yml", ".yaml", ".toml"} or path.name in CODE_NAMES:
        comments = scan_shell_lines(text)
    else:
        comments = scan_slash_lines(text, suffix)
    tier1, tier1_lines = _tier1_findings(rel, comments)
    if added_lines is None:
        return tier1
    return tier1 + _tier2_findings(rel, comments, added_lines, tier1_lines)


def evaluate(
    repo: Path, diff_base: str | None = None, no_diff: bool = False
) -> tuple[list[Finding], str | None]:
    resolved_base, added_map = None, {}
    if not no_diff:
        resolved_base, error = _resolve_diff_base(repo, diff_base)
        if error:
            return [], error
        if resolved_base is not None:
            added_map = _collect_added_lines(repo, resolved_base)
    findings: list[Finding] = []
    for rel in _list_code_files(repo):
        text = (repo / rel).read_text(encoding="utf-8", errors="replace")
        added = added_map.get(rel) if resolved_base is not None else None
        findings.extend(scan_file(rel, text, added))
    return findings, None


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="comment-hygiene", description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--diff-base", default=None)
    parser.add_argument("--no-diff", action="store_true")
    args = parser.parse_args(argv)
    findings, error = evaluate(args.repo, args.diff_base, args.no_diff)
    if error:
        print(f"comment-hygiene: ERROR: {error}", file=sys.stderr)
        return 2
    if findings:
        print("comment-hygiene: FAIL", file=sys.stderr)
        print("\n".join(f.render() for f in findings), file=sys.stderr)
        return 1
    print("comment-hygiene: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
