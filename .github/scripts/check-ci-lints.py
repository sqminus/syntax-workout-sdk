#!/usr/bin/env python3
"""Lint workflow concurrency and the XCFramework artifact head SHA.

Same concurrency check as syntax-app's AW-14C lint. GitHub cancels a pending
run when a later run joins the same concurrency group, even when
cancel-in-progress is false. A group shared by master runs can therefore
cancel a queued master run. A workflow or job that sets concurrency and can
run on master — push to master, workflow_dispatch, schedule, and any other
non-pull_request trigger that can hit master — must render github.run_id
into the group for those events. cancel-in-progress may be true only for
pull_request. Literal true on a workflow that also triggers on push fails.

Tag-only and non-master branch filters do not queue a master run, so they
do not need run_id. cancel-in-progress true on those pushes still fails.
This file does not check syntax-app AGENTS.md destination or secret-print
rules, and it has no testflight shared-group exception.

Jobs that build or upload the XCFramework must set ARTIFACT_HEAD_SHA to
pull_request.head.sha on pull_request and github.sha on push and
workflow_dispatch. github.sha on pull_request is the merge ref.

  check-ci-lints.py
  check-ci-lints.py --self-test
  check-ci-lints.py --root <repo>
"""

from __future__ import annotations

import argparse
import re
import sys
import unittest
from dataclasses import dataclass
from pathlib import Path

import yaml

# Private-use sentinels so a literal "github.run_id" in a group string cannot
# satisfy the check. Only the real context values render as these sentinels.
RUN_ID = "\ue000github.run_id\ue001"
HEAD_SHA = "\ue000head.sha\ue001"
MERGE_SHA = "\ue000merge.sha\ue001"
COMMIT_SHA = "\ue000commit.sha\ue001"

# Only a pull_request event may cancel an in-progress run, and only a
# pull_request event may omit github.run_id. pull_request_target is not a
# pull_request.
PR_EVENT = "pull_request"

DEFAULT_BRANCH = "master"

HEAD_SHA_EXPRESSION = (
    "${{ github.event_name == 'pull_request' && "
    "github.event.pull_request.head.sha || github.sha }}"
)
PR_HEAD_EXPRESSION = "${{ github.event.pull_request.head.sha }}"


class WorkflowLoader(yaml.SafeLoader):
    """Safe loader that keeps the workflow key `on` as a string.

    PyYAML 1.1 treats on/off/yes/no as booleans, which hides the `on:` trigger
    map. true/false stay booleans so cancel-in-progress: true is visible.
    """


def _install_workflow_resolvers() -> None:
    resolvers: dict[str, list[tuple[str, re.Pattern[str]]]] = {}
    for key, items in yaml.SafeLoader.yaml_implicit_resolvers.items():
        resolvers[key] = [
            (tag, pattern) for tag, pattern in items if tag != "tag:yaml.org,2002:bool"
        ]
    bool_re = re.compile(r"^(?:true|True|TRUE|false|False|FALSE)$")
    for key in ("t", "T", "f", "F"):
        resolvers.setdefault(key, []).append(("tag:yaml.org,2002:bool", bool_re))
    WorkflowLoader.yaml_implicit_resolvers = resolvers


_install_workflow_resolvers()


@dataclass(frozen=True)
class Finding:
    severity: str
    rule: str
    path: str
    scope: str
    message: str


@dataclass(frozen=True)
class LintResult:
    errors: list[Finding]
    findings: list[Finding]


class EvalError(Exception):
    """A concurrency expression this linter will not treat as safe."""


def default_root() -> Path:
    return Path(__file__).resolve().parents[2]


def make(path: str, scope: str, rule: str, message: str, severity: str = "error") -> Finding:
    return Finding(severity=severity, rule=rule, path=path, scope=scope, message=message)


def load_workflow(text: str) -> object:
    try:
        return yaml.load(text, Loader=WorkflowLoader)
    except yaml.YAMLError as exc:
        raise ValueError(f"workflow YAML could not be parsed: {exc}") from exc


def workflow_on(data: dict) -> object:
    if "on" in data:
        return data["on"]
    if True in data:
        return data[True]
    return None


def parse_triggers(on_value: object) -> dict[str, object]:
    if on_value is None:
        return {}
    if isinstance(on_value, str):
        return {on_value: None}
    if isinstance(on_value, list):
        triggers: dict[str, object] = {}
        for item in on_value:
            if isinstance(item, str):
                triggers[item] = None
            elif isinstance(item, dict):
                for key, value in item.items():
                    triggers[str(key)] = value
            else:
                raise ValueError("workflow `on` list contains an entry that is not a trigger")
        return triggers
    if isinstance(on_value, dict):
        return {str(key): value for key, value in on_value.items()}
    raise ValueError("workflow `on` is not a trigger map")


def as_patterns(value: object) -> list[str] | None:
    if isinstance(value, str):
        return [value.strip()]
    if isinstance(value, list):
        patterns = []
        for item in value:
            if isinstance(item, (str, int)):
                patterns.append(str(item).strip())
            else:
                return None
        return patterns
    return None


def glob_match(pattern: str, branch: str) -> bool:
    """GitHub branch filter: `*` does not cross `/`, `**` does."""
    regex: list[str] = []
    index = 0
    while index < len(pattern):
        if pattern.startswith("**", index):
            regex.append(".*")
            index += 2
            continue
        if pattern[index] == "*":
            regex.append("[^/]*")
            index += 1
            continue
        regex.append(re.escape(pattern[index]))
        index += 1
    return re.fullmatch("".join(regex), branch) is not None


def filter_matches(patterns: list[str], branch: str) -> bool:
    positives = [pattern[1:] if pattern.startswith("!") else pattern for pattern in patterns if not pattern.startswith("!")]
    negatives = [pattern[1:] for pattern in patterns if pattern.startswith("!")]
    # A filter with only negations is invalid in GitHub. Fail closed: treat
    # the branch as included so the run_id rule still applies.
    if not positives:
        return True
    matched = any(glob_match(pattern, branch) for pattern in positives)
    excluded = any(glob_match(pattern, branch) for pattern in negatives)
    return matched and not excluded


def push_includes_default(push_value: object) -> bool:
    """True when this push trigger can start a run for the master branch.

    Tag-only push filters do not run on master. A missing branch filter does.
    Unknown filter shapes are treated as matching master.
    """
    if push_value is None or push_value == "" or push_value == {}:
        return True
    if isinstance(push_value, str):
        return True
    if not isinstance(push_value, dict):
        return True
    if "branches" in push_value:
        patterns = as_patterns(push_value.get("branches"))
        if not patterns:
            return True
        return filter_matches(patterns, DEFAULT_BRANCH)
    if "branches-ignore" in push_value:
        patterns = as_patterns(push_value.get("branches-ignore"))
        if not patterns:
            return True
        return not any(glob_match(pattern, DEFAULT_BRANCH) for pattern in patterns)
    if "tags" in push_value or "tags-ignore" in push_value:
        return False
    return True


def qualifying_events(triggers: dict[str, object], runs_on) -> tuple[set[str], set[str]]:
    """Return (master_events, non_pr_events) this concurrency block can run for.

    master_events need a github.run_id group. non_pr_events must not cancel
    in progress. Push is a non-PR event whenever the workflow triggers on
    push; it is a master event only when that push can run on master.
    """
    master_events: set[str] = set()
    non_pr: set[str] = set()
    for event, config in triggers.items():
        if event == PR_EVENT or not runs_on(event):
            continue
        non_pr.add(event)
        if event == "push":
            if push_includes_default(config):
                master_events.add(event)
        else:
            master_events.add(event)
    return master_events, non_pr


def is_truthy(value: object) -> bool:
    # bool is a subclass of int. False == 0, so check bool first.
    if isinstance(value, bool) or value is None:
        return bool(value)
    if isinstance(value, (int, float)):
        return value != 0
    if isinstance(value, str):
        return value != ""
    return True


def stringify(value: object) -> str:
    if isinstance(value, bool):
        return "true" if value else "false"
    if value is None:
        return ""
    return str(value)


def context_for(event_name: str) -> dict[str, object]:
    if event_name == PR_EVENT:
        ref = "refs/pull/1/merge"
        ref_name = "1/merge"
        sha = MERGE_SHA
        pull_request: dict[str, object] | None = {
            "head": {"sha": HEAD_SHA},
            "merge_commit_sha": MERGE_SHA,
        }
    else:
        ref = f"refs/heads/{DEFAULT_BRANCH}"
        ref_name = DEFAULT_BRANCH
        sha = COMMIT_SHA
        pull_request = None
    event: dict[str, object] = {}
    if pull_request is not None:
        event["pull_request"] = pull_request
    return {
        "github": {
            "event_name": event_name,
            "event": event,
            "ref": ref,
            "ref_name": ref_name,
            "run_id": RUN_ID,
            "run_attempt": "1",
            "run_number": "100",
            "workflow": "workflow",
            "repository": "yuanjiadesu/syntax-workout-sdk",
            "sha": sha,
            "job": "job",
            "action": "",
        }
    }


def tokenize(expr: str) -> list[tuple[str, object]]:
    tokens: list[tuple[str, object]] = []
    index = 0
    length = len(expr)
    while index < length:
        char = expr[index]
        if char.isspace():
            index += 1
            continue
        two = expr[index : index + 2]
        if two in {"&&", "||", "==", "!="}:
            tokens.append(("op", two))
            index += 2
            continue
        if char in "!(),":
            tokens.append(("op", char))
            index += 1
            continue
        if char in {"'", '"'}:
            value, index = _scan_string(expr, index)
            tokens.append(("string", value))
            continue
        if char.isdigit():
            start = index
            while index < length and expr[index].isdigit():
                index += 1
            tokens.append(("number", int(expr[start:index])))
            continue
        if char.isalpha() or char == "_":
            start = index
            index += 1
            while index < length and (expr[index].isalnum() or expr[index] in "._"):
                index += 1
            tokens.append(("ident", expr[start:index]))
            continue
        raise EvalError(f"unsupported character {char!r} in expression")
    return tokens


def _scan_string(expr: str, start: int) -> tuple[str, int]:
    quote = expr[start]
    index = start + 1
    chars: list[str] = []
    while index < len(expr):
        char = expr[index]
        if char == "\\":
            if index + 1 >= len(expr):
                raise EvalError("unterminated escape in expression string")
            chars.append(expr[index + 1])
            index += 2
            continue
        if char == quote:
            return "".join(chars), index + 1
        chars.append(char)
        index += 1
    raise EvalError("unterminated string in expression")


class Parser:
    def __init__(self, tokens: list[tuple[str, object]], event_name: str) -> None:
        self.tokens = tokens
        self.index = 0
        self.context = context_for(event_name)

    def peek(self) -> tuple[str, object] | None:
        if self.index >= len(self.tokens):
            return None
        return self.tokens[self.index]

    def advance(self) -> tuple[str, object]:
        token = self.peek()
        if token is None:
            raise EvalError("expression ended early")
        self.index += 1
        return token

    def parse(self) -> object:
        value = self.parse_or()
        if self.peek() is not None:
            raise EvalError("unexpected trailing expression")
        return value

    def parse_or(self) -> object:
        # GitHub `&&` / `||` return operands, like JavaScript. The concurrency
        # idiom `event == 'pull_request' && github.ref || github.run_id`
        # depends on that. Boolean coercion would drop run_id.
        left = self.parse_and()
        while self._at("||"):
            self.advance()
            right = self.parse_and()
            left = left if is_truthy(left) else right
        return left

    def parse_and(self) -> object:
        left = self.parse_cmp()
        while self._at("&&"):
            self.advance()
            right = self.parse_cmp()
            left = right if is_truthy(left) else left
        return left

    def parse_cmp(self) -> object:
        left = self.parse_unary()
        while self.peek() is not None and self.peek()[1] in {"==", "!="}:
            op = self.advance()[1]
            right = self.parse_unary()
            left = (left == right) if op == "==" else (left != right)
        return left

    def parse_unary(self) -> object:
        if self._at("!"):
            self.advance()
            return not is_truthy(self.parse_unary())
        return self.parse_primary()

    def parse_primary(self) -> object:
        token = self.peek()
        if token is None:
            raise EvalError("expression ended early")
        kind, value = token
        if kind in {"string", "number"}:
            self.advance()
            return value
        if kind == "op" and value == "(":
            self.advance()
            inner = self.parse_or()
            if not self._at(")"):
                raise EvalError("missing closing parenthesis")
            self.advance()
            return inner
        if kind == "ident":
            self.advance()
            name = str(value)
            if self._at("("):
                if "." in name:
                    raise EvalError(f"unsupported call {name}")
                self.advance()
                args = self.parse_args()
                if not self._at(")"):
                    raise EvalError("missing closing parenthesis")
                self.advance()
                return self.call(name, args)
            return self.resolve(name)
        raise EvalError(f"unexpected token in expression: {value!r}")

    def parse_args(self) -> list[object]:
        args: list[object] = []
        if self._at(")"):
            return args
        while True:
            args.append(self.parse_or())
            if self._at(","):
                self.advance()
                continue
            break
        return args

    def call(self, name: str, args: list[object]) -> object:
        if name == "format":
            return format_github(args)
        raise EvalError(f"unsupported function {name}")

    def resolve(self, name: str) -> object:
        if name == "true":
            return True
        if name == "false":
            return False
        if name == "null":
            return None
        current: object = self.context
        walked: list[str] = []
        for part in name.split("."):
            walked.append(part)
            if isinstance(current, dict) and part in current:
                current = current[part]
                if current is None:
                    return ""
                continue
            # Actions stringifies a missing pull_request payload as empty.
            # A typo under a present pull_request object stays an error.
            event = self.context.get("github", {}).get("event", {})
            payload_present = isinstance(event, dict) and "pull_request" in event
            if walked[:3] == ["github", "event", "pull_request"] and not payload_present:
                return ""
            raise EvalError(f"unsupported context path {name}")
        return current

    def _at(self, op: str) -> bool:
        token = self.peek()
        return token is not None and token == ("op", op)


def format_github(args: list[object]) -> str:
    if not args or not isinstance(args[0], str):
        raise EvalError("format() requires a format string")
    fmt = args[0]
    values = args[1:]
    out: list[str] = []
    index = 0
    while index < len(fmt):
        if fmt.startswith("{{", index):
            out.append("{")
            index += 2
            continue
        if fmt.startswith("}}", index):
            out.append("}")
            index += 2
            continue
        if fmt[index] == "{":
            end = fmt.find("}", index)
            if end < 0:
                raise EvalError("format() has an unclosed brace")
            slot = fmt[index + 1 : end]
            if not slot.isdigit():
                raise EvalError("format() index is not a number")
            slot_index = int(slot)
            if slot_index >= len(values):
                raise EvalError("format() index is out of range")
            out.append(stringify(values[slot_index]))
            index = end + 1
            continue
        if fmt[index] == "}":
            raise EvalError("format() has a stray brace")
        out.append(fmt[index])
        index += 1
    return "".join(out)


def evaluate(expr: str, event_name: str) -> object:
    return Parser(tokenize(expr), event_name).parse()


def _expression_end(text: str, start: int) -> int:
    quote: str | None = None
    index = start
    while index < len(text) - 1:
        char = text[index]
        if quote:
            if char == "\\":
                index += 2
                continue
            if char == quote:
                quote = None
            index += 1
            continue
        if char in {"'", '"'}:
            quote = char
            index += 1
            continue
        if char == "}" and text[index + 1] == "}":
            return index
        index += 1
    raise EvalError("unclosed ${{ in concurrency expression")


def render(template: str, event_name: str) -> str:
    out: list[str] = []
    index = 0
    while index < len(template):
        start = template.find("${{", index)
        if start < 0:
            out.append(template[index:])
            break
        out.append(template[index:start])
        expr_start = start + 3
        end = _expression_end(template, expr_start)
        out.append(stringify(evaluate(template[expr_start:end], event_name)))
        index = end + 2
    return "".join(out)


def group_template(value: object) -> str:
    if isinstance(value, str):
        return value
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        return str(value)
    raise EvalError("concurrency group is not a string")


def is_literal_bool(value: object) -> bool | None:
    if isinstance(value, bool):
        return value
    if isinstance(value, str):
        text = value.strip()
        if "${{" in text:
            return None
        lowered = text.lower()
        if lowered in {"true", "yes", "on"}:
            return True
        if lowered in {"false", "no", "off"}:
            return False
    return None


def eval_cancel(value: object, event_name: str) -> bool:
    literal = is_literal_bool(value)
    if literal is not None:
        return literal
    if value is None:
        return False
    if not isinstance(value, str):
        raise EvalError("cancel-in-progress is not a boolean or an expression")
    text = value.strip()
    if text.startswith("${{") and text.endswith("}}") and text.count("${{") == 1:
        return is_truthy(evaluate(text[3:-2], event_name))
    raise EvalError("cancel-in-progress expression is not a single ${{ }}")


def evaluate_if(raw: object, event_name: str) -> object:
    if isinstance(raw, bool):
        return raw
    if not isinstance(raw, str):
        raise EvalError("job if is not an expression")
    text = raw.strip()
    if text.startswith("${{") and text.endswith("}}") and text.count("${{") == 1:
        text = text[3:-2].strip()
    return evaluate(text, event_name)


def job_runs_on(job: dict):
    def runs_on(event_name: str) -> bool:
        if "if" not in job:
            return True
        try:
            return is_truthy(evaluate_if(job["if"], event_name))
        except EvalError:
            # Unknown conditions still run, so the group rule still applies.
            return True

    return runs_on


def check_block(
    path: str,
    scope: str,
    block: object,
    triggers: dict[str, object],
    runs_on,
) -> list[Finding]:
    if isinstance(block, str):
        group: object = block
        cancel: object = False
    elif isinstance(block, dict):
        if "group" not in block:
            return [make(path, scope, "unreadable", "concurrency is missing group")]
        group = block.get("group")
        cancel = block.get("cancel-in-progress", False)
    else:
        return [make(path, scope, "unreadable", "concurrency is not a string or mapping")]

    master_events, non_pr = qualifying_events(triggers, runs_on)
    found: list[Finding] = []

    if master_events:
        try:
            template = group_template(group)
        except EvalError as exc:
            found.append(make(path, scope, "unreadable", str(exc)))
            template = None
        if template is not None:
            bad_events: list[str] = []
            unreadable: str | None = None
            for event in sorted(master_events):
                try:
                    rendered = render(template, event)
                except EvalError as exc:
                    if unreadable is None:
                        unreadable = str(exc)
                    continue
                if RUN_ID not in rendered:
                    bad_events.append(event)
            if unreadable is not None:
                found.append(
                    make(
                        path,
                        scope,
                        "unreadable",
                        "concurrency group expression could not be checked: " + unreadable,
                    )
                )
            if bad_events:
                shown = template if len(template) <= 180 else template[:177] + "..."
                found.append(
                    make(
                        path,
                        scope,
                        "shared-group",
                        "concurrency group does not include github.run_id for "
                        + ", ".join(bad_events)
                        + ". GitHub cancels a pending run in the same group even when "
                        "cancel-in-progress is false. A queued master run can still be cancelled. "
                        + f"group={shown!r}",
                    )
                )

    if non_pr:
        literal = is_literal_bool(cancel)
        if literal is True:
            if "push" in non_pr and push_includes_default(triggers.get("push")):
                message = (
                    "cancel-in-progress is literal true on a workflow that also triggers on "
                    "push to master"
                )
            elif "push" in non_pr:
                message = (
                    "cancel-in-progress is literal true on a workflow that also triggers on push"
                )
            else:
                message = (
                    "cancel-in-progress is literal true for "
                    + ", ".join(sorted(non_pr))
                    + "; it may be true only for pull_request"
                )
            found.append(make(path, scope, "cancel-in-progress", message))
        else:
            try:
                true_for = [event for event in sorted(non_pr) if eval_cancel(cancel, event)]
            except EvalError as exc:
                found.append(
                    make(
                        path,
                        scope,
                        "unreadable",
                        "cancel-in-progress could not be checked: " + str(exc),
                    )
                )
            else:
                if true_for:
                    label = []
                    for event in true_for:
                        if event == "push" and push_includes_default(triggers.get("push")):
                            label.append("push to master")
                        else:
                            label.append(event)
                    found.append(
                        make(
                            path,
                            scope,
                            "cancel-in-progress",
                            "cancel-in-progress is true for "
                            + ", ".join(label)
                            + "; it may be true only for pull_request",
                        )
                    )
    return found


def step_publishes_xcframework(step: dict) -> bool:
    run = step.get("run")
    if isinstance(run, str) and "build-xcframework.sh" in run:
        return True
    uses = step.get("uses")
    if not isinstance(uses, str) or "upload-artifact" not in uses:
        return False
    with_block = step.get("with")
    if not isinstance(with_block, dict):
        return False
    blob = "\n".join(str(value) for value in with_block.values())
    return "SyntaxWorkoutFFI" in blob or "SHA256SUMS" in blob or "xcframework" in blob


def checkout_ref_values(job: dict) -> list[object]:
    """`with.ref` for each actions/checkout step. Missing ref is None.

    An empty list means this job has no checkout step.
    """
    steps = job.get("steps")
    if not isinstance(steps, list):
        return []
    refs: list[object] = []
    for step in steps:
        if not isinstance(step, dict):
            continue
        uses = step.get("uses")
        if not isinstance(uses, str) or "actions/checkout" not in uses:
            continue
        with_block = step.get("with") if isinstance(step.get("with"), dict) else {}
        refs.append(with_block.get("ref"))
    return refs


def check_checkout_refs(refs: list[object], events: list[str]) -> list[tuple[str, str]]:
    if not refs:
        return []
    details: list[tuple[str, str]] = []
    for ref in refs:
        if ref is None:
            details.append(
                (
                    "merge-ref-sha",
                    "actions/checkout does not set ref. On pull_request the default "
                    "checkout is the merge ref (github.sha), not pull_request.head.sha.",
                )
            )
            continue
        if not isinstance(ref, str):
            details.append(("unreadable", "actions/checkout ref is not a string"))
            continue
        for event in events:
            try:
                rendered = render(ref, event)
            except EvalError as exc:
                details.append(("unreadable", f"checkout ref {event}: {exc}"))
                continue
            if event == PR_EVENT:
                if rendered != HEAD_SHA:
                    rule = "merge-ref-sha" if rendered in {MERGE_SHA, ""} else "wrong-sha"
                    if rendered == "":
                        rule = "missing-head-sha"
                    details.append(
                        (
                            rule,
                            f"pull_request checkout ref rendered {rendered!r}; "
                            "it must be pull_request.head.sha, not the merge ref",
                        )
                    )
                continue
            if rendered != COMMIT_SHA:
                rule = "missing-head-sha" if rendered == "" else "wrong-sha"
                details.append(
                    (
                        rule,
                        f"{event} checkout ref rendered {rendered!r}; it must be github.sha",
                    )
                )
    return details


def publishing_envs(job: dict) -> list[dict]:
    base = job.get("env") if isinstance(job.get("env"), dict) else {}
    envs: list[dict] = []
    steps = job.get("steps")
    if not isinstance(steps, list):
        return envs
    for step in steps:
        if not isinstance(step, dict) or not step_publishes_xcframework(step):
            continue
        step_env = step.get("env") if isinstance(step.get("env"), dict) else {}
        merged = dict(base)
        merged.update(step_env)
        envs.append(merged)
    return envs


def check_sha_env(env: dict, events: list[str]) -> list[tuple[str, str]]:
    """Return (rule, detail) pairs for one publishing env."""
    if "ARTIFACT_HEAD_SHA" not in env or "PR_HEAD_SHA" not in env:
        return [
            (
                "missing-head-sha",
                "XCFramework publish does not set ARTIFACT_HEAD_SHA and PR_HEAD_SHA. "
                "On pull_request the manifest must record pull_request.head.sha, not github.sha.",
            )
        ]
    details: list[tuple[str, str]] = []
    artifact_raw = env.get("ARTIFACT_HEAD_SHA")
    pr_head_raw = env.get("PR_HEAD_SHA")
    for event in events:
        try:
            artifact = render(artifact_raw, event) if isinstance(artifact_raw, str) else None
            pr_head = render(pr_head_raw, event) if isinstance(pr_head_raw, str) else None
        except EvalError as exc:
            details.append(("unreadable", f"{event}: {exc}"))
            continue
        if artifact is None or pr_head is None:
            details.append(("unreadable", f"{event}: artifact SHA env is not a string"))
            continue
        if event == PR_EVENT:
            if pr_head == MERGE_SHA or artifact == MERGE_SHA:
                details.append(
                    (
                        "merge-ref-sha",
                        "pull_request renders the merge ref (github.sha) instead of "
                        "pull_request.head.sha",
                    )
                )
                continue
            if pr_head != HEAD_SHA or artifact != HEAD_SHA:
                rule = "missing-head-sha" if artifact == "" or pr_head == "" else "wrong-sha"
                details.append(
                    (
                        rule,
                        f"pull_request artifact SHA rendered {artifact!r} and PR_HEAD_SHA "
                        f"rendered {pr_head!r}; both must be pull_request.head.sha",
                    )
                )
            continue
        if artifact != COMMIT_SHA:
            rule = "missing-head-sha" if artifact == "" else "wrong-sha"
            details.append(
                (
                    rule,
                    f"{event} artifact SHA rendered {artifact!r}; it must be github.sha",
                )
            )
        if pr_head != "":
            details.append(
                (
                    "wrong-sha",
                    f"{event} PR_HEAD_SHA rendered {pr_head!r}; pull_request.head.sha is empty "
                    "outside pull_request",
                )
            )
    return details


def check_artifact_manifest(path: str, job_id: str, job: dict, triggers: dict[str, object]) -> list[Finding]:
    envs = publishing_envs(job)
    if not envs:
        return []
    runs_on = job_runs_on(job)
    events = [event for event in triggers if runs_on(event)]
    if not events:
        events = list(triggers)
    grouped: dict[str, list[str]] = {}
    for env in envs:
        for rule, detail in check_sha_env(env, events):
            details = grouped.setdefault(rule, [])
            if detail not in details:
                details.append(detail)
    for rule, detail in check_checkout_refs(checkout_ref_values(job), events):
        details = grouped.setdefault(rule, [])
        if detail not in details:
            details.append(detail)
    scope = f"job:{job_id}"
    return [
        make(path, scope, rule, " ".join(details))
        for rule, details in grouped.items()
    ]


def lint_workflow_text(relpath: str, text: str) -> list[Finding]:
    try:
        data = load_workflow(text)
    except ValueError as exc:
        return [make(relpath, "workflow", "unreadable", str(exc))]
    if data is None:
        return []
    if not isinstance(data, dict):
        return [make(relpath, "workflow", "unreadable", "workflow YAML is not a mapping")]

    jobs = data.get("jobs")
    job_map = jobs if isinstance(jobs, dict) else {}
    has_concurrency = "concurrency" in data or any(
        isinstance(job, dict) and "concurrency" in job for job in job_map.values()
    )
    if has_concurrency and "on" not in data and True not in data:
        return [
            make(
                relpath,
                "workflow",
                "unreadable",
                "workflow sets concurrency but its triggers could not be read",
            )
        ]
    try:
        triggers = parse_triggers(workflow_on(data))
    except ValueError as exc:
        return [make(relpath, "workflow", "unreadable", str(exc))]

    found: list[Finding] = []
    if "concurrency" in data:
        found.extend(
            check_block(
                relpath,
                "workflow",
                data.get("concurrency"),
                triggers,
                lambda _event: True,
            )
        )
    if jobs is None:
        return found
    if not isinstance(jobs, dict):
        found.append(make(relpath, "workflow", "unreadable", "jobs is not a mapping"))
        return found
    for job_id, job in jobs.items():
        if not isinstance(job, dict):
            continue
        if "concurrency" in job:
            found.extend(
                check_block(
                    relpath,
                    f"job:{job_id}",
                    job.get("concurrency"),
                    triggers,
                    job_runs_on(job),
                )
            )
        found.extend(check_artifact_manifest(relpath, str(job_id), job, triggers))
    return found


def workflow_paths(root: Path) -> list[Path]:
    directory = root / ".github" / "workflows"
    if not directory.is_dir():
        return []
    paths = sorted(directory.glob("*.yml")) + sorted(directory.glob("*.yaml"))
    return [path for path in paths if path.is_file()]


def lint_repository(root: Path) -> LintResult:
    raw: list[Finding] = []
    directory = root / ".github" / "workflows"
    if not directory.is_dir():
        raw.append(
            make(
                ".github/workflows",
                "workflow",
                "unreadable",
                "missing .github/workflows; concurrency could not be checked",
            )
        )
    for path in workflow_paths(root):
        relpath = path.relative_to(root).as_posix()
        try:
            text = path.read_text(encoding="utf-8")
        except OSError as exc:
            raw.append(make(relpath, "workflow", "unreadable", f"could not read workflow: {exc}"))
            continue
        raw.extend(lint_workflow_text(relpath, text))
    errors = [finding for finding in raw if finding.severity == "error"]
    findings = [finding for finding in raw if finding.severity != "error"]
    return LintResult(errors=errors, findings=findings)


def format_finding(finding: Finding) -> str:
    kind = "error" if finding.severity == "error" else "warning"
    text = f"{finding.path} [{finding.rule}] {finding.scope}: {finding.message}"
    safe = text.replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
    return f"::{kind}::{safe}"


def emit(result: LintResult) -> int:
    items = sorted(
        [*result.errors, *result.findings],
        key=lambda finding: (finding.path, finding.scope, finding.rule, finding.message),
    )
    for finding in items:
        print(format_finding(finding), flush=True)
    print(
        f"ci lint: {len(result.errors)} errors, {len(result.findings)} findings",
        flush=True,
    )
    return 1 if result.errors else 0


def parse_args(argv: list[str] | None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Lint workflow concurrency and artifact head SHAs.")
    parser.add_argument("--self-test", action="store_true", help="run unit tests and exit")
    parser.add_argument(
        "--root",
        type=Path,
        default=None,
        help="repository root (defaults to this script's repo)",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    if args.self_test:
        return run_self_test()
    root = args.root if args.root is not None else default_root()
    return emit(lint_repository(root))


FIXTURES = Path(__file__).resolve().parent / "fixtures" / "ci-lints"
ROOT = default_root()

GOOD_WORKFLOWS = (
    "good-always-run-id.yml",
    "good-artifact-head-sha.yml",
    "good-format-run-id.yml",
    "good-job-pr-if.yml",
    "good-no-concurrency.yml",
    "good-non-master-branch.yml",
    "good-pr-and-master.yml",
    "good-pr-only.yml",
    "good-tags-only.yml",
)

BAD_WORKFLOWS = {
    "bad-artifact-merge-commit-sha.yml": [
        ("job:ios-xcframework", "merge-ref-sha"),
        ("job:ios-xcframework", "missing-head-sha"),
    ],
    "bad-artifact-merge-checkout.yml": [("job:ios-xcframework", "merge-ref-sha")],
    "bad-artifact-merge-sha.yml": [("job:ios-xcframework", "merge-ref-sha")],
    "bad-artifact-missing-sha.yml": [("job:ios-xcframework", "missing-head-sha")],
    "bad-artifact-wrong-sha.yml": [("job:ios-xcframework", "wrong-sha")],
    "bad-both.yml": [("workflow", "cancel-in-progress"), ("workflow", "shared-group")],
    "bad-cancel-dispatch.yml": [("workflow", "cancel-in-progress")],
    "bad-cancel-expression.yml": [("workflow", "cancel-in-progress")],
    "bad-cancel-master.yml": [("workflow", "cancel-in-progress")],
    "bad-job-shared-group.yml": [("job:build", "shared-group")],
    "bad-literal-cancel-non-master-push.yml": [("workflow", "cancel-in-progress")],
    "bad-literal-cancel.yml": [("workflow", "cancel-in-progress")],
    "bad-literal-run-id-text.yml": [("workflow", "shared-group")],
    "bad-quoted-run-id.yml": [("workflow", "shared-group")],
    "bad-run-id-on-pr-only.yml": [("workflow", "shared-group")],
    "bad-run-number.yml": [("workflow", "shared-group")],
    "bad-schedule-static.yml": [("workflow", "shared-group")],
    "bad-shared-group.yml": [("workflow", "shared-group")],
}


class LintTests(unittest.TestCase):
    def rules(self, name: str) -> list[tuple[str, str]]:
        text = (FIXTURES / name).read_text(encoding="utf-8")
        found = lint_workflow_text(name, text)
        return sorted((finding.scope, finding.rule) for finding in found)

    def test_good_workflow_fixtures(self) -> None:
        for name in GOOD_WORKFLOWS:
            with self.subTest(name=name):
                self.assertEqual(self.rules(name), [])

    def test_bad_workflow_fixtures(self) -> None:
        for name, expected in BAD_WORKFLOWS.items():
            with self.subTest(name=name):
                self.assertEqual(self.rules(name), expected)

    def test_on_key_stays_string_and_bools_stay_bools(self) -> None:
        data = load_workflow(
            "name: n\non:\n  push:\n    branches: [master]\n"
            "concurrency:\n  group: g\n  cancel-in-progress: false\n"
        )
        self.assertIsInstance(data, dict)
        assert isinstance(data, dict)
        self.assertIn("on", data)
        self.assertNotIn(True, data)
        self.assertIs(data["concurrency"]["cancel-in-progress"], False)

    def test_safe_loader_is_unchanged(self) -> None:
        data = yaml.safe_load("on: push\n")
        self.assertIsInstance(data, dict)
        assert isinstance(data, dict)
        self.assertIn(True, data)

    def test_missing_on_does_not_silently_pass(self) -> None:
        found = lint_workflow_text("n.yml", "concurrency:\n  group: shared\n")
        self.assertEqual([item.rule for item in found], ["unreadable"])

    def test_push_branch_filters(self) -> None:
        self.assertTrue(push_includes_default(None))
        self.assertTrue(push_includes_default({"branches": ["master"]}))
        self.assertFalse(push_includes_default({"branches": ["main"]}))
        self.assertTrue(push_includes_default({"branches": ["*"]}))
        self.assertTrue(push_includes_default({"branches": ["**"]}))
        self.assertTrue(push_includes_default({"branches": ["ma*"]}))
        self.assertFalse(push_includes_default({"branches": ["releases/**"]}))
        self.assertFalse(push_includes_default({"branches": ["*", "!master"]}))
        self.assertFalse(push_includes_default({"branches-ignore": ["master"]}))
        self.assertTrue(push_includes_default({"branches-ignore": ["feature/**"]}))
        self.assertFalse(push_includes_default({"tags": ["v*"]}))
        self.assertTrue(push_includes_default({"branches": ["master"], "tags": ["v*"]}))
        self.assertTrue(push_includes_default({}))

    def test_canonical_group_renders_run_id_only_off_pull_request(self) -> None:
        group = (
            "${{ github.workflow }}-"
            "${{ github.event_name == 'pull_request' && github.ref || github.run_id }}"
        )
        for event in ("push", "workflow_dispatch", "schedule"):
            rendered = render(group, event)
            self.assertIn(RUN_ID, rendered, event)
            self.assertNotIn(f"refs/heads/{DEFAULT_BRANCH}", rendered, event)
        pull = render(group, "pull_request")
        self.assertNotIn(RUN_ID, pull)
        self.assertIn("refs/pull/1/merge", pull)

    def test_run_number_is_not_run_id(self) -> None:
        self.assertNotIn(RUN_ID, render("${{ github.run_number }}", "push"))

    def test_literal_run_id_text_is_not_the_context_value(self) -> None:
        self.assertNotIn(RUN_ID, render("github.run_id", "push"))
        self.assertNotIn(RUN_ID, render("${{ 'github.run_id' }}", "push"))

    def test_inverted_conditional_omits_run_id_on_push(self) -> None:
        group = "${{ github.event_name == 'pull_request' && github.run_id || github.ref }}"
        self.assertNotIn(RUN_ID, render(group, "push"))
        self.assertIn(RUN_ID, render(group, "pull_request"))

    def test_cancel_expression_is_true_only_for_pull_request(self) -> None:
        expr = "${{ github.event_name == 'pull_request' }}"
        self.assertFalse(eval_cancel(expr, "push"))
        self.assertFalse(eval_cancel(expr, "workflow_dispatch"))
        self.assertTrue(eval_cancel(expr, "pull_request"))
        self.assertTrue(eval_cancel(True, "push"))
        self.assertFalse(eval_cancel(False, "push"))
        master = "${{ github.ref == 'refs/heads/master' }}"
        self.assertTrue(eval_cancel(master, "push"))
        self.assertTrue(eval_cancel(master, "workflow_dispatch"))
        self.assertFalse(eval_cancel(master, "pull_request"))

    def test_head_sha_expression_is_not_the_merge_ref(self) -> None:
        self.assertEqual(render(PR_HEAD_EXPRESSION, "pull_request"), HEAD_SHA)
        self.assertEqual(render(HEAD_SHA_EXPRESSION, "pull_request"), HEAD_SHA)
        self.assertNotEqual(render(HEAD_SHA_EXPRESSION, "pull_request"), MERGE_SHA)
        for event in ("push", "workflow_dispatch"):
            self.assertEqual(render(HEAD_SHA_EXPRESSION, event), COMMIT_SHA)
            self.assertEqual(render(PR_HEAD_EXPRESSION, event), "")
        self.assertEqual(render("${{ github.sha }}", "pull_request"), MERGE_SHA)
        self.assertEqual(
            render("${{ github.event.pull_request.merge_commit_sha }}", "pull_request"),
            MERGE_SHA,
        )

    def test_ci_concurrency_is_not_loosened(self) -> None:
        text = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        data = load_workflow(text)
        self.assertIsInstance(data, dict)
        assert isinstance(data, dict)
        group = data["concurrency"]["group"]
        cancel = data["concurrency"]["cancel-in-progress"]
        for event in ("push", "workflow_dispatch"):
            self.assertIn(RUN_ID, render(group, event), event)
            self.assertFalse(eval_cancel(cancel, event), event)
        self.assertNotIn(RUN_ID, render(group, "pull_request"))
        self.assertTrue(eval_cancel(cancel, "pull_request"))
        loosened = text.replace("github.run_id", "github.ref")
        found = lint_workflow_text(".github/workflows/ci.yml", loosened)
        self.assertIn(("workflow", "shared-group"), [(item.scope, item.rule) for item in found])
        self.assertIn("queued master run", " ".join(item.message for item in found))
        cancelled = text.replace(
            "cancel-in-progress: ${{ github.event_name == 'pull_request' }}",
            "cancel-in-progress: true",
        )
        found = lint_workflow_text(".github/workflows/ci.yml", cancelled)
        rules = [(item.scope, item.rule) for item in found]
        self.assertIn(("workflow", "cancel-in-progress"), rules)
        self.assertTrue(any("master" in item.message for item in found if item.rule == "cancel-in-progress"))

    def test_ci_manifest_sha_is_the_pr_head(self) -> None:
        text = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        self.assertEqual(lint_workflow_text(".github/workflows/ci.yml", text), [])
        data = load_workflow(text)
        assert isinstance(data, dict)
        job = data["jobs"]["ios-xcframework"]
        env = job["env"]
        artifact = env["ARTIFACT_HEAD_SHA"]
        pr_head = env["PR_HEAD_SHA"]
        checkout = next(step for step in job["steps"] if "actions/checkout" in str(step.get("uses")))
        checkout_ref = checkout["with"]["ref"]
        self.assertEqual(render(pr_head, "pull_request"), HEAD_SHA)
        self.assertEqual(render(artifact, "pull_request"), HEAD_SHA)
        self.assertEqual(render(checkout_ref, "pull_request"), HEAD_SHA)
        self.assertNotEqual(render(artifact, "pull_request"), MERGE_SHA)
        self.assertNotEqual(render(checkout_ref, "pull_request"), MERGE_SHA)
        for event in ("push", "workflow_dispatch"):
            self.assertEqual(render(artifact, event), COMMIT_SHA, event)
            self.assertEqual(render(checkout_ref, event), COMMIT_SHA, event)
            self.assertEqual(render(pr_head, event), "", event)
        bare_checkout = text.replace("          ref: " + checkout_ref + "\n", "", 1)
        bare = lint_workflow_text(".github/workflows/ci.yml", bare_checkout)
        self.assertIn("merge-ref-sha", [item.rule for item in bare])
        self.assertTrue(any("merge ref" in item.message for item in bare))
        merge_ref = text.replace(
            "github.event_name == 'pull_request' && github.event.pull_request.head.sha || github.sha",
            "github.sha",
        )
        found = lint_workflow_text(".github/workflows/ci.yml", merge_ref)
        self.assertIn("merge-ref-sha", [item.rule for item in found])
        self.assertTrue(any("merge ref" in item.message for item in found))

    def test_publish_workflow_is_unchanged_by_this_lint(self) -> None:
        text = (ROOT / ".github/workflows/publish.yml").read_text(encoding="utf-8")
        self.assertNotIn("concurrency:", text)
        self.assertNotIn("SyntaxWorkoutFFI", text)
        self.assertEqual(lint_workflow_text(".github/workflows/publish.yml", text), [])

    def test_repository_reports_no_errors(self) -> None:
        result = lint_repository(ROOT)
        self.assertEqual(result.errors, [])
        self.assertEqual(result.findings, [])

    def test_shared_group_message_names_the_pending_cancel(self) -> None:
        found = lint_workflow_text("bad-shared-group.yml", (FIXTURES / "bad-shared-group.yml").read_text(encoding="utf-8"))
        self.assertEqual([item.rule for item in found], ["shared-group"])
        self.assertIn("push", found[0].message)
        self.assertIn("cancel-in-progress is false", found[0].message)
        self.assertIn("queued master run", found[0].message)

    def test_cli_exit_codes(self) -> None:
        import io
        import tempfile
        from contextlib import redirect_stdout

        good_workflow = (FIXTURES / "good-pr-and-master.yml").read_text(encoding="utf-8")
        bad_workflow = (FIXTURES / "bad-shared-group.yml").read_text(encoding="utf-8")
        bad_cancel = (FIXTURES / "bad-cancel-dispatch.yml").read_text(encoding="utf-8")
        bad_manifest = (FIXTURES / "bad-artifact-merge-sha.yml").read_text(encoding="utf-8")

        def run(root: Path) -> tuple[int, str]:
            buf = io.StringIO()
            with redirect_stdout(buf):
                code = main(["--root", str(root)])
            return code, buf.getvalue()

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            workflows = root / ".github" / "workflows"
            workflows.mkdir(parents=True)
            (workflows / "ci.yml").write_text(good_workflow, encoding="utf-8")
            code, output = run(root)
            self.assertEqual(code, 0, output)
            (workflows / "bad.yml").write_text(bad_workflow, encoding="utf-8")
            code, output = run(root)
            self.assertEqual(code, 1, output)
            self.assertIn("::error::", output)
            self.assertIn("shared-group", output)
            (workflows / "bad.yml").write_text(bad_cancel, encoding="utf-8")
            code, output = run(root)
            self.assertEqual(code, 1, output)
            self.assertIn("cancel-in-progress", output)
            self.assertIn("workflow_dispatch", output)
            (workflows / "bad.yml").write_text(bad_manifest, encoding="utf-8")
            code, output = run(root)
            self.assertEqual(code, 1, output)
            self.assertIn("merge-ref-sha", output)


def run_self_test() -> int:
    suite = unittest.defaultTestLoader.loadTestsFromTestCase(LintTests)
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
