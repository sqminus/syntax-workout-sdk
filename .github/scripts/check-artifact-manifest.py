#!/usr/bin/env python3
"""Choose and check the XCFramework artifact head SHA.

GitHub's pull_request checkout is the merge ref. github.sha and git
rev-parse HEAD are that merge commit, not the PR head. The artifact
manifest records pull_request.head.sha on pull_request, and the commit
SHA on push and workflow_dispatch. source_commit is the same value so
existing pin checks read the head.

The publish gate refuses the artifact when head_sha is missing, does not
match the commit being published, or is the merge ref.

  check-artifact-manifest.py select --checkout-sha <sha>
  check-artifact-manifest.py publish --manifest target/xcframework/SHA256SUMS
  check-artifact-manifest.py --self-test

select and publish read GITHUB_EVENT_NAME, GITHUB_SHA, PR_HEAD_SHA, and
ARTIFACT_HEAD_SHA from the environment. Flags override the environment.
"""

from __future__ import annotations

import argparse
import os
import re
import sys
import unittest
from pathlib import Path

SHA_RE = re.compile(r"^[0-9a-f]{40}$")
HEAD_LINE = re.compile(r"^head_sha: (\S+)$", re.MULTILINE)
SOURCE_LINE = re.compile(r"^source_commit: (\S+)$", re.MULTILINE)

FIXTURES = Path(__file__).resolve().parent / "fixtures" / "artifact-manifest"


class PublishError(Exception):
    """The artifact must not be published."""

    def __init__(self, code: str, message: str) -> None:
        self.code = code
        super().__init__(message)


def _sha(value: str, label: str) -> str:
    if not SHA_RE.fullmatch(value or ""):
        raise PublishError("missing-sha", f"{label} is missing a 40-character lowercase SHA")
    return value


def expected_publish_sha(event_name: str, pr_head_sha: str, commit_sha: str) -> str:
    """The commit this run is allowed to publish.

    pull_request publishes pull_request.head.sha. Every other event
    publishes github.sha, which is the commit that was pushed or dispatched.
    """
    if event_name == "pull_request":
        head = _sha(pr_head_sha, "pull_request.head.sha")
        if SHA_RE.fullmatch(commit_sha or "") and head == commit_sha:
            raise PublishError(
                "merge-ref-sha",
                "pull_request.head.sha equals github.sha. On pull_request, github.sha "
                "is the merge ref (refs/pull/N/merge), not the PR head.",
            )
        return head
    if not event_name:
        raise PublishError("missing-sha", "event name is missing")
    return _sha(commit_sha, f"{event_name} commit SHA")


def parse_manifest(text: str) -> tuple[str, str]:
    """Return (head_sha, source_commit). Missing fields are empty strings."""
    head_match = HEAD_LINE.search(text)
    source_match = SOURCE_LINE.search(text)
    head = head_match.group(1) if head_match else ""
    source = source_match.group(1) if source_match else ""
    return head, source


def assert_publish(text: str, *, event_name: str, pr_head_sha: str, commit_sha: str) -> str:
    """Refuse to publish unless the manifest SHA is the commit being published.

    Returns that SHA. Raises PublishError with code missing-sha, wrong-sha,
    or merge-ref-sha.
    """
    publishing = expected_publish_sha(event_name, pr_head_sha, commit_sha)
    head, source = parse_manifest(text)
    if head == "":
        raise PublishError(
            "missing-sha",
            "artifact manifest is missing head_sha. "
            "On pull_request record pull_request.head.sha, not the merge ref.",
        )
    if not SHA_RE.fullmatch(head):
        raise PublishError(
            "wrong-sha",
            f"head_sha {head!r} is not the commit being published {publishing}",
        )
    if source and source != head:
        raise PublishError(
            "wrong-sha",
            f"source_commit {source} does not match head_sha {head}",
        )
    if event_name == "pull_request" and SHA_RE.fullmatch(commit_sha or "") and head == commit_sha:
        raise PublishError(
            "merge-ref-sha",
            "artifact manifest records the merge ref "
            f"(github.sha {commit_sha}) instead of pull_request.head.sha {publishing}",
        )
    if head != publishing:
        raise PublishError(
            "wrong-sha",
            f"head_sha {head} does not match the commit being published {publishing}",
        )
    return publishing


def select_stamp_sha(
    *,
    event_name: str,
    pr_head_sha: str,
    commit_sha: str,
    checkout_sha: str,
    artifact_head_sha: str,
) -> str:
    """SHA to write into the manifest, or PublishError before any stamp.

    ARTIFACT_HEAD_SHA is the workflow expression result. It must already be
    the publish SHA. On pull_request, github.sha and the checkout SHA are the
    merge ref; stamping either of them is merge-ref-sha.
    """
    publishing = expected_publish_sha(event_name, pr_head_sha, commit_sha)
    if artifact_head_sha == "":
        raise PublishError(
            "missing-sha",
            "refusing to stamp: ARTIFACT_HEAD_SHA is empty. Set it to "
            "pull_request.head.sha on pull_request and github.sha otherwise.",
        )
    if event_name == "pull_request" and artifact_head_sha == commit_sha and artifact_head_sha != publishing:
        raise PublishError(
            "merge-ref-sha",
            "refusing to stamp: ARTIFACT_HEAD_SHA is github.sha, the merge ref, "
            f"not pull_request.head.sha {publishing}",
        )
    if artifact_head_sha != publishing:
        raise PublishError(
            "wrong-sha",
            f"refusing to stamp: ARTIFACT_HEAD_SHA {artifact_head_sha} does not match "
            f"the commit being published {publishing}",
        )
    # INVARIANT: the checkout must be the commit being published. On pull_request
    # that is the PR head; github.sha and the default checkout are the merge ref.
    if checkout_sha and checkout_sha != publishing:
        if event_name == "pull_request" and checkout_sha == commit_sha:
            raise PublishError(
                "merge-ref-sha",
                "refusing to stamp: checkout is the merge ref (github.sha "
                f"{commit_sha}), not pull_request.head.sha {publishing}",
            )
        raise PublishError(
            "wrong-sha",
            f"refusing to stamp: checkout {checkout_sha} is not the commit being published {publishing}",
        )
    return publishing


def _flag_or_env(value: str | None, env_name: str) -> str:
    if value is not None:
        return value
    return os.environ.get(env_name, "")


def _command_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Check the XCFramework artifact head SHA.")
    parser.add_argument("--self-test", action="store_true", help="run unit tests and exit")
    sub = parser.add_subparsers(dest="command")

    select = sub.add_parser("select", help="print the SHA to stamp")
    publish = sub.add_parser("publish", help="refuse to publish unless the manifest matches")
    for command in (select, publish):
        command.add_argument("--event-name", default=None)
        command.add_argument("--pr-head-sha", default=None)
        command.add_argument("--commit-sha", default=None)
    select.add_argument("--checkout-sha", default="")
    select.add_argument("--artifact-head-sha", default=None)
    publish.add_argument("--manifest", type=Path, required=True)
    return parser


def main(argv: list[str] | None = None) -> int:
    argv = list(sys.argv[1:] if argv is None else argv)
    if argv == ["--self-test"]:
        return run_self_test()
    args = _command_parser().parse_args(argv)
    if args.self_test:
        return run_self_test()
    if args.command not in {"select", "publish"}:
        _command_parser().print_help(sys.stderr)
        return 2
    event_name = _flag_or_env(args.event_name, "GITHUB_EVENT_NAME")
    pr_head_sha = _flag_or_env(args.pr_head_sha, "PR_HEAD_SHA")
    commit_sha = _flag_or_env(args.commit_sha, "GITHUB_SHA")
    try:
        if args.command == "select":
            artifact_head_sha = _flag_or_env(args.artifact_head_sha, "ARTIFACT_HEAD_SHA")
            sha = select_stamp_sha(
                event_name=event_name,
                pr_head_sha=pr_head_sha,
                commit_sha=commit_sha,
                checkout_sha=args.checkout_sha,
                artifact_head_sha=artifact_head_sha,
            )
            print(sha)
            return 0
        text = args.manifest.read_text(encoding="utf-8")
        sha = assert_publish(
            text,
            event_name=event_name,
            pr_head_sha=pr_head_sha,
            commit_sha=commit_sha,
        )
    except PublishError as exc:
        print(f"refusing to publish: {exc.code}: {exc}", file=sys.stderr)
        return 1
    except OSError as exc:
        print(f"refusing to publish: missing-sha: {exc}", file=sys.stderr)
        return 1
    print(sha)
    return 0


HEAD = "a" * 40
MERGE = "b" * 40
OTHER = "c" * 40


def _manifest(sha: str, *, source: str | None = None) -> str:
    source_sha = sha if source is None else source
    return f"head_sha: {sha}\nsource_commit: {source_sha}\n{'ab' * 32}  SyntaxWorkoutFFI.xcframework.zip\n"


class ManifestTests(unittest.TestCase):
    def test_fixture_wrong_sha(self) -> None:
        text = (FIXTURES / "wrong-sha.txt").read_text(encoding="utf-8")
        with self.assertRaises(PublishError) as caught:
            assert_publish(text, event_name="push", pr_head_sha="", commit_sha=HEAD)
        self.assertEqual(caught.exception.code, "wrong-sha")
        self.assertIn(OTHER, str(caught.exception))
        self.assertIn(HEAD, str(caught.exception))

    def test_fixture_missing_sha(self) -> None:
        text = (FIXTURES / "missing-sha.txt").read_text(encoding="utf-8")
        self.assertNotIn("head_sha:", text)
        with self.assertRaises(PublishError) as caught:
            assert_publish(text, event_name="pull_request", pr_head_sha=HEAD, commit_sha=MERGE)
        self.assertEqual(caught.exception.code, "missing-sha")
        self.assertIn("missing head_sha", str(caught.exception))

    def test_fixture_merge_ref_sha(self) -> None:
        text = (FIXTURES / "merge-ref-sha.txt").read_text(encoding="utf-8")
        head, source = parse_manifest(text)
        self.assertEqual(head, MERGE)
        self.assertEqual(source, MERGE)
        with self.assertRaises(PublishError) as caught:
            assert_publish(text, event_name="pull_request", pr_head_sha=HEAD, commit_sha=MERGE)
        self.assertEqual(caught.exception.code, "merge-ref-sha")
        self.assertIn("merge ref", str(caught.exception))
        self.assertIn(HEAD, str(caught.exception))

    def test_fixture_good_sha_publishes_head_on_pr_and_commit_on_push(self) -> None:
        text = (FIXTURES / "good-head-sha.txt").read_text(encoding="utf-8")
        self.assertEqual(
            assert_publish(text, event_name="pull_request", pr_head_sha=HEAD, commit_sha=MERGE),
            HEAD,
        )
        self.assertEqual(
            assert_publish(text, event_name="push", pr_head_sha="", commit_sha=HEAD),
            HEAD,
        )
        self.assertEqual(
            assert_publish(text, event_name="workflow_dispatch", pr_head_sha="", commit_sha=HEAD),
            HEAD,
        )

    def test_select_rejects_merge_ref_and_stamps_head(self) -> None:
        with self.assertRaises(PublishError) as caught:
            select_stamp_sha(
                event_name="pull_request",
                pr_head_sha=HEAD,
                commit_sha=MERGE,
                checkout_sha=MERGE,
                artifact_head_sha=MERGE,
            )
        self.assertEqual(caught.exception.code, "merge-ref-sha")
        with self.assertRaises(PublishError) as caught:
            select_stamp_sha(
                event_name="pull_request",
                pr_head_sha=HEAD,
                commit_sha=MERGE,
                checkout_sha=MERGE,
                artifact_head_sha=HEAD,
            )
        self.assertEqual(caught.exception.code, "merge-ref-sha")
        self.assertIn("merge ref", str(caught.exception))
        self.assertEqual(
            select_stamp_sha(
                event_name="pull_request",
                pr_head_sha=HEAD,
                commit_sha=MERGE,
                checkout_sha=HEAD,
                artifact_head_sha=HEAD,
            ),
            HEAD,
        )

    def test_select_push_requires_the_commit_being_published(self) -> None:
        self.assertEqual(
            select_stamp_sha(
                event_name="push",
                pr_head_sha="",
                commit_sha=HEAD,
                checkout_sha=HEAD,
                artifact_head_sha=HEAD,
            ),
            HEAD,
        )
        with self.assertRaises(PublishError) as caught:
            select_stamp_sha(
                event_name="push",
                pr_head_sha="",
                commit_sha=HEAD,
                checkout_sha=HEAD,
                artifact_head_sha=OTHER,
            )
        self.assertEqual(caught.exception.code, "wrong-sha")
        with self.assertRaises(PublishError) as caught:
            select_stamp_sha(
                event_name="workflow_dispatch",
                pr_head_sha="",
                commit_sha=HEAD,
                checkout_sha=OTHER,
                artifact_head_sha=HEAD,
            )
        self.assertEqual(caught.exception.code, "wrong-sha")

    def test_missing_pr_head_and_empty_artifact_sha(self) -> None:
        with self.assertRaises(PublishError) as caught:
            expected_publish_sha("pull_request", "", MERGE)
        self.assertEqual(caught.exception.code, "missing-sha")
        with self.assertRaises(PublishError) as caught:
            select_stamp_sha(
                event_name="pull_request",
                pr_head_sha=HEAD,
                commit_sha=MERGE,
                checkout_sha=MERGE,
                artifact_head_sha="",
            )
        self.assertEqual(caught.exception.code, "missing-sha")

    def test_source_commit_must_equal_head_sha(self) -> None:
        text = _manifest(HEAD, source=OTHER)
        with self.assertRaises(PublishError) as caught:
            assert_publish(text, event_name="push", pr_head_sha="", commit_sha=HEAD)
        self.assertEqual(caught.exception.code, "wrong-sha")

    def test_cli_publish_refuses_the_three_bad_fixtures(self) -> None:
        import subprocess

        script = Path(__file__).resolve()
        cases = (
            ("wrong-sha.txt", "push", "", HEAD, "wrong-sha"),
            ("missing-sha.txt", "pull_request", HEAD, MERGE, "missing-sha"),
            ("merge-ref-sha.txt", "pull_request", HEAD, MERGE, "merge-ref-sha"),
        )
        for name, event, pr_head, commit, code in cases:
            env = os.environ.copy()
            env.update(
                {
                    "GITHUB_EVENT_NAME": event,
                    "PR_HEAD_SHA": pr_head,
                    "GITHUB_SHA": commit,
                }
            )
            proc = subprocess.run(
                [sys.executable, str(script), "publish", "--manifest", str(FIXTURES / name)],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 1, proc.stderr)
            self.assertIn("refusing to publish", proc.stderr)
            self.assertIn(code, proc.stderr)
            self.assertEqual(proc.stdout, "")

    def test_cli_publish_accepts_the_good_fixture(self) -> None:
        import subprocess

        script = Path(__file__).resolve()
        env = os.environ.copy()
        env.update(
            {
                "GITHUB_EVENT_NAME": "pull_request",
                "PR_HEAD_SHA": HEAD,
                "GITHUB_SHA": MERGE,
                "ARTIFACT_HEAD_SHA": HEAD,
            }
        )
        proc = subprocess.run(
            [sys.executable, str(script), "publish", "--manifest", str(FIXTURES / "good-head-sha.txt")],
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), HEAD)

        env["GITHUB_EVENT_NAME"] = "push"
        env["PR_HEAD_SHA"] = ""
        env["GITHUB_SHA"] = HEAD
        env["ARTIFACT_HEAD_SHA"] = HEAD
        proc = subprocess.run(
            [
                sys.executable,
                str(script),
                "select",
                "--checkout-sha",
                HEAD,
            ],
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stdout.strip(), HEAD)

    def test_build_and_ci_wire_the_head_sha(self) -> None:
        root = Path(__file__).resolve().parents[2]
        script = (root / "bindings/swift/scripts/build-xcframework.sh").read_text(encoding="utf-8")
        self.assertIn("check-artifact-manifest.py", script)
        self.assertIn(" select ", script)
        self.assertIn(" publish ", script)
        self.assertIn("head_sha:", script)
        workflow = (root / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        expression = (
            "github.event_name == 'pull_request' && "
            "github.event.pull_request.head.sha || github.sha"
        )
        self.assertIn(expression, workflow)
        ios = workflow.index("ios-xcframework:")
        upload = ios + re.search(r"actions/upload-artifact@v\d+", workflow[ios:]).start()
        self.assertLess(workflow.index("check-artifact-manifest.py publish"), upload)
        publish = (root / ".github/workflows/publish.yml").read_text(encoding="utf-8")
        self.assertNotIn("check-artifact-manifest.py", publish)
        self.assertNotIn("ARTIFACT_HEAD_SHA", publish)


def run_self_test() -> int:
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(ManifestTests)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
