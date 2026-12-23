#!/usr/bin/env python3
"""Verify that every path listed in AGENTS.md ## Code map exists in the repo."""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

_PATH_TOKEN_RE = re.compile(r"`([^`]+)`")


def extract_code_map_paths(agents_text: str) -> list[str]:
    in_section = False
    paths: list[str] = []
    for line in agents_text.splitlines():
        if line.startswith("## "):
            if in_section:
                break
            in_section = line.strip() == "## Code map"
            continue
        if not in_section or not line.lstrip().startswith("- "):
            continue
        left = line.split("—", 1)[0]
        for match in _PATH_TOKEN_RE.finditer(left):
            token = match.group(1).strip()
            if "/" in token or token.endswith((".rs", ".py", ".toml", ".json", ".sh", ".md")):
                paths.append(token)
    return paths


def evaluate(repo: Path) -> list[str]:
    agents = repo / "AGENTS.md"
    if not agents.is_file():
        return ["AGENTS.md is missing"]
    paths = extract_code_map_paths(agents.read_text(encoding="utf-8"))
    if not paths:
        return ["AGENTS.md has no paths under ## Code map"]
    missing: list[str] = []
    for rel in paths:
        if not (repo / rel.rstrip("/")).exists():
            missing.append(f"AGENTS.md code map path missing: {rel}")
    return missing


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="code-map", description=__doc__)
    parser.add_argument("--repo", type=Path, default=Path(__file__).resolve().parents[2])
    args = parser.parse_args(argv)
    missing = evaluate(args.repo)
    if missing:
        print("code-map: FAIL", file=sys.stderr)
        print("\n".join(missing), file=sys.stderr)
        return 1
    print("code-map: PASS")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
