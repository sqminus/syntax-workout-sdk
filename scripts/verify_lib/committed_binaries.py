#!/usr/bin/env python3
"""Fail when compiled libraries, native bindings, or XCFrameworks are tracked by git."""

from __future__ import annotations

import argparse
import io
import subprocess
import sys
import zipfile
from dataclasses import dataclass
from pathlib import Path

_SUFFIXES = (".so", ".a", ".dylib", ".dll", ".node", ".whl", ".rlib", ".rmeta")
_FIX = (
    "remove it from git. Build artifacts come from CI/release workflows and must not be "
    "committed (.xcframework, .so, .a, .dylib, .dll, .node, .whl, or zips containing them)."
)


@dataclass(frozen=True)
class Finding:
    path: str
    line: int
    rule: str
    token: str
    fix: str

    def render(self) -> str:
        return f"{self.path}:{self.line}: [{self.rule}] {self.token!r} — {self.fix}"


def is_binary_relpath(path: str) -> bool:
    """True for an XCFramework member or compiled native library path."""
    normalized = path.replace("\\", "/").rstrip("/")
    parts = [part for part in normalized.split("/") if part not in ("", ".")]
    if any(part.lower().endswith(".xcframework") for part in parts):
        return True
    return normalized.lower().endswith(_SUFFIXES)


def evaluate(repo: Path) -> list[Finding]:
    """Scan the git index. Gitignored build artifacts are not findings."""
    try:
        paths = _tracked(repo)
    except RuntimeError as error:
        return [_finding(".", str(error))]
    findings: list[Finding] = []
    for path in paths:
        if is_binary_relpath(path):
            findings.append(_finding(path, path))
            continue
        if path.lower().endswith(".zip"):
            findings.extend(_zip_findings(repo, path))
    return findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="committed-binaries", description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    args = parser.parse_args(argv)
    findings = evaluate(args.repo)
    if findings:
        print("committed-binaries: FAIL", file=sys.stderr)
        print("\n".join(finding.render() for finding in findings), file=sys.stderr)
        return 1
    print("committed-binaries: PASS")
    return 0


def _finding(path: str, token: str) -> Finding:
    return Finding(path=path, line=1, rule="committed-binary", token=token, fix=_FIX)


def _tracked(repo: Path) -> list[str]:
    result = subprocess.run(
        ["git", "ls-files", "-z"],
        cwd=repo,
        check=False,
        capture_output=True,
    )
    if result.returncode != 0:
        detail = result.stderr.decode("utf-8", errors="replace").strip() or "git ls-files failed"
        raise RuntimeError(detail)
    return [item.decode("utf-8", "surrogateescape") for item in result.stdout.split(b"\0") if item]


def _blob(repo: Path, path: str) -> bytes:
    result = subprocess.run(
        ["git", "cat-file", "blob", f":{path}"],
        cwd=repo,
        check=False,
        capture_output=True,
    )
    if result.returncode != 0:
        detail = result.stderr.decode("utf-8", errors="replace").strip() or "git cat-file failed"
        raise OSError(detail)
    return result.stdout


def _zip_findings(repo: Path, path: str) -> list[Finding]:
    try:
        with zipfile.ZipFile(io.BytesIO(_blob(repo, path))) as archive:
            names = [info.filename for info in archive.infolist() if not info.is_dir()]
    except (OSError, zipfile.BadZipFile) as error:
        return [_finding(path, f"unreadable zip ({error})")]
    return [_finding(path, name) for name in names if is_binary_relpath(name)]


if __name__ == "__main__":
    raise SystemExit(main())
