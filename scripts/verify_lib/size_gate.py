#!/usr/bin/env python3
"""Ratcheted file-size (<=400 lines) and function-size (<=50 lines) gate."""

from __future__ import annotations

import argparse
import ast
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path

PROD_RUST_GLOBS = ("crates/*/src", "bindings/*/src")
PROD_PY_ROOTS = ("scripts/verify_lib", "catalog", ".github/scripts")
DEFAULT_ALLOWLIST = "scripts/size-gate-allowlist.json"

_RUST_FN_RE = re.compile(
    r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:default\s+)?(?:const\s+)?(?:async\s+)?"
    r"(?:unsafe\s+)?(?:extern\s+\"[^\"]*\"\s+)?fn\s+([A-Za-z_]\w*)\b"
)
_CFG_TEST_RE = re.compile(r"^\s*#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]")


@dataclass(frozen=True)
class SizeFinding:
    path: str
    line: int
    rule: str
    actual: int
    limit: int
    symbol: str | None = None

    def render(self) -> str:
        target = f"{self.path}:{self.symbol}" if self.symbol else self.path
        return (
            f"{target}:{self.line}: [{self.rule}] {self.actual} lines exceeds limit {self.limit} "
            "— split into smaller modules or helpers."
        )


def _iter_prod_files(repo: Path) -> list[Path]:
    files: list[Path] = []
    for pattern in PROD_RUST_GLOBS:
        for base in sorted(repo.glob(pattern)):
            if base.is_dir():
                files.extend(sorted(base.rglob("*.rs")))
    for root in PROD_PY_ROOTS:
        base = repo / root
        if base.is_dir():
            for path in sorted(base.rglob("*.py")):
                if not path.name.startswith("test_") and path.name != "__init__.py":
                    files.append(path)
    return files


def _load_allowlist(path: Path) -> tuple[int, int, dict[str, int], dict[str, int]]:
    if not path.is_file():
        return 400, 50, {}, {}
    data = json.loads(path.read_text(encoding="utf-8"))
    max_file = int(data.get("max_file_lines", 400))
    max_func = int(data.get("max_function_lines", 50))
    file_caps = {k: int(v["max_lines"]) for k, v in data.get("files", {}).items()}
    func_caps = {k: int(v["max_lines"]) for k, v in data.get("functions", {}).items()}
    return max_file, max_func, file_caps, func_caps


def _match_rust_raw_string(line: str, i: int) -> tuple[int, str] | None:
    if line[i] not in ("r", "b", "c"):
        return None
    j = i + 1 if line[i] in ("b", "c") else i
    if j >= len(line) or line[j] != "r":
        return None
    if i > 0 and (line[i - 1].isalnum() or line[i - 1] == "_"):
        return None
    k = j + 1
    while k < len(line) and line[k] == "#":
        k += 1
    if k < len(line) and line[k] == '"':
        return k + 1, '"' + "#" * (k - j - 1)
    return None


def _strip_rust_noncode(text: str) -> list[str]:
    out: list[str] = []
    block_depth, in_string = 0, None
    for line in text.splitlines():
        buf: list[str] = []
        i, n = 0, len(line)
        while i < n:
            if block_depth > 0:
                if line.startswith("/*", i):
                    block_depth, i = block_depth + 1, i + 2
                elif line.startswith("*/", i):
                    block_depth, i = block_depth - 1, i + 2
                else:
                    i += 1
                continue
            if in_string is not None:
                if in_string == '"' and line[i] == "\\" and i + 1 < n:
                    i += 2
                elif line.startswith(in_string, i):
                    i, in_string = i + len(in_string), None
                else:
                    i += 1
                continue
            if line.startswith("//", i):
                break
            if line.startswith("/*", i):
                block_depth, i = 1, i + 2
                continue
            if raw := _match_rust_raw_string(line, i):
                i, in_string = raw
                continue
            if line[i] == '"':
                in_string, i = '"', i + 1
                continue
            if line[i] == "'" and (
                m := re.match(r"'(?:[^'\\]|\\(?:.|x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}))'", line[i:])
            ):
                i += m.end()
                continue
            buf.append(line[i])
            i += 1
        out.append("".join(buf))
    return out


def _find_rust_prod_functions(lines: list[str]) -> list[tuple[str, int, int]]:
    results: list[tuple[str, int, int]] = []
    total = len(lines)
    i = 0
    while i < total:
        if _CFG_TEST_RE.match(lines[i]):
            break
        match = _RUST_FN_RE.match(lines[i])
        if not match:
            i += 1
            continue
        name = match.group(1)
        start_line = i + 1
        depth = 0
        opened = False
        ended_semi = False
        j = i
        while j < total:
            for ch in lines[j]:
                if ch == "{":
                    depth += 1
                    opened = True
                elif ch == "}":
                    depth -= 1
                elif ch == ";" and not opened:
                    ended_semi = True
                    break
            if ended_semi or (opened and depth == 0):
                break
            j += 1
        if opened and depth == 0:
            results.append((name, start_line, j - i + 1))
        i += 1
    return results


def scan_rust_sizes(
    relpath: str,
    text: str,
    *,
    max_file_lines: int = 400,
    max_function_lines: int = 50,
    file_caps: dict[str, int] | None = None,
    func_caps: dict[str, int] | None = None,
) -> list[SizeFinding]:
    findings: list[SizeFinding] = []
    raw_lines = text.splitlines()
    file_limit = (file_caps or {}).get(relpath, max_file_lines)
    if len(raw_lines) > file_limit:
        findings.append(SizeFinding(relpath, len(raw_lines), "file-too-long", len(raw_lines), file_limit))

    stripped = _strip_rust_noncode(text)
    seen: dict[str, int] = {}
    for name, start_line, span in _find_rust_prod_functions(stripped):
        seen[name] = seen.get(name, 0) + 1
        sym = name if seen[name] == 1 else f"{name}#{seen[name]}"
        func_limit = (func_caps or {}).get(f"{relpath}:{sym}", max_function_lines)
        if span > func_limit:
            findings.append(SizeFinding(relpath, start_line, "function-too-long", span, func_limit, sym))
    return findings


def scan_python_sizes(
    relpath: str,
    text: str,
    *,
    max_file_lines: int = 400,
    max_function_lines: int = 50,
    file_caps: dict[str, int] | None = None,
    func_caps: dict[str, int] | None = None,
) -> list[SizeFinding]:
    findings: list[SizeFinding] = []
    lines = text.splitlines()
    file_limit = (file_caps or {}).get(relpath, max_file_lines)
    if len(lines) > file_limit:
        findings.append(SizeFinding(relpath, len(lines), "file-too-long", len(lines), file_limit))

    tree = ast.parse(text, filename=relpath)
    for node in ast.walk(tree):
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)):
            span = (node.end_lineno or node.lineno) - node.lineno + 1
            key = f"{relpath}:{node.name}"
            func_limit = (func_caps or {}).get(key, max_function_lines)
            if span > func_limit:
                findings.append(
                    SizeFinding(relpath, node.lineno, "function-too-long", span, func_limit, node.name)
                )
    return findings


def evaluate(repo: Path, *, allowlist: Path | None = None) -> list[SizeFinding]:
    allowlist_path = allowlist if allowlist is not None else repo / DEFAULT_ALLOWLIST
    max_file, max_func, file_caps, func_caps = _load_allowlist(allowlist_path)
    findings: list[SizeFinding] = []
    for path in _iter_prod_files(repo):
        rel = path.relative_to(repo).as_posix()
        text = path.read_text(encoding="utf-8")
        scanner = scan_rust_sizes if path.suffix == ".rs" else scan_python_sizes
        findings.extend(
            scanner(
                rel,
                text,
                max_file_lines=max_file,
                max_function_lines=max_func,
                file_caps=file_caps,
                func_caps=func_caps,
            )
        )
    return findings


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="size-gate", description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--allowlist", type=Path, default=None)
    args = parser.parse_args(argv)
    findings = evaluate(args.repo, allowlist=args.allowlist)
    if findings:
        print("size-gate: FAIL", file=sys.stderr)
        print("\n".join(finding.render() for finding in findings), file=sys.stderr)
        return 1
    print("size-gate: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
