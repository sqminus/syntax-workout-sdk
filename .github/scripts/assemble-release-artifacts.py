#!/usr/bin/env python3

from __future__ import annotations

import argparse
import hashlib
import io
import os
import re
import shutil
import sys
import unittest
import zipfile
from dataclasses import dataclass
from pathlib import Path, PurePosixPath, PureWindowsPath

SHA_RE = re.compile(r"^[0-9a-f]{40}$")
HASH_LINE_RE = re.compile(r"^([0-9a-f]{64})  (\S+)$")

IOS_FILES = (
    "SyntaxWorkoutFFI.xcframework.zip",
    "syntax_workout_uniffi.swift",
)
ANDROID_ZIP_NAME = "syntax-workout-android.zip"
SUMS_NAME = "SHA256SUMS"
ANDROID_MEMBERS = (
    "jniLibs/arm64-v8a/libsyntax_workout_uniffi.so",
    "jniLibs/x86_64/libsyntax_workout_uniffi.so",
    "kotlin/com/yuanjiasu/syntax/sdk/syntax_workout_uniffi.kt",
)
ANDROID_IGNORED = "artifact.sha256"
RELEASE_FILES = (
    IOS_FILES[0],
    IOS_FILES[1],
    ANDROID_ZIP_NAME,
)
FORBIDDEN_COMPONENTS = frozenset({".git", ".ssh", ".env", "id_rsa"})
SECRET_MARKERS = (
    ("github_pat_", b"github_pat_"),
    ("-----BEGIN OPENSSH PRIVATE KEY-----", b"-----BEGIN OPENSSH PRIVATE KEY-----"),
    ("-----BEGIN RSA PRIVATE KEY-----", b"-----BEGIN RSA PRIVATE KEY-----"),
    ("-----BEGIN PRIVATE KEY-----", b"-----BEGIN PRIVATE KEY-----"),
)
ZIP_EPOCH = (1980, 1, 1, 0, 0, 0)


class AssembleError(Exception):
    pass


@dataclass(frozen=True)
class IosManifest:
    head_sha: str
    source_commit: str
    hashes: dict[str, str]


def require_commit_sha(value: str) -> str:
    if not SHA_RE.fullmatch(value or ""):
        raise AssembleError("commit sha must be 40 lowercase hex characters")
    return value


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    digest.update(path.read_bytes())
    return digest.hexdigest()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _field(line: str, label: str) -> str | None:
    prefix = f"{label}: "
    if line == label or line.startswith(f"{label}:"):
        if not line.startswith(prefix):
            raise AssembleError(f"iOS SHA256SUMS {label} line is malformed")
        return line[len(prefix) :]
    return None


def parse_ios_manifest(text: str, commit_sha: str) -> IosManifest:
    head = ""
    source = ""
    saw_head = False
    saw_source = False
    hashes: dict[str, str] = {}
    for raw in text.splitlines():
        head_value = _field(raw, "head_sha")
        if head_value is not None:
            if saw_head:
                raise AssembleError("iOS SHA256SUMS repeats head_sha")
            saw_head = True
            head = head_value
            continue
        source_value = _field(raw, "source_commit")
        if source_value is not None:
            if saw_source:
                raise AssembleError("iOS SHA256SUMS repeats source_commit")
            saw_source = True
            source = source_value
            continue
        match = HASH_LINE_RE.fullmatch(raw)
        if match is None:
            shown = raw if len(raw) <= 120 else raw[:120]
            raise AssembleError(f"iOS SHA256SUMS has an unexpected line: {shown!r}")
        digest, name = match.group(1), match.group(2)
        if name in hashes:
            raise AssembleError(f"iOS SHA256SUMS repeats {name}")
        hashes[name] = digest
    if not saw_head:
        raise AssembleError("iOS SHA256SUMS is missing head_sha")
    if not saw_source:
        raise AssembleError("iOS SHA256SUMS is missing source_commit")
    if head != commit_sha or source != commit_sha:
        raise AssembleError(
            f"iOS SHA256SUMS records head_sha {head} and source_commit {source}, "
            f"not commit {commit_sha}"
        )
    expected = set(IOS_FILES)
    if set(hashes) != expected:
        extra = sorted(set(hashes) - expected)
        missing = sorted(expected - set(hashes))
        detail = ""
        if extra:
            detail += " extra: " + ", ".join(extra) + "."
        if missing:
            detail += " missing: " + ", ".join(missing) + "."
        raise AssembleError(
            "iOS SHA256SUMS hash lines must name exactly "
            + " and ".join(IOS_FILES)
            + "."
            + detail
        )
    return IosManifest(head_sha=head, source_commit=source, hashes=hashes)


def assert_safe_relative(rel: str, *, kind: str) -> None:
    posix = PurePosixPath(rel)
    windows = PureWindowsPath(rel)
    if (
        rel.startswith("/")
        or rel.startswith("\\")
        or posix.is_absolute()
        or windows.is_absolute()
        or ".." in rel
    ):
        raise AssembleError(f"refusing {kind} path {rel}")
    parts = [part for part in re.split(r"[/\\]", rel) if part not in ("", ".")]
    if any(part in FORBIDDEN_COMPONENTS for part in parts):
        raise AssembleError(f"refusing {kind} path {rel}")


def _android_parent_dirs() -> set[str]:
    found: set[str] = set()
    for member in ANDROID_MEMBERS:
        parent = str(PurePosixPath(member).parent)
        while parent not in ("", "."):
            found.add(parent)
            parent = str(PurePosixPath(parent).parent)
    return found


def load_android_dist(dist: Path) -> dict[str, bytes]:
    if not dist.is_dir():
        raise AssembleError(f"android dist is not a directory: {dist}")
    allowed_dirs = _android_parent_dirs()
    found: dict[str, bytes] = {}
    for dirpath, dirnames, filenames in os.walk(dist):
        rel_dir = Path(dirpath).relative_to(dist).as_posix()
        if rel_dir != ".":
            assert_safe_relative(rel_dir, kind="android")
            if rel_dir not in allowed_dirs:
                raise AssembleError(f"android dist has an unexpected directory {rel_dir}")
        for dirname in dirnames:
            child = dirname if rel_dir == "." else f"{rel_dir}/{dirname}"
            assert_safe_relative(child, kind="android")
        for filename in filenames:
            rel = filename if rel_dir == "." else f"{rel_dir}/{filename}"
            assert_safe_relative(rel, kind="android")
            if rel == ANDROID_IGNORED:
                continue
            if rel not in ANDROID_MEMBERS:
                raise AssembleError(f"android dist has an unexpected file {rel}")
            found[rel] = (Path(dirpath) / filename).read_bytes()
    missing = [name for name in ANDROID_MEMBERS if name not in found]
    if missing:
        raise AssembleError("android dist is missing " + ", ".join(missing))
    return found


def android_zip_bytes(members: dict[str, bytes]) -> bytes:
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for name in sorted(members):
            info = zipfile.ZipInfo(filename=name, date_time=ZIP_EPOCH)
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, members[name], compress_type=zipfile.ZIP_DEFLATED)
    return buffer.getvalue()


def render_sums(commit_sha: str, ios_hashes: dict[str, str], android_hash: str) -> str:
    lines = [
        f"head_sha: {commit_sha}",
        f"source_commit: {commit_sha}",
        f"{ios_hashes[IOS_FILES[0]]}  {IOS_FILES[0]}",
        f"{ios_hashes[IOS_FILES[1]]}  {IOS_FILES[1]}",
        f"{android_hash}  {ANDROID_ZIP_NAME}",
    ]
    return "\n".join(lines) + "\n"


def _replace_bytes(dest: Path, data: bytes) -> None:
    temporary = dest.with_name(dest.name + ".tmp")
    temporary.write_bytes(data)
    os.replace(temporary, dest)


def hash_lines(text: str) -> dict[str, str]:
    found: dict[str, str] = {}
    for raw in text.splitlines():
        match = HASH_LINE_RE.fullmatch(raw)
        if match is not None:
            found[match.group(2)] = match.group(1)
    return found


def zip_member_blobs(path: Path) -> list[bytes]:
    blobs: list[bytes] = []
    try:
        with zipfile.ZipFile(path) as archive:
            for info in archive.infolist():
                assert_safe_relative(info.filename, kind="zip member")
                if info.is_dir():
                    continue
                blobs.append(archive.read(info))
    except zipfile.BadZipFile as exc:
        raise AssembleError(f"{path.name} is not a readable zip archive") from exc
    except RuntimeError as exc:
        raise AssembleError(f"{path.name} is not a readable zip archive") from exc
    return blobs


def scan_artifacts(out_dir: Path, forbid_texts: list[str]) -> None:
    token = os.environ.get("RELEASE_SCAN_TOKEN", "")
    needles: list[tuple[str, bytes]] = [(label, needle) for label, needle in SECRET_MARKERS]
    for text in forbid_texts:
        if not text:
            continue
        if token and token in text:
            label = "forbidden text"
        else:
            label = f"forbidden text {text!r}"
        needles.append((label, text.encode("utf-8")))
    if token:
        needles.append(("RELEASE_SCAN_TOKEN", token.encode("utf-8")))
    for name in RELEASE_FILES:
        path = out_dir / name
        blobs = [path.read_bytes()]
        if name.endswith(".zip"):
            blobs.extend(zip_member_blobs(path))
        for label, needle in needles:
            if needle and any(needle in blob for blob in blobs):
                raise AssembleError(f"{name} contains {label}")


def assemble(
    ios_dir: Path,
    android_dist: Path,
    out_dir: Path,
    commit_sha: str,
    forbid_texts: list[str],
) -> str:
    commit_sha = require_commit_sha(commit_sha)
    manifest_path = ios_dir / SUMS_NAME
    if not manifest_path.is_file():
        raise AssembleError("iOS dir is missing SHA256SUMS")
    manifest = parse_ios_manifest(manifest_path.read_text(encoding="utf-8"), commit_sha)
    for name in IOS_FILES:
        source = ios_dir / name
        if not source.is_file():
            raise AssembleError(f"iOS dir is missing {name}")
        digest = sha256_file(source)
        if digest != manifest.hashes[name]:
            raise AssembleError(f"{name} does not match the iOS SHA256SUMS hash")
    members = load_android_dist(android_dist)
    out_dir.mkdir(parents=True, exist_ok=True)
    for name in IOS_FILES:
        shutil.copyfile(ios_dir / name, out_dir / name)
    android_bytes = android_zip_bytes(members)
    _replace_bytes(out_dir / ANDROID_ZIP_NAME, android_bytes)
    ios_hashes = {name: sha256_file(out_dir / name) for name in IOS_FILES}
    for name in IOS_FILES:
        if ios_hashes[name] != manifest.hashes[name]:
            raise AssembleError(f"{name} no longer matches the iOS SHA256SUMS hash")
    android_hash = sha256_bytes(android_bytes)
    if sha256_file(out_dir / ANDROID_ZIP_NAME) != android_hash:
        raise AssembleError("syntax-workout-android.zip hash changed after write")
    text = render_sums(commit_sha, ios_hashes, android_hash)
    _replace_bytes(out_dir / SUMS_NAME, text.encode("utf-8"))
    written = (out_dir / SUMS_NAME).read_text(encoding="utf-8")
    if written != text:
        raise AssembleError("SHA256SUMS on disk does not match the release manifest")
    on_disk = {name: sha256_file(out_dir / name) for name in RELEASE_FILES}
    if hash_lines(written) != on_disk:
        raise AssembleError("recomputed release hashes do not match SHA256SUMS")
    for name in IOS_FILES:
        if on_disk[name] != manifest.hashes[name]:
            raise AssembleError(f"{name} no longer matches the iOS SHA256SUMS hash")
    scan_artifacts(out_dir, forbid_texts)
    return written


def check_tag(event: str, tag: str, commit_sha: str) -> None:
    if event == "workflow_dispatch":
        return
    if event != "push":
        raise AssembleError(f"event {event} cannot publish release artifacts")
    if not SHA_RE.fullmatch(commit_sha or ""):
        raise AssembleError("push requires a 40-character lowercase commit sha")
    expected = f"sdk-{commit_sha}"
    if tag != expected:
        raise AssembleError(f"tag {tag} is not {expected}")


def _command_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Assemble pinned SDK release artifacts.")
    parser.add_argument("--self-test", action="store_true", help="run unit tests and exit")
    sub = parser.add_subparsers(dest="command")

    assemble_cmd = sub.add_parser("assemble", help="write the four release files")
    assemble_cmd.add_argument("--ios-dir", type=Path, required=True)
    assemble_cmd.add_argument("--android-dist", type=Path, required=True)
    assemble_cmd.add_argument("--out-dir", type=Path, required=True)
    assemble_cmd.add_argument("--commit-sha", required=True)
    assemble_cmd.add_argument("--forbid-text", action="append", default=[])

    check = sub.add_parser("check-tag", help="accept only a push of sdk-<commit sha>")
    check.add_argument("--event", required=True)
    check.add_argument("--tag", required=True)
    check.add_argument("--commit-sha", required=True)
    return parser


def main(argv: list[str] | None = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if argv == ["--self-test"]:
        return run_self_test()
    args = _command_parser().parse_args(argv)
    if args.self_test:
        return run_self_test()
    try:
        if args.command == "assemble":
            text = assemble(
                args.ios_dir,
                args.android_dist,
                args.out_dir,
                args.commit_sha,
                list(args.forbid_text),
            )
            sys.stdout.write(text)
            return 0
        if args.command == "check-tag":
            check_tag(args.event, args.tag, args.commit_sha)
            return 0
    except AssembleError as exc:
        print(exc, file=sys.stderr)
        return 1
    except OSError as exc:
        print(f"release artifact error: {exc}", file=sys.stderr)
        return 1
    _command_parser().print_help(sys.stderr)
    return 2


def run_self_test() -> int:
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(AssembleTests)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


SHA = "59f1514d8f1d158ce0b5303370b0f978b6727766"
OTHER_SHA = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
SCRIPT = Path(__file__).resolve()


def _run(argv: list[str], env: dict[str, str] | None = None):
    import subprocess

    merged = os.environ.copy()
    merged.pop("RELEASE_SCAN_TOKEN", None)
    if env:
        merged.update(env)
    return subprocess.run(
        [sys.executable, str(SCRIPT), *argv],
        check=False,
        capture_output=True,
        text=True,
        env=merged,
    )


def _ios_sums(head: str, source: str, zip_hash: str, swift_hash: str, *, head_line: bool = True) -> str:
    lines = []
    if head_line:
        lines.append(f"head_sha: {head}")
    lines.append(f"source_commit: {source}")
    lines.append(f"{zip_hash}  {IOS_FILES[0]}")
    lines.append(f"{swift_hash}  {IOS_FILES[1]}")
    return "\n".join(lines) + "\n"


class AssembleTests(unittest.TestCase):
    def _tree(
        self,
        root: Path,
        *,
        head: str = SHA,
        source: str = SHA,
        zip_hash: str | None = None,
        swift_text: bytes = b"swift-binding",
        zip_members: dict[str, bytes] | None = None,
        android_extra: dict[str, bytes] | None = None,
        arm: bytes = b"arm64-library",
        x86: bytes = b"x86_64-library",
        kotlin: bytes = b"package com.yuanjiasu.syntax.sdk\n",
        include_checksum: bool = True,
        head_line: bool = True,
    ) -> tuple[Path, Path]:
        ios = root / "ios"
        android = root / "android"
        ios.mkdir()
        members = zip_members or {"SyntaxWorkoutFFI.xcframework/Info.plist": b"plist"}
        zip_path = ios / IOS_FILES[0]
        with zipfile.ZipFile(zip_path, "w") as archive:
            for name, payload in members.items():
                archive.writestr(name, payload)
        swift_path = ios / IOS_FILES[1]
        swift_path.write_bytes(swift_text)
        recorded_zip = zip_hash if zip_hash is not None else sha256_file(zip_path)
        (ios / SUMS_NAME).write_text(
            _ios_sums(
                head,
                source,
                recorded_zip,
                sha256_bytes(swift_text),
                head_line=head_line,
            ),
            encoding="utf-8",
        )
        files = {
            ANDROID_MEMBERS[0]: arm,
            ANDROID_MEMBERS[1]: x86,
            ANDROID_MEMBERS[2]: kotlin,
        }
        if include_checksum:
            files[ANDROID_IGNORED] = b"ignored\n"
        if android_extra:
            files.update(android_extra)
        for rel, payload in files.items():
            path = android / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(payload)
        return ios, android

    def test_happy_path_writes_contract_files(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root)
            out = root / "out"
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(out),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(proc.returncode, 0, proc.stderr)
            sums = (out / SUMS_NAME).read_text(encoding="utf-8")
            self.assertEqual(proc.stdout, sums)
            lines = sums.splitlines()
            self.assertEqual(
                lines,
                [
                    f"head_sha: {SHA}",
                    f"source_commit: {SHA}",
                    f"{sha256_file(ios / IOS_FILES[0])}  {IOS_FILES[0]}",
                    f"{sha256_file(ios / IOS_FILES[1])}  {IOS_FILES[1]}",
                    f"{sha256_file(out / ANDROID_ZIP_NAME)}  {ANDROID_ZIP_NAME}",
                ],
            )
            with zipfile.ZipFile(out / ANDROID_ZIP_NAME) as archive:
                self.assertEqual(archive.namelist(), sorted(ANDROID_MEMBERS))
                for info in archive.infolist():
                    self.assertEqual(info.date_time, ZIP_EPOCH)
                    self.assertEqual(info.compress_type, zipfile.ZIP_DEFLATED)
                self.assertEqual(archive.read(ANDROID_MEMBERS[0]), b"arm64-library")
            again = root / "out-again"
            second = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(again),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(second.returncode, 0, second.stderr)
            self.assertEqual(
                (out / ANDROID_ZIP_NAME).read_bytes(),
                (again / ANDROID_ZIP_NAME).read_bytes(),
            )

    def test_wrong_commit_sha(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root, head=OTHER_SHA, source=OTHER_SHA)
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn(OTHER_SHA, proc.stderr)
            self.assertIn(SHA, proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_extra_android_file(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root, android_extra={"readme.txt": b"nope"})
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn("readme.txt", proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_missing_head_sha(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root, head_line=False)
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn("missing head_sha", proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_tampered_ios_hash(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root, zip_hash="0" * 64)
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn(IOS_FILES[0], proc.stderr)
            self.assertIn("does not match", proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_private_key_in_android_library(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(
                root,
                arm=b"\x7fELF" + b"-----BEGIN OPENSSH PRIVATE KEY-----\n",
            )
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn(ANDROID_ZIP_NAME, proc.stderr)
            self.assertIn("BEGIN OPENSSH PRIVATE KEY", proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_forbid_text(self) -> None:
        import tempfile

        marker = "/Users/runner/work/syntax-workout-sdk"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root, swift_text=f"let home = {marker!r}\n".encode())
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                    "--forbid-text",
                    marker,
                ]
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn(IOS_FILES[1], proc.stderr)
            self.assertIn(marker, proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_release_scan_token_is_not_printed(self) -> None:
        import tempfile

        token = "release-scan-token-9f3c2a-do-not-print"
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root, swift_text=token.encode() + b"\n")
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                ],
                env={"RELEASE_SCAN_TOKEN": token},
            )
            self.assertEqual(proc.returncode, 1)
            self.assertNotIn(token, proc.stdout)
            self.assertNotIn(token, proc.stderr)
            self.assertIn("RELEASE_SCAN_TOKEN", proc.stderr)

    def test_xcframework_zip_rejects_unsafe_member(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ios, android = self._tree(root, zip_members={"../.ssh/id_rsa": b"nope"})
            proc = _run(
                [
                    "assemble",
                    "--ios-dir",
                    str(ios),
                    "--android-dist",
                    str(android),
                    "--out-dir",
                    str(root / "out"),
                    "--commit-sha",
                    SHA,
                ]
            )
            self.assertEqual(proc.returncode, 1)
            self.assertIn("id_rsa", proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_workflow_dispatch_check_tag(self) -> None:
        proc = _run(
            [
                "check-tag",
                "--event",
                "workflow_dispatch",
                "--tag",
                "v1.0.0",
                "--commit-sha",
                "not-a-sha",
            ]
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout, "")
        self.assertEqual(proc.stderr, "")

    def test_push_check_tag_accepts_sdk_sha(self) -> None:
        proc = _run(
            ["check-tag", "--event", "push", "--tag", f"sdk-{SHA}", "--commit-sha", SHA]
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout, "")

    def test_push_check_tag_rejects_version_tag(self) -> None:
        proc = _run(
            ["check-tag", "--event", "push", "--tag", "v1.0.0", "--commit-sha", SHA]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(proc.stderr, f"tag v1.0.0 is not sdk-{SHA}\n")
        self.assertEqual(proc.stdout, "")

    def test_push_check_tag_rejects_mismatched_sha(self) -> None:
        proc = _run(
            [
                "check-tag",
                "--event",
                "push",
                "--tag",
                f"sdk-{OTHER_SHA}",
                "--commit-sha",
                SHA,
            ]
        )
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(proc.stderr, f"tag sdk-{OTHER_SHA} is not sdk-{SHA}\n")
        self.assertEqual(proc.stdout, "")


if __name__ == "__main__":
    sys.exit(main())
