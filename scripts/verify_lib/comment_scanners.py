"""Language-aware comment lexers for Rust, Swift, Kotlin, JS/TS, Python, and shell."""

from __future__ import annotations

import io
import re
import tokenize
from typing import NamedTuple

NESTED_BLOCK_EXTS = frozenset({".rs", ".swift", ".kt", ".kts"})
_PY_TRIVIA = frozenset(
    {
        tokenize.COMMENT,
        tokenize.NL,
        tokenize.NEWLINE,
        tokenize.ENCODING,
        tokenize.INDENT,
        tokenize.DEDENT,
        tokenize.ENDMARKER,
    }
)
_ENCODING_RE = re.compile(r"^-\*-\s*coding[:=]|^coding[:=]", re.IGNORECASE)
_SLASH_NEXT_RE = re.compile(r'//|/\*|"|\'|#+"|[bc]?r#*"')
_RUST_CHAR_RE = re.compile(r"'(?:[^'\\]|\\(?:.|x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}))'")
_HEREDOC_RE = re.compile(r"<<(-?)\s*(?:'([^']+)'|\"([^\"]+)\"|\\([A-Za-z_]\w*)|([A-Za-z_]\w*))")


class CommentInfo(NamedTuple):
    line: int
    body: str
    raw: str
    full_line: bool
    is_doc: bool
    is_directive: bool
    in_header: bool
    kind: str
    indent: int
    block_id: int = 0


def scan_python_lines(text: str) -> list[CommentInfo]:
    comments: list[CommentInfo] = []
    seen_code = False
    try:
        for tok in tokenize.generate_tokens(io.StringIO(text).readline):
            if tok.type == tokenize.COMMENT:
                num, col = tok.start
                raw = tok.string
                body = raw[1:].strip()
                full = not tok.line[:col].strip()
                is_dir = (num == 1 and raw.startswith("#!")) or bool(_ENCODING_RE.match(body))
                comments.append(
                    CommentInfo(num, body, raw, full, False, is_dir, not seen_code, "hash", col)
                )
                seen_code = seen_code or not full
            elif tok.type not in _PY_TRIVIA:
                seen_code = True
    except tokenize.TokenError:
        return comments
    return comments


def _scan_shell_code(line: str) -> tuple[int | None, tuple[str, bool] | None]:
    i, quote, arith, heredoc = 0, None, 0, None
    while i < len(line):
        ch = line[i]
        if quote == "'":
            quote = None if ch == "'" else "'"
            i += 1
        elif quote in ('"', "$'"):
            if ch == "\\" and i + 1 < len(line):
                i += 2
            else:
                quote = None if (ch == '"' if quote == '"' else ch == "'") else quote
                i += 1
        elif ch == "\\" and i + 1 < len(line):
            i += 2
        elif line.startswith("$((", i):
            arith, i = arith + 2, i + 3
        elif arith > 0 and ch in "()":
            arith, i = arith + (1 if ch == "(" else -1), i + 1
        elif line.startswith("$'", i):
            quote, i = "$'", i + 2
        elif ch in ('"', "'"):
            quote, i = ch, i + 1
        elif (
            arith == 0
            and line.startswith("<<", i)
            and not line.startswith("<<<", i)
            and (m := _HEREDOC_RE.match(line, i))
        ):
            heredoc = (m.group(2) or m.group(3) or m.group(4) or m.group(5), m.group(1) == "-")
            i = m.end()
        elif ch == "#" and (i == 0 or line[i - 1] in " \t;&|()"):
            return i, heredoc
        else:
            i += 1
    return None, heredoc


def scan_shell_lines(text: str) -> list[CommentInfo]:
    heredoc, seen_code, comments = None, False, []
    for num, line in enumerate(text.splitlines(), 1):
        if heredoc is not None:
            delim, strip_tabs = heredoc
            if (line.lstrip("\t") if strip_tabs else line) == delim:
                heredoc = None
            continue
        idx, found_hd = _scan_shell_code(line)
        if found_hd is not None:
            heredoc = found_hd
        code = line if idx is None else line[:idx]
        if idx is not None:
            raw, body, full = line[idx:], line[idx + 1 :].strip(), not code.strip()
            is_dir = num == 1 and raw.startswith("#!")
            comments.append(
                CommentInfo(num, body, raw, full, False, is_dir, not seen_code, "hash", idx)
            )
            seen_code = seen_code or not full
        elif code.strip():
            seen_code = True
    return comments


def _scan_block_run(line: str, start: int, suffix: str, depth: int) -> tuple[int, int]:
    j, nest = start, suffix in NESTED_BLOCK_EXTS
    while depth > 0:
        close = line.find("*/", j)
        if close == -1:
            return len(line), depth + (line.count("/*", j) if nest else 0)
        if nest and (open_i := line.find("/*", j, close)) != -1:
            depth, j = depth + 1, open_i + 2
            continue
        depth, j = depth - 1, close + 2
    return j, depth


def _open_rust_raw_string(
    line: str, i: int
) -> tuple[int, tuple[str, bool, str | None, bool]] | None:
    j = i + 1 if line[i] in ("b", "c") else i
    if j >= len(line) or line[j] != "r":
        return None
    if i > 0 and (line[i - 1].isalnum() or line[i - 1] == "_"):
        return None
    k = j + 1
    while k < len(line) and line[k] == "#":
        k += 1
    if k < len(line) and line[k] == '"':
        return k + 1, ('"' + "#" * (k - j - 1), True, None, False)
    return None


def _open_string(
    line: str, i: int, suffix: str
) -> tuple[int, tuple[str, bool, str | None, bool]] | None:
    ch = line[i]
    if suffix == ".rs":
        if opened := _open_rust_raw_string(line, i):
            return opened
        if ch == "'":
            if m := _RUST_CHAR_RE.match(line, i):
                return m.end(), ("", False, None, False)
            return None
    if suffix == ".swift" and ch in ("#", '"'):
        j = i
        while j < len(line) and line[j] == "#":
            j += 1
        hashes = j - i
        if line.startswith('"""', j):
            return j + 3, ('"""' + "#" * hashes, True, "\\" + "#" * hashes, False)
        if j < len(line) and line[j] == '"':
            return j + 1, ('"' + "#" * hashes, False, "\\" + "#" * hashes, False)
    if suffix in {".kt", ".kts"} and line.startswith('"""', i):
        return i + 3, ('"""', True, None, True)
    if ch in ('"', "'"):
        return i + 1, (ch, suffix == ".rs", "\\", False)
    return None


def _open_slash_comment(
    line: str, i: int, suffix: str, state: dict[str, object]
) -> tuple[int, CommentInfo] | None:
    if line.startswith("//", i):
        raw = line[i:]
        is_doc = raw.startswith(("///", "//!"))
        body = (raw[3:] if is_doc else raw[2:]).strip()
        return len(line), CommentInfo(
            0, body, raw, not line[:i].strip(), is_doc, False, False, "slash", i
        )
    if line.startswith("/*", i):
        is_doc = (
            line.startswith("/**", i)
            and not line.startswith("/***", i)
            and not line.startswith("/**/", i)
        ) or (suffix == ".rs" and line.startswith("/*!", i))
        end, depth = _scan_block_run(line, i + 2, suffix, 1)
        raw = line[i:end]
        inner = raw[3:] if is_doc else raw[2:]
        if depth == 0:
            inner = inner[:-2]
        bid = int(state["next_id"]) + 1
        state.update(block=depth, block_doc=is_doc, block_id=bid, next_id=bid)
        full = not line[:i].strip() and not line[end:].strip()
        return end, CommentInfo(
            0, inner.strip().lstrip("*").strip(), raw, full, is_doc, False, False, "block", i, bid
        )
    return None


def _advance_string(
    line: str, i: int, active: tuple[str, bool, str | None, bool]
) -> tuple[int, bool]:
    end_delim, _, esc, kt_raw = active
    while i < len(line):
        end_i = line.find(end_delim, i)
        esc_i = line.find(esc, i) if esc is not None else -1
        if esc_i != -1 and (end_i == -1 or esc_i < end_i):
            i = esc_i + len(esc) + 1
            continue
        if end_i == -1:
            return len(line), True
        end = end_i + len(end_delim)
        if kt_raw:
            while end < len(line) and line[end] == '"':
                end += 1
        return end, False
    return len(line), True


def scan_slash_lines(text: str, suffix: str) -> list[CommentInfo]:
    if "//" not in text and "/*" not in text:
        return []
    state: dict[str, object] = {"block": 0, "block_doc": False, "block_id": 0, "next_id": 0, "str": None}
    comments: list[CommentInfo] = []
    for num, line in enumerate(text.splitlines(), 1):
        i = 0
        if int(state["block"]) > 0:
            end, depth = _scan_block_run(line, 0, suffix, int(state["block"]))
            raw = line[:end]
            body = (raw[:-2] if depth == 0 else raw).strip().lstrip("*").strip()
            indent = len(line) - len(line.lstrip())
            comments.append(
                CommentInfo(
                    num, body, raw.strip(), not line[end:].strip(), bool(state["block_doc"]),
                    False, False, "block", indent, int(state["block_id"]),
                )
            )
            i, state["block"] = end, depth
        while i < len(line):
            if state["str"] is not None:
                i, still_open = _advance_string(line, i, state["str"])
                if not still_open:
                    state["str"] = None
                continue
            if (m := _SLASH_NEXT_RE.search(line, i)) is None:
                break
            i = m.start()
            if opened := _open_string(line, i, suffix):
                i, active = opened
                state["str"] = active if active[0] else None
            elif info := _open_slash_comment(line, i, suffix, state):
                i, ci = info
                comments.append(ci._replace(line=num))
            else:
                i += 1
        if state["str"] is not None and not state["str"][1]:
            state["str"] = None
    return comments
