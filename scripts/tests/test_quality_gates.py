"""Unit tests for scripts/verify_lib quality gates."""

from __future__ import annotations

import unittest
from pathlib import Path

from verify_lib.code_map import extract_code_map_paths
from verify_lib.comment_hygiene import scan_file
from verify_lib.committed_binaries import is_binary_relpath
from verify_lib.size_gate import scan_python_sizes, scan_rust_sizes
from verify_lib.source_hygiene import scan_source_text


class CommentHygieneTests(unittest.TestCase):
    def test_unfinished_markers_need_issues_even_in_allowed_comments(self) -> None:
        src = (
            'let message = "FIXME: example";\n'
            "// WHY: FIXME: handle empty sets\n"
            "/// TODO: handle empty sets\n"
            "// FIXME(#123): handle empty sets\n"
            "// TODO: handle empty sets https://github.com/example/sdk/issues/123\n"
        )
        findings = scan_file("crates/core/src/lib.rs", src)
        self.assertEqual([(f.line, f.rule) for f in findings], [(2, "unfinished-work"), (3, "unfinished-work")])

    def test_catches_ascii_and_unicode_banners(self) -> None:
        src = "// ---- section ----\nfn a() {}\n// ── helpers ──\nfn b() {}\n"
        rules = [f.rule for f in scan_file("crates/core/src/lib.rs", src)]
        self.assertEqual(rules, ["slop-banner", "slop-banner"])

    def test_catches_steps_and_commented_out_code(self) -> None:
        src = "fn a() {\n    // Step 1: parse\n    // let x = 1;\n    // let y = 2;\n}\n"
        rules = [f.rule for f in scan_file("crates/core/src/lib.rs", src)]
        self.assertEqual(rules, ["slop-step", "slop-commented-code"])

    def test_handles_rust_lifetimes_and_raw_strings(self) -> None:
        src = (
            "pub fn parse<'a>(s: &'a str) -> &'a str {\n"
            '    let banner = r#"// ---- not a comment ----"#;\n'
            "    s\n"
            "}\n"
        )
        self.assertEqual(scan_file("crates/core/src/lib.rs", src), [])

    def test_allows_doc_and_why_but_blocks_narration_repo_wide(self) -> None:
        src = (
            "/// Public API doc.\n"
            "pub fn f() {\n"
            "    // WHY: upstream parser requires CRLF normalization.\n"
            "    let x = 1;\n"
            "    // Add one to x.\n"
            "}\n"
        )
        findings = scan_file("crates/core/src/lib.rs", src)
        self.assertEqual([(f.line, f.rule) for f in findings], [(5, "unallowlisted-comment")])

    def test_bare_suppression_in_python(self) -> None:
        src = "x = 1  # noqa\ny = 2  # noqa: E501\n"
        findings = scan_file("scripts/foo.py", src)
        self.assertEqual([(f.line, f.rule) for f in findings], [(1, "slop-bare-suppression")])


class SourceHygieneTests(unittest.TestCase):
    def test_blocks_ticket_id_sha_and_process_wording_in_comments(self) -> None:
        sha = "a" * 40
        src = f"// SYN-N05 and Shipwright\nconst S: &str = \"{sha}\";\n"
        rules = [f.rule for f in scan_source_text("crates/core/src/lib.rs", src)]
        self.assertEqual(rules, ["ticket-id", "process-wording", "hardcoded-sha"])

    def test_ignores_process_words_outside_comments(self) -> None:
        src = 'pub fn verifier() -> &\'static str { "ok" }\n'
        self.assertEqual(scan_source_text("crates/core/src/lib.rs", src), [])


class SizeGateTests(unittest.TestCase):
    def test_rust_function_span_and_cfg_test_cutoff(self) -> None:
        body = "\n".join(f"    let x{i} = {i};" for i in range(60))
        src = f"pub fn big() {{\n{body}\n}}\n#[cfg(test)]\nmod tests {{\n    fn huge_test() {{\n{body}\n    }}\n}}\n"
        findings = scan_rust_sizes("crates/core/src/x.rs", src, max_file_lines=400, max_function_lines=50)
        self.assertEqual([(f.rule, f.symbol) for f in findings], [("function-too-long", "big")])

    def test_python_function_limit(self) -> None:
        body = "\n".join(f"    x = {i}" for i in range(55))
        src = f"def big():\n{body}\n"
        findings = scan_python_sizes("scripts/verify_lib/x.py", src)
        self.assertEqual([(f.rule, f.symbol) for f in findings], [("function-too-long", "big")])


class BinaryAndCodeMapTests(unittest.TestCase):
    def test_binary_detection(self) -> None:
        self.assertTrue(is_binary_relpath("target/SyntaxWorkoutFFI.xcframework/Info.plist"))
        self.assertTrue(is_binary_relpath("bindings/napi/syntax.node"))
        self.assertFalse(is_binary_relpath("crates/core/src/lib.rs"))

    def test_code_map_extracts_repo_paths(self) -> None:
        md = "## Code map\n- `crates/core/src/lib.rs` — core types.\n## Other\n- `nope/missing.rs`\n"
        self.assertEqual(extract_code_map_paths(md), ["crates/core/src/lib.rs"])

    def test_current_repo_scripts_pass_size_gate(self) -> None:
        repo = Path(__file__).resolve().parents[2]
        for path in sorted((repo / "scripts/verify_lib").glob("*.py")):
            if path.name == "__init__.py":
                continue
            rel = path.relative_to(repo).as_posix()
            self.assertEqual(scan_python_sizes(rel, path.read_text(encoding="utf-8")), [])


if __name__ == "__main__":
    unittest.main()
