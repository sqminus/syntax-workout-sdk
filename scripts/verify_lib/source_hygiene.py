#!/usr/bin/env python3
"""Static source-hygiene gate for production Rust crates and bindings."""

from __future__ import annotations

import argparse
import re
import sys
from dataclasses import dataclass
from pathlib import Path

_SCRIPTS_DIR = str(Path(__file__).resolve().parents[1])
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from verify_lib.comment_hygiene import scan_slash_lines  # noqa: E402

PROD_GLOBS = ("crates/*/src", "bindings/*/src")
_TICKET_ID_RE = re.compile(r"\b(?:SYN-N\d+|CT-N\d+|B-\d{3})\b")
_COMMIT_SHA_RE = re.compile(r"\b[0-9a-f]{40}\b")
_PROCESS_WORD_RE = re.compile(
    r"\b(?:device gate|device result|Surveyor|Shipwright|verifier)\b",
    re.IGNORECASE,
)


@dataclass(frozen=True)
class SourceFinding:
    path: str
    line: int
    rule: str
    token: str
    fix: str

    def render(self) -> str:
        return f"{self.path}:{self.line}: [{self.rule}] {self.token!r} — {self.fix}"


def scan_source_text(relpath: str, text: str) -> list[SourceFinding]:
    """Scan one production Rust source file for ticket IDs, SHAs, and process wording."""
    findings: list[SourceFinding] = []
    comments_by_line: dict[int, list[str]] = {}
    for item in scan_slash_lines(text, ".rs"):
        comments_by_line.setdefault(item.line, []).append(item.raw)

    for number, line in enumerate(text.splitlines(), start=1):
        for match in _TICKET_ID_RE.finditer(line):
            findings.append(
                SourceFinding(
                    path=relpath,
                    line=number,
                    rule="ticket-id",
                    token=match.group(0),
                    fix="move card/checklist IDs out of production code into the PR or test name.",
                )
            )
        for match in _COMMIT_SHA_RE.finditer(line):
            findings.append(
                SourceFinding(
                    path=relpath,
                    line=number,
                    rule="hardcoded-sha",
                    token=match.group(0),
                    fix="do not hardcode commit SHAs in production code.",
                )
            )
        for comment in comments_by_line.get(number, []):
            for match in _PROCESS_WORD_RE.finditer(comment):
                findings.append(
                    SourceFinding(
                        path=relpath,
                        line=number,
                        rule="process-wording",
                        token=match.group(0),
                        fix="replace process/workflow wording with domain language.",
                    )
                )
    return findings


def _iter_prod_files(repo: Path) -> list[Path]:
    files: list[Path] = []
    for pattern in PROD_GLOBS:
        for base in sorted(repo.glob(pattern)):
            if base.is_dir():
                files.extend(sorted(base.rglob("*.rs")))
    return files


def evaluate(repo: Path) -> list[SourceFinding]:
    findings: list[SourceFinding] = []
    for path in _iter_prod_files(repo):
        rel = path.relative_to(repo).as_posix()
        findings.extend(scan_source_text(rel, path.read_text(encoding="utf-8")))
    return findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="source-hygiene", description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    args = parser.parse_args(argv)
    findings = evaluate(args.repo)
    if findings:
        print("source-hygiene: FAIL", file=sys.stderr)
        print("\n".join(finding.render() for finding in findings), file=sys.stderr)
        return 1
    print("source-hygiene: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
