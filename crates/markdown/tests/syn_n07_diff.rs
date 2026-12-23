//! Differential check of the Syntax Markdown prototype against the TypeScript
//! parser and formatter on the SYN-N03 corpus.
//!
//! The oracle is the vendored `packages/core/src` sources from
//! `sqminus/syntax` `main` (`57d0cae`). Their sha256 values are the pins in
//! the corpus manifest. This test does not edit those files and does not
//! treat a formatter rewrite as a semantic match.
//!
//! A case passes only when the prototype parses it as editable and every
//! semantic field matches `parseAndValidate`. A case is unsupported when the
//! prototype emits a diagnostic, rejects `AddSet`, leaves the bytes unchanged,
//! and the fields it did parse still match the oracle. Streams, laps, and
//! unparsed set lines are recorded from the oracle and are not dropped from
//! the comparison by weakening the expected value.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Map, Value, json};
use syntax_workout_markdown::{
    AddSet, Diagnostic, EditError, Editability, ExerciseRef, MarkdownDocument, ParsedSet, SetBody,
    SetDraft, SetLabel, SetUnit, Unpreserved,
};

const ORACLE_COMMIT: &str = "57d0cae0b0631b5d862191e4fb19a20ef222e349";
const SYNTAX_APP_MAIN: &str = "9fa2982ab090787b535e2ca5cb4bce27832152c5";
const MANIFEST_SHA256: &str = "b15acde69c7612ace4836a042904cfca2fecdfaa8c76335697896999a4fa2b50";
const COMMAND: &str = "cargo test -p syntax-workout-markdown --test syn_n07_diff -- --nocapture";

/// Files the prototype already claims to parse. Downgrading one of these to
/// unsupported is a test change, not a quiet pass.
const MUST_PASS: &[&str] = &[
    "2026-06-01_090000.workout.md",
    "2026-06-04_090000.workout.md",
    "custom-and-duplicate-names.workout.md",
    "empty.workout.md",
    "imported-healthkit.workout.md",
    "imported-strava.workout.md",
    "legacy-title-no-date.workout.md",
    "legacy-title-prose-date.workout.md",
    "rpe-warmup-notes.workout.md",
    "set-lifecycle-added.workout.md",
    "set-lifecycle-deleted.workout.md",
    "set-lifecycle-edited.workout.md",
    "timed-and-cardio.workout.md",
    "units-kg-lbs-bodyweight.workout.md",
    "whitespace-only.workout.md",
];

#[test]
fn syn_n07_corpus_diff() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let manifest_path = root.join("tests/fixtures/syn-n03/manifest.json");
    let manifest_bytes = fs::read(&manifest_path).expect("read manifest");
    assert_eq!(
        sha256(&manifest_bytes),
        MANIFEST_SHA256,
        "SYN-N03 manifest bytes changed"
    );
    let manifest: Value = serde_json::from_slice(&manifest_bytes).unwrap();
    let files = manifest["files"].as_array().expect("manifest files");

    let mut pins = Vec::new();
    let mut hashed_only = Vec::new();
    for entry in files {
        let repo = entry["repo"].as_str().unwrap();
        let path = entry["path"].as_str().unwrap();
        let expected = entry["sha256"].as_str().unwrap();
        if repo.ends_with("/syntax-app") {
            let local = root.join("tests/fixtures/syn-n03/syntax-app").join(path);
            let bytes =
                fs::read(&local).unwrap_or_else(|err| panic!("read {}: {err}", local.display()));
            assert_eq!(sha256(&bytes), expected, "hash mismatch for {path}");
            assert_eq!(bytes.len(), entry["bytes"].as_u64().unwrap() as usize);
            if !path.ends_with(".workout.md") {
                hashed_only.push(json!({
                    "path": path,
                    "sha256": expected,
                    "role": entry["role"],
                    "status": "hashed-only",
                    "reason": "Not a .workout.md document. The hash matches the SYN-N03 manifest. The parser was not applied.",
                }));
            }
        } else if path.starts_with("packages/core/src/")
            && matches!(
                entry["role"].as_str(),
                Some(
                    "oracle-parser"
                        | "oracle-formatter"
                        | "oracle-validation"
                        | "oracle-sanitize"
                        | "oracle-types"
                )
            )
        {
            let name = Path::new(path).file_name().unwrap();
            let local = root.join("tests/oracle/src").join(name);
            let bytes =
                fs::read(&local).unwrap_or_else(|err| panic!("read {}: {err}", local.display()));
            assert_eq!(sha256(&bytes), expected, "oracle pin mismatch for {path}");
            assert_eq!(ORACLE_COMMIT, entry["commit"].as_str().unwrap());
            pins.push(json!({
                "path": path,
                "sha256": expected,
                "role": entry["role"],
                "status": "oracle-pin",
            }));
        } else {
            pins.push(json!({
                "path": path,
                "repo": "sqminus/syntax",
                "status": "not-rehashed",
                "manifest_sha256": expected,
                "reason": "Pinned in the SYN-N03 manifest. This run did not re-read the bytes and did not invent a hash.",
            }));
        }
    }

    let not_hashed = manifest["not_hashed"].as_array().unwrap();
    let test_vault = not_hashed
        .iter()
        .find(|entry| entry["path"] == "Test-vault/workouts/*.workout.md")
        .expect("manifest records the unhashed Test-vault");
    assert_eq!(test_vault["expected_count"], 39);
    assert!(test_vault.get("sha256").is_none());
    assert!(test_vault.get("files").is_none());
    assert!(
        !root
            .join("tests/fixtures/syn-n03")
            .join("Test-vault")
            .exists(),
        "Test-vault bytes must not be added beside the corpus"
    );

    let workouts_dir = root.join("tests/fixtures/syn-n03/syntax-app/fixtures/vault/workouts");
    let before = hashes_in(&workouts_dir);
    let oracle = run_oracle(
        &root.join("tests/oracle/run-oracle.mjs"),
        &root.join("tests/oracle/src"),
        &workouts_dir,
    );
    assert_eq!(
        before,
        hashes_in(&workouts_dir),
        "oracle run wrote a fixture"
    );

    let mut oracle_by_file = HashMap::new();
    for item in oracle.as_array().expect("oracle array") {
        oracle_by_file.insert(item["file"].as_str().unwrap().to_string(), item.clone());
    }

    let mut cases = Vec::new();
    for entry in files {
        let path = entry["path"].as_str().unwrap();
        if !entry["repo"]
            .as_str()
            .is_some_and(|r| r.ends_with("/syntax-app"))
            || !path.ends_with(".workout.md")
        {
            continue;
        }
        let name = Path::new(path).file_name().unwrap().to_str().unwrap();
        let source_bytes = fs::read(workouts_dir.join(name)).unwrap();
        let source = String::from_utf8(source_bytes.clone()).unwrap();
        let oracle_case = oracle_by_file
            .remove(name)
            .unwrap_or_else(|| panic!("oracle missed {name}"));
        cases.push(diff_one(name, path, &source, &oracle_case));
    }
    assert!(
        oracle_by_file.is_empty(),
        "oracle returned a file outside the manifest"
    );
    cases.sort_by(|left, right| {
        left["file"]
            .as_str()
            .unwrap()
            .cmp(right["file"].as_str().unwrap())
    });

    let mut unsupported = vec![json!({
        "path": "Test-vault/workouts/*.workout.md",
        "status": "unsupported",
        "expected_count": 39,
        "hashed": false,
        "reason": test_vault["reason"],
    })];
    for entry in not_hashed {
        if entry["path"] == "Test-vault/workouts/*.workout.md" {
            continue;
        }
        assert!(entry.get("sha256").is_none());
        unsupported.push(json!({
            "path": entry["path"],
            "status": "not-hashed",
            "hashed": false,
            "reason": entry["reason"],
        }));
    }

    let pass_count = cases.iter().filter(|case| case["status"] == "pass").count();
    let unsupported_count = cases
        .iter()
        .filter(|case| case["status"] == "unsupported")
        .count();
    let fail_count = cases.iter().filter(|case| case["status"] == "fail").count();
    for name in MUST_PASS {
        let case = cases.iter().find(|case| case["file"] == *name).unwrap();
        assert_eq!(
            case["status"],
            "pass",
            "{name} must pass semantic comparison, got {}",
            serde_json::to_string_pretty(case).unwrap()
        );
    }

    let report = json!({
        "command": COMMAND,
        "oracle": {
            "repo": "sqminus/syntax",
            "ref": "main",
            "commit": ORACLE_COMMIT,
            "runner": "node --experimental-strip-types on a temp copy whose only edit is rewriting relative specifiers from .js to .ts",
            "compared": "parseAndValidate log fields: date, title, metadata, exercises, sets, notes. formatWorkout is used only to show text this prototype must keep.",
        },
        "corpus": {
            "repo": "sqminus/syntax",
            "ref": "main",
            "commit": SYNTAX_APP_MAIN,
            "manifest": "corpus-manifest.json",
            "manifest_sha256": MANIFEST_SHA256,
            "manifest_corpus_commit": "dd9a58d1b284f3374343d4993955440812174ae4",
            "note": "Fixture bytes on the corpus baseline match the manifest hashes from dd9a58d.",
        },
        "summary": {
            "workout_pass": pass_count,
            "workout_unsupported": unsupported_count,
            "workout_fail": fail_count,
            "test_vault_files": 39,
            "test_vault_hashed": false,
        },
        "workout_cases": cases,
        "hashed_only": hashed_only,
        "pins": pins,
        "not_hashed": unsupported,
    });

    let rendered = {
        let mut text = serde_json::to_string_pretty(&report).unwrap();
        text.push('\n');
        text
    };
    let report_path = root.join("../../evidence/SYN-N07/diff-report.json");
    if std::env::var("SYN_N07_UPDATE").ok().as_deref() == Some("1") {
        fs::create_dir_all(report_path.parent().unwrap()).unwrap();
        fs::write(&report_path, &rendered).unwrap();
    }
    let committed = fs::read_to_string(&report_path).unwrap_or_else(|err| {
        panic!(
            "read {}: {err}. Run with SYN_N07_UPDATE=1 after reviewing the diff.",
            report_path.display()
        )
    });
    assert_eq!(
        committed, rendered,
        "diff report drifted; review it before updating"
    );
    assert_eq!(fail_count, 0, "semantic failures:\n{rendered}");
    let unsupported_files: Vec<_> = cases
        .iter()
        .filter(|case| case["status"] == "unsupported")
        .map(|case| case["file"].as_str().unwrap())
        .collect();
    println!(
        "SYN-N07 {COMMAND}\npass {pass_count}, unsupported {unsupported_count}, fail {fail_count}, Test-vault hashed=false count=39\nunsupported workouts: {}",
        unsupported_files.join(", ")
    );
}

fn diff_one(file: &str, path: &str, source: &str, oracle: &Value) -> Value {
    let doc = MarkdownDocument::parse(source);
    let source_preserved = doc.format() == source;
    let parsed = &oracle["parsed"];
    let mut problems = Vec::new();
    if !source_preserved {
        problems.push("format() changed the source".to_string());
    }
    if sha256(source.as_bytes()) != sha256(doc.format().as_bytes()) {
        problems.push("format() hash differs from the input".to_string());
    }

    let (date, title) = match doc.heading() {
        Some(heading) => (heading.date.unwrap_or_default(), sanitize(&heading.title)),
        None => (String::new(), String::new()),
    };
    if date != parsed["date"].as_str().unwrap_or("") {
        problems.push(format!(
            "date: prototype {date:?}, oracle {:?}",
            parsed["date"]
        ));
    }
    if title != parsed["title"].as_str().unwrap_or("") {
        problems.push(format!(
            "title: prototype {title:?}, oracle {:?}",
            parsed["title"]
        ));
    }

    let metadata = projected_metadata(&doc);
    if !json_eq(&metadata, &parsed["metadata"]) {
        problems.push(format!(
            "metadata: prototype {metadata}, oracle {}",
            parsed["metadata"]
        ));
    }
    let notes = Value::Array(
        doc.notes()
            .iter()
            .map(|note| json!(sanitize(note)))
            .collect(),
    );
    if !json_eq(&notes, &parsed["notes"]) {
        problems.push(format!(
            "notes: prototype {notes}, oracle {}",
            parsed["notes"]
        ));
    }

    let oracle_exercises = parsed["exercises"].as_array().unwrap();
    let prototype_exercises = doc.exercises();
    if prototype_exercises.len() != oracle_exercises.len() {
        problems.push(format!(
            "exercise count: prototype {}, oracle {}",
            prototype_exercises.len(),
            oracle_exercises.len()
        ));
    }
    let source_sets = set_lines_by_exercise(source);
    if source_sets.len() != prototype_exercises.len() {
        problems.push("set-line walk disagreed with the prototype exercise count".to_string());
    }
    let unparsed_lines: Vec<usize> = doc
        .diagnostics()
        .iter()
        .filter(|diagnostic| diagnostic.construct == Unpreserved::UnparsedSet)
        .map(|diagnostic| diagnostic.line)
        .collect();

    let mut unsupported = diagnostics_json(doc.diagnostics());
    let exercise_count = prototype_exercises
        .len()
        .min(oracle_exercises.len())
        .min(source_sets.len());
    for index in 0..exercise_count {
        let prototype = &prototype_exercises[index];
        let oracle_exercise = &oracle_exercises[index];
        let name = sanitize(&prototype.name);
        if name != oracle_exercise["name"].as_str().unwrap_or("") {
            problems.push(format!(
                "exercise {index} name: prototype {name:?}, oracle {:?}",
                oracle_exercise["name"]
            ));
        }
        let oracle_sets = oracle_exercise["sets"].as_array().unwrap();
        let mut prototype_index = 0;
        let mut oracle_index = 0;
        for source_set in &source_sets[index] {
            if unparsed_lines.contains(&source_set.line) {
                let oracle_set = oracle_sets
                    .get(oracle_index)
                    .cloned()
                    .unwrap_or(Value::Null);
                if let Some(entry) = unsupported.iter_mut().find(|entry| {
                    entry["line"] == source_set.line && entry["construct"] == "unparsed-set"
                }) {
                    entry["oracle_set"] = oracle_set;
                    entry["line_text"] = json!(source_set.body);
                }
                oracle_index += 1;
                continue;
            }
            let Some(prototype_set) = prototype.sets.get(prototype_index) else {
                problems.push(format!(
                    "exercise {index} ran out of parsed sets at line {}",
                    source_set.line
                ));
                break;
            };
            let projected = project_set(&prototype_set.parsed);
            let Some(oracle_set) = oracle_sets.get(oracle_index) else {
                problems.push(format!(
                    "exercise {index} has no oracle set for line {}",
                    source_set.line
                ));
                break;
            };
            if !json_eq(&projected, oracle_set) {
                problems.push(format!(
                    "exercise {index} set line {}: prototype {projected}, oracle {oracle_set}",
                    source_set.line
                ));
            }
            prototype_index += 1;
            oracle_index += 1;
        }
        if prototype_index != prototype.sets.len() {
            problems.push(format!(
                "exercise {index} left {} parsed sets unused",
                prototype.sets.len() - prototype_index
            ));
        }
        if oracle_index != oracle_sets.len() {
            problems.push(format!(
                "exercise {index} left {} oracle sets unused",
                oracle_sets.len() - oracle_index
            ));
        }
    }

    let read_only = matches!(doc.editability(), Editability::ReadOnly { .. });
    let editable = matches!(doc.editability(), Editability::Editable);
    if read_only == editable {
        problems.push("editability was neither editable nor read-only".to_string());
    }
    let edit_rejected = if read_only {
        let mut edited = doc.clone();
        let rejected = matches!(
            edited.apply(AddSet {
                exercise: ExerciseRef(0),
                set: SetDraft::kg(60.0, 5),
            }),
            Err(EditError::ReadOnly { .. })
        );
        if edited.format() != source {
            problems.push("rejected AddSet changed the source".to_string());
        }
        if !rejected {
            problems.push("read-only document accepted AddSet".to_string());
        }
        rejected && edited.format() == source
    } else {
        false
    };

    let has_streams = parsed.get("streams").is_some();
    let has_laps = parsed.get("laps").is_some();
    if editable && (has_streams || has_laps) {
        problems.push(
            "editable document would have to match streams or laps, and this prototype does not model them"
                .to_string(),
        );
    }
    if editable && !doc.diagnostics().is_empty() {
        problems.push("editable document still has diagnostics".to_string());
    }
    if read_only && doc.diagnostics().is_empty() {
        problems.push("read-only document has no diagnostic".to_string());
    }

    let oracle_formatted = oracle["formatted"].as_str().unwrap();
    let source_lines: Vec<&str> = source.lines().collect();
    let formatted_lines: Vec<&str> = oracle_formatted.lines().collect();
    let preserved_lines = multiset_only(&source_lines, &formatted_lines);
    let oracle_inserted_lines = multiset_only(&formatted_lines, &source_lines);
    if oracle["formatEqualsInput"] == false && doc.format() == oracle_formatted {
        problems.push("format() adopted the oracle formatter rewrite".to_string());
    }

    let status = if !problems.is_empty() {
        "fail"
    } else if editable {
        "pass"
    } else {
        "unsupported"
    };

    let mut case = Map::new();
    case.insert("file".into(), json!(file));
    case.insert("path".into(), json!(path));
    case.insert("sha256".into(), json!(sha256(source.as_bytes())));
    case.insert("status".into(), json!(status));
    case.insert(
        "editability".into(),
        json!(if editable { "editable" } else { "read-only" }),
    );
    case.insert("source_preserved".into(), json!(source_preserved));
    case.insert("edit_rejected".into(), json!(edit_rejected));
    case.insert("semantic_problems".into(), json!(problems));
    case.insert("diagnostics".into(), json!(unsupported));
    case.insert("oracle_validation".into(), oracle["validation"].clone());
    case.insert(
        "oracle_format_equals_input".into(),
        oracle["formatEqualsInput"].clone(),
    );
    case.insert("preserved_lines".into(), json!(preserved_lines));
    case.insert(
        "oracle_formatter_inserted_lines".into(),
        json!(oracle_inserted_lines),
    );
    if has_streams {
        case.insert(
            "oracle_streams_not_compared".into(),
            parsed["streams"].clone(),
        );
    }
    if has_laps {
        case.insert("oracle_laps_not_compared".into(), parsed["laps"].clone());
    }
    Value::Object(case)
}

fn diagnostics_json(diagnostics: &[Diagnostic]) -> Vec<Value> {
    diagnostics
        .iter()
        .map(|diagnostic| {
            json!({
                "line": diagnostic.line,
                "construct": construct_id(diagnostic.construct),
                "message": diagnostic.message,
            })
        })
        .collect()
}

fn construct_id(construct: Unpreserved) -> &'static str {
    match construct {
        Unpreserved::Streams => "fenced-streams",
        Unpreserved::Laps => "fenced-laps",
        Unpreserved::OtherFence => "other-fence",
        Unpreserved::UnclosedFence => "unclosed-fence",
        Unpreserved::UnparsedSet => "unparsed-set",
        Unpreserved::UnattachedList => "unattached-list",
        Unpreserved::ExtraHeading => "extra-heading",
        Unpreserved::UnknownLine => "unknown-line",
        Unpreserved::MixedNewlines => "mixed-newlines",
    }
}

fn projected_metadata(doc: &MarkdownDocument) -> Value {
    let mut metadata = Map::new();
    for entry in doc.metadata() {
        metadata.insert(camel_case(&entry.key), json!(sanitize(&entry.value)));
    }
    Value::Object(metadata)
}

fn project_set(parsed: &ParsedSet) -> Value {
    let mut set = Map::new();
    if parsed.warmup {
        set.insert("warmup".into(), json!(true));
    }
    if let Some(note) = &parsed.note {
        set.insert("note".into(), json!(sanitize(note)));
    }
    if let Some(rpe) = parsed.rpe {
        set.insert("rpe".into(), number(rpe));
    }
    match &parsed.body {
        SetBody::Load {
            weight, unit, reps, ..
        } => {
            if let Some(weight) = weight {
                set.insert("weight".into(), number(*weight));
            }
            set.insert(
                "unit".into(),
                json!(match unit {
                    SetUnit::Kg => "kg",
                    SetUnit::Lbs => "lbs",
                    SetUnit::Bodyweight => "bw",
                }),
            );
            set.insert("reps".into(), json!(reps));
        }
        SetBody::Timed { duration } => {
            set.insert("duration".into(), json!(duration));
        }
        SetBody::Distance { distance } => {
            set.insert("distance".into(), json!(distance));
        }
        SetBody::Cardio {
            distance, duration, ..
        } => {
            // The 1.0.5 oracle drops @load on distance × time. Projecting it
            // would disagree with parseAndValidate. evidence/SYN-N29/compat.md
            // records that gap; this differential stays on the shared fields.
            set.insert("distance".into(), json!(distance));
            set.insert("duration".into(), json!(duration));
        }
        SetBody::Labeled { label, value } => match label {
            SetLabel::Distance => {
                set.insert("distance".into(), json!(value));
            }
            SetLabel::Pace => {
                set.insert("note".into(), json!(format!("Pace: {value}")));
            }
            SetLabel::Target => {
                set.insert("note".into(), json!(format!("Target: {value}")));
            }
            SetLabel::Time | SetLabel::Duration => {
                set.insert("duration".into(), json!(value));
            }
        },
    }
    Value::Object(set)
}

fn number(value: f64) -> Value {
    if value.is_finite() && value.fract() == 0.0 && (0.0..u64::MAX as f64).contains(&value) {
        json!(value as u64)
    } else {
        json!(value)
    }
}

/// Same key folding as the oracle `camelCase`. Original spelling stays in the source.
fn camel_case(key: &str) -> String {
    let lower: Vec<char> = key.to_lowercase().chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while index < lower.len() {
        if is_separator(lower[index]) {
            while index < lower.len() && is_separator(lower[index]) {
                index += 1;
            }
            if index < lower.len() {
                for ch in lower[index].to_uppercase() {
                    out.push(ch);
                }
                index += 1;
            }
        } else {
            out.push(lower[index]);
            index += 1;
        }
    }
    out
}

fn is_separator(ch: char) -> bool {
    matches!(ch, '-' | '_') || ch.is_whitespace()
}

/// Same transformations as the oracle `sanitizeText`.
fn sanitize(input: &str) -> String {
    let mut stripped = String::new();
    let chars: Vec<char> = input.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '<'
            && let Some(end) = chars[index + 1..].iter().position(|ch| *ch == '>')
        {
            index += end + 2;
            continue;
        }
        stripped.push(chars[index]);
        index += 1;
    }
    stripped
        .chars()
        .filter(|ch| !is_stripped_control(*ch))
        .collect()
}

fn is_stripped_control(ch: char) -> bool {
    let code = ch as u32;
    code <= 0x08 || code == 0x0B || code == 0x0C || (0x0E..=0x1F).contains(&code) || code == 0x7F
}

struct SourceSet {
    line: usize,
    body: String,
}

fn set_lines_by_exercise(source: &str) -> Vec<Vec<SourceSet>> {
    let mut exercises = Vec::new();
    let mut in_fence = false;
    let mut seen_exercise = false;
    for (number, text) in numbered_lines(source) {
        let trimmed = text.trim();
        if in_fence {
            if trimmed == "```" {
                in_fence = false;
            }
            continue;
        }
        if let Some(info) = trimmed.strip_prefix("```")
            && !info.is_empty()
            && !info.chars().any(char::is_whitespace)
        {
            in_fence = true;
            continue;
        }
        if trimmed.starts_with("## ") || trimmed.starts_with("### ") {
            exercises.push(Vec::new());
            seen_exercise = true;
            continue;
        }
        if seen_exercise && let Some(body) = trimmed.strip_prefix("- ") {
            exercises.last_mut().unwrap().push(SourceSet {
                line: number,
                body: body.trim().to_string(),
            });
        }
    }
    exercises
}

fn numbered_lines(source: &str) -> Vec<(usize, &str)> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut index = 0;
    let mut number = 1;
    while index < bytes.len() {
        let start = index;
        while index < bytes.len() && bytes[index] != b'\n' && bytes[index] != b'\r' {
            index += 1;
        }
        let text = &source[start..index];
        if index < bytes.len() && bytes[index] == b'\r' {
            index += 1;
            if index < bytes.len() && bytes[index] == b'\n' {
                index += 1;
            }
        } else if index < bytes.len() && bytes[index] == b'\n' {
            index += 1;
        }
        lines.push((number, text));
        number += 1;
    }
    lines
}

fn multiset_only(left: &[&str], right: &[&str]) -> Vec<String> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for line in right {
        *counts.entry(*line).or_insert(0) += 1;
    }
    let mut only = Vec::new();
    for line in left {
        let count = counts.entry(*line).or_insert(0);
        if *count == 0 {
            only.push((*line).to_string());
        } else {
            *count -= 1;
        }
    }
    only
}

fn json_eq(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => match (left.as_f64(), right.as_f64()) {
            (Some(left), Some(right)) => left == right,
            _ => left == right,
        },
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| json_eq(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .all(|(key, value)| right.get(key).is_some_and(|other| json_eq(value, other)))
        }
        _ => left == right,
    }
}

fn run_oracle(script: &Path, src: &Path, workouts: &Path) -> Value {
    let output = Command::new("node")
        .env("NODE_NO_WARNINGS", "1")
        .arg(script)
        .arg(src)
        .arg(workouts)
        .output()
        .expect("node 22 is required to run the TypeScript oracle");
    if !output.status.success() {
        panic!(
            "oracle runner failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "oracle JSON: {err}\n{}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}

fn hashes_in(dir: &Path) -> Vec<(String, String)> {
    let mut names = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".workout.md"))
        })
        .collect::<Vec<_>>();
    names.sort();
    names
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).unwrap();
            (
                path.file_name().unwrap().to_str().unwrap().to_string(),
                sha256(&bytes),
            )
        })
        .collect()
}

fn sha256(bytes: &[u8]) -> String {
    // Compact SHA-256. The manifest pins are compared against this output.
    fn rotr(value: u32, bits: u32) -> u32 {
        value.rotate_right(bits)
    }
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64) * 8;
    let mut data = bytes.to_vec();
    data.push(0x80);
    while (data.len() % 64) != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in data.chunks(64) {
        let mut words = [0u32; 64];
        for index in 0..16 {
            words[index] = u32::from_be_bytes(chunk[index * 4..index * 4 + 4].try_into().unwrap());
        }
        for index in 16..64 {
            let s0 =
                rotr(words[index - 15], 7) ^ rotr(words[index - 15], 18) ^ (words[index - 15] >> 3);
            let s1 =
                rotr(words[index - 2], 17) ^ rotr(words[index - 2], 19) ^ (words[index - 2] >> 10);
            words[index] = words[index - 16]
                .wrapping_add(s0)
                .wrapping_add(words[index - 7])
                .wrapping_add(s1);
        }
        let mut a = state[0];
        let mut b = state[1];
        let mut c = state[2];
        let mut d = state[3];
        let mut e = state[4];
        let mut f = state[5];
        let mut g = state[6];
        let mut h = state[7];
        for index in 0..64 {
            let s1 = rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(words[index]);
            let s0 = rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(value);
        }
    }
    state.iter().map(|word| format!("{word:08x}")).collect()
}
