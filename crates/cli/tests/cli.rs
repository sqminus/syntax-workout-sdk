//! End-to-end tests for the `syntax` binary against temporary vaults.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::Stdio;

use common::*;
use serde_json::json;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.006
}

fn root_entries(vault: &TempVault) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(&vault.root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn fixture_vault() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../markdown/tests/fixtures/syn-n03/syntax-app/fixtures/vault")
}

// ------------------------------------------------------------- global

#[test]
fn help_version_and_usage_errors() {
    let help = run_plain(&["--help"]);
    assert_eq!(help.code, 0);
    assert!(help.stdout.contains("syntax next set"));
    let version = run_plain(&["--version"]);
    assert_eq!(version.code, 0);
    assert!(version.stdout.starts_with("syntax "));
    assert_eq!(run_plain(&[]).code, 2);

    let vault = TempVault::empty();
    for args in [
        &["bogus"][..],
        &["summary", "--limit", "2"],
        &["summary", "--days", "abc"],
        &["summary", "--days", "0"],
        &["summary", "extra"],
        &["history", "--limit", "0"],
        &["next"],
        &["next", "frob"],
        &["coach"],
        &["validate", "a", "b"],
        &["summary", "--wat"],
    ] {
        let out = run(&vault.root, args);
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
        assert!(
            out.stderr.starts_with("syntax: "),
            "{args:?}: {}",
            out.stderr
        );
    }
}

#[test]
fn json_errors_go_to_stdout() {
    let vault = TempVault::sample();
    let out = run(&vault.root, &["pr", "--exercise", "squat", "--json"]);
    assert_eq!(out.code, 1);
    assert!(out.json()["error"].as_str().unwrap().contains("squat"));
}

#[test]
fn vault_resolution_flag_env_and_cwd() {
    let vault = TempVault::sample();
    let other = TempVault::empty();

    let from_env = bin()
        .args(["summary", "--json"])
        .env("SYNTAX_VAULT", &vault.root)
        .output()
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&from_env.stdout).unwrap();
    assert_eq!(json["workout_count"], 3);

    // --vault wins over SYNTAX_VAULT.
    let flag = bin()
        .args(["summary", "--json", "--vault"])
        .arg(&other.root)
        .env("SYNTAX_VAULT", &vault.root)
        .output()
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&flag.stdout).unwrap();
    assert_eq!(json["workout_count"], 0);

    // Default is the current directory.
    let cwd = bin()
        .args(["summary", "--json"])
        .current_dir(&vault.root)
        .output()
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&cwd.stdout).unwrap();
    assert_eq!(json["workout_count"], 3);
    assert_eq!(json["vault"], ".");
}

// ------------------------------------------------------------- summary

#[test]
fn summary_all_time() {
    let vault = TempVault::sample();
    let out = run(&vault.root, &["summary", "--json"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["workout_count"], 3);
    // Warmups excluded: 80×5, 85×3, BW×10, 80×8, 135lbs×5, 85×3.
    assert_eq!(json["total_sets"], 6);
    let expected =
        400.0 + 255.0 + 640.0 + syntax_workout_core::stats::lbs_to_kg(135.0) * 5.0 + 255.0;
    assert!(close(json["total_volume_kg"].as_f64().unwrap(), expected));
    assert_eq!(json["last_workout_date"], "2026-11-27");
    assert_eq!(json["exercise_count"], 3);
    assert_eq!(json["next_exists"], false);
    assert_eq!(json["coach_exists"], true);
    assert_eq!(json["days"], serde_json::Value::Null);

    let text = run(&vault.root, &["summary"]);
    assert!(text.stdout.contains("workouts:     3"), "{}", text.stdout);
    assert!(
        text.stdout.contains("volume:       1856.17 kg"),
        "{}",
        text.stdout
    );
    assert!(text.stdout.contains("coach.md:     yes"));
}

#[test]
fn summary_day_window_includes_today() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["summary", "--days", "7", "--json"]).json();
    assert_eq!(json["since"], "2026-11-24");
    assert_eq!(json["workout_count"], 1);
    assert_eq!(json["total_sets"], 2);
    assert_eq!(json["exercise_count"], 2);
    assert!(close(json["total_volume_kg"].as_f64().unwrap(), 946.17));

    let json = run(&vault.root, &["summary", "--days=11", "--json"]).json();
    assert_eq!(json["since"], "2026-11-20");
    assert_eq!(json["workout_count"], 2);

    let json = run(&vault.root, &["summary", "--days", "1", "--json"]).json();
    assert_eq!(json["workout_count"], 0);
    assert_eq!(json["last_workout_date"], serde_json::Value::Null);
}

#[test]
fn summary_of_empty_vault_and_next_flag() {
    let vault = TempVault::empty();
    vault.write("next.md", "# Next\n\n## Exercises\n- Squat\n");
    let json = run(&vault.root, &["summary", "--json"]).json();
    assert_eq!(json["workout_count"], 0);
    assert_eq!(json["total_volume_kg"].as_f64(), Some(0.0));
    assert_eq!(json["next_exists"], true);
    assert_eq!(json["coach_exists"], false);
}

// ------------------------------------------------------------- history

#[test]
fn history_lists_recent_workouts_newest_first() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["history", "--json"]).json();
    let dates: Vec<_> = json["workouts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["date"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(dates, ["2026-11-27", "2026-11-20", "2026-10-01"]);
    assert_eq!(json["workouts"][0]["title"], "Push B");
    assert_eq!(
        json["workouts"][0]["exercises"],
        json!(["bench press", "Overhead Press"])
    );
    assert_eq!(
        json["workouts"][2]["path"],
        "workouts/old/2026-10-01_090000.workout.md"
    );

    let json = run(&vault.root, &["history", "--limit", "1", "--json"]).json();
    assert_eq!(json["workouts"].as_array().unwrap().len(), 1);

    let text = run(&vault.root, &["history"]).stdout;
    assert!(text.starts_with("2026-11-27  Push B"), "{text}");
}

#[test]
fn history_for_exercise_is_case_insensitive_with_epley() {
    let vault = TempVault::sample();
    let out = run(
        &vault.root,
        &["history", "--exercise", "BENCH   press", "--json"],
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    let json = out.json();
    assert_eq!(json["exercise"], "Bench Press");
    let sessions = json["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 3);
    assert_eq!(sessions[0]["date"], "2026-11-27");
    // 80 × (1 + 8/30)
    assert!(close(sessions[0]["best_e1rm_kg"].as_f64().unwrap(), 101.33));
    let push_a = &sessions[1]["sets"];
    assert_eq!(push_a.as_array().unwrap().len(), 3);
    assert_eq!(push_a[0]["warmup"], true);
    assert_eq!(push_a[1]["weight_kg"].as_f64(), Some(80.0));
    assert_eq!(push_a[1]["reps"], 5);
    assert!(close(push_a[1]["e1rm_kg"].as_f64().unwrap(), 93.33));
    assert_eq!(push_a[2]["rpe"].as_f64(), Some(9.0));
    // Warmups are excluded from the session best.
    assert!(close(sessions[1]["best_e1rm_kg"].as_f64().unwrap(), 93.5));

    let json = run(
        &vault.root,
        &[
            "history",
            "--exercise",
            "bench press",
            "--limit",
            "2",
            "--json",
        ],
    )
    .json();
    assert_eq!(json["sessions"].as_array().unwrap().len(), 2);

    let json = run(
        &vault.root,
        &["history", "--exercise", "pull-ups", "--json"],
    )
    .json();
    assert_eq!(json["sessions"][0]["sets"][0]["bodyweight"], true);
    assert_eq!(
        json["sessions"][0]["sets"][0]["e1rm_kg"],
        serde_json::Value::Null
    );

    let text = run(&vault.root, &["history", "--exercise", "bench press"]).stdout;
    assert!(text.contains("e1RM 101.33 kg"), "{text}");
}

#[test]
fn history_unknown_exercise_suggests_names() {
    let vault = TempVault::sample();
    let out = run(&vault.root, &["history", "--exercise", "Incline Bench"]);
    assert_eq!(out.code, 1);
    assert!(
        out.stderr.contains("did you mean: Bench Press"),
        "{}",
        out.stderr
    );
}

#[test]
fn history_of_program_only_exercise_is_empty() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["history", "--exercise", "dips", "--json"]).json();
    assert_eq!(json["exercise"], "Dips");
    assert_eq!(json["sessions"], json!([]));
}

// ------------------------------------------------------------- pr

#[test]
fn pr_records_per_exercise() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["pr", "--json"]).json();
    let records = json["records"].as_array().unwrap();
    let names: Vec<_> = records
        .iter()
        .map(|r| r["exercise"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Bench Press", "Overhead Press", "Pull-ups"]);

    let bench = &records[0];
    // 85 × 3 appears on 2026-10-01 and 2026-11-20; the first date wins.
    assert_eq!(bench["best_weight"]["weight_kg"].as_f64(), Some(85.0));
    assert_eq!(bench["best_weight"]["reps"], 3);
    assert_eq!(bench["best_weight"]["date"], "2026-10-01");
    assert!(close(
        bench["best_e1rm"]["e1rm_kg"].as_f64().unwrap(),
        101.33
    ));
    assert_eq!(bench["best_e1rm"]["date"], "2026-11-27");
    assert_eq!(bench["best_volume_set"]["volume_kg"].as_f64(), Some(640.0));
    assert_eq!(bench["best_volume_set"]["date"], "2026-11-27");

    let ohp = &records[1];
    assert!(close(
        ohp["best_weight"]["weight_kg"].as_f64().unwrap(),
        61.23
    ));

    let pullups = &records[2];
    assert_eq!(pullups["best_weight"], serde_json::Value::Null);
    assert_eq!(pullups["best_reps"]["reps"], 10);
}

#[test]
fn pr_ignores_warmups_and_filters_by_exercise() {
    let vault = TempVault::empty();
    vault.write(
        "workouts/a.workout.md",
        "# 2026-11-01 A\n\n## Squat\n- 200kg × 1 *warmup*\n- 100kg × 5\n",
    );
    vault.write(
        "workouts/b.workout.md",
        "# 2026-11-02 B\n\n## Deadlift\n- 150kg × 3\n",
    );
    let json = run(&vault.root, &["pr", "--exercise", "SQUAT", "--json"]).json();
    let records = json["records"].as_array().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["best_weight"]["weight_kg"].as_f64(), Some(100.0));
    let text = run(&vault.root, &["pr", "--exercise", "squat"]).stdout;
    assert!(
        text.contains("best weight: 100 kg × 5  (2026-11-01)"),
        "{text}"
    );
}

// ------------------------------------------------------------- exercises

#[test]
fn exercises_are_deduplicated_with_counts() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["exercises", "--json"]).json();
    assert_eq!(json["count"], 5);
    assert!(
        json["builtin_exercises"]
            .as_array()
            .unwrap()
            .iter()
            .any(|exercise| {
                exercise["name"] == "Bench Press" && exercise["illustration"] == "bench-press"
            })
    );
    let list = json["exercises"].as_array().unwrap();
    let names: Vec<_> = list.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        [
            "Bench Press",
            "Dips",
            "Lat Pulldown",
            "Overhead Press",
            "Pull-ups"
        ]
    );
    assert_eq!(list[0]["sessions"], 3);
    assert_eq!(list[0]["last_performed"], "2026-11-27");
    assert_eq!(list[0]["programs"], json!(["programs/push.md"]));
    assert_eq!(list[0]["custom"], false);
    assert_eq!(list[1]["sessions"], 0);
    assert_eq!(list[1]["last_performed"], serde_json::Value::Null);
    // Custom catalog entry from exercises.json is merged with metadata.
    assert_eq!(list[2]["custom"], true);
    assert_eq!(list[2]["id"], "x");
    assert_eq!(list[2]["type"], "compound");
    assert_eq!(list[2]["primary_muscles"], json!(["lats"]));
    assert_eq!(list[2]["secondary_muscles"], json!(["biceps"]));
    assert_eq!(list[2]["equipment"], json!(["cable"]));

    let text = run(&vault.root, &["exercises"]).stdout;
    assert!(text.contains("Bench Press"));
    assert!(!text.contains("bench press"));
}

#[test]
fn exercises_follow_custom_aliases() {
    let vault = TempVault::sample();
    vault.write(
        "workouts/c.workout.md",
        "# 2026-11-28 Pull\n\n## pulldown\n- 50kg × 10\n",
    );
    let json = run(&vault.root, &["exercises", "--json"]).json();
    let lat = json["exercises"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["name"] == "Lat Pulldown")
        .expect("alias maps to the custom name");
    assert_eq!(lat["custom"], true);
    assert_eq!(lat["sessions"], 1);
}

// ------------------------------------------------------------- validate

#[test]
fn validate_clean_vault() {
    let vault = TempVault::sample();
    vault.write("next.md", "# Next\n\n## Exercises\n- Bench Press\n");
    let out = run(&vault.root, &["validate", "--json"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let json = out.json();
    assert_eq!(json["ok"], true);
    assert_eq!(json["file_count"], 6);
    let kinds: Vec<_> = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["path"].as_str().unwrap().to_string(),
                f["kind"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert!(kinds.contains(&("next.md".into(), "next".into())));
    assert!(kinds.contains(&("programs/push.md".into(), "program".into())));
    assert!(kinds.contains(&(
        "workouts/old/2026-10-01_090000.workout.md".into(),
        "workout".into()
    )));
    // coach.md is not a validated document.
    assert!(!kinds.iter().any(|(path, _)| path == "coach.md"));
}

#[test]
fn validate_reports_errors_and_exits_non_zero() {
    let vault = TempVault::sample();
    vault.write("workouts/bad.workout.md", "## Bench\n- 60kg × 5 @RPE11\n");
    vault.write("workouts/empty.workout.md", "\n");
    vault.write("next.md", "# Next\nscheduled: 2026-02-30\n\n## Exercises\n");
    vault.write("programs/broken.md", "no title\n");
    let out = run(&vault.root, &["validate", "--json"]);
    assert_eq!(out.code, 1);
    let json = out.json();
    assert_eq!(json["ok"], false);
    let failing: Vec<_> = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["ok"] == false)
        .map(|f| f["path"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        failing,
        [
            "next.md",
            "programs/broken.md",
            "workouts/bad.workout.md",
            "workouts/empty.workout.md"
        ]
    );
    let next = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "next.md")
        .unwrap();
    let messages: Vec<_> = next["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["message"].as_str().unwrap())
        .collect();
    assert!(
        messages.iter().any(|m| m.contains("scheduled")),
        "{messages:?}"
    );
    assert!(
        messages.iter().any(|m| m.contains("no exercise items")),
        "{messages:?}"
    );
    assert_eq!(next["errors"][0]["line"], 2);

    let text = run(&vault.root, &["validate"]);
    assert_eq!(text.code, 1);
    assert!(
        text.stdout
            .contains("workouts/bad.workout.md: error: missing"),
        "{}",
        text.stdout
    );
    assert!(text.stdout.contains("FAILED"));
}

#[test]
fn validate_single_file_and_strict_warnings() {
    let vault = TempVault::empty();
    vault.write(
        "workouts/w.workout.md",
        "# 2026-11-01 W\n\n## Bench\n- 60kg × 5\n- 60kg × 5 → 50kg × 8\n",
    );
    let file = vault.path("workouts/w.workout.md");
    let file = file.to_str().unwrap();
    let out = run(&vault.root, &["validate", file, "--json"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let json = out.json();
    assert_eq!(json["file_count"], 1);
    assert_eq!(json["warning_count"], 1);
    assert_eq!(json["files"][0]["warnings"][0]["line"], 5);

    let strict = run(&vault.root, &["validate", file, "--strict", "--json"]);
    assert_eq!(strict.code, 1);
    assert_eq!(strict.json()["ok"], false);
}

#[test]
fn validate_missing_path_fails() {
    let vault = TempVault::empty();
    let missing = vault.path("nope.workout.md");
    let out = run(&vault.root, &["validate", missing.to_str().unwrap()]);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("no such file"));
}

#[test]
fn validate_fixture_vault_from_markdown_crate() {
    let out = run(&fixture_vault(), &["validate", "--json"]);
    assert_eq!(out.code, 1);
    let json = out.json();
    let failing: Vec<_> = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["ok"] == false)
        .map(|f| f["path"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        failing,
        [
            "workouts/empty.workout.md",
            "workouts/malformed-unclosed-fence.workout.md",
            "workouts/whitespace-only.workout.md",
        ]
    );
    // Streams and laps are preserved data, not findings.
    let streams = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["path"] == "workouts/streams-and-laps.workout.md")
        .unwrap();
    assert_eq!(streams["warnings"], json!([]));
    assert_eq!(streams["errors"], json!([]));
}

// ------------------------------------------------------------- next

#[test]
fn next_set_normalizes_names_and_writes_documented_format() {
    let vault = TempVault::sample();
    let out = run(
        &vault.root,
        &[
            "next",
            "set",
            "--title",
            "Push C",
            "--note",
            "keep RPE ≤ 8",
            "--scheduled",
            "2026-12-01",
            "--exercise",
            "bench press | 5x5 @ 82.5kg",
            "--exercise",
            "  overhead   PRESS ",
            "--exercise",
            "dips",
            "--exercise",
            "pulldown | 3x10",
            "--exercise",
            "Cable Fly",
            "--exercise",
            "cable fly | 2x15",
            "--json",
        ],
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    let expected = "# Push C\n\nnote: keep RPE ≤ 8\nscheduled: 2026-12-01\n\n## Exercises\n- Bench Press | 5x5 @ 82.5kg\n- Overhead Press\n- Dips\n- Lat Pulldown | 3x10\n- Cable Fly\n- Cable Fly | 2x15\n";
    assert_eq!(vault.read("next.md"), expected);
    let json = out.json();
    assert_eq!(json["markdown"], expected);
    assert_eq!(json["new_exercises"], json!(["Cable Fly"]));
    let warnings = json["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].as_str().unwrap().contains("Cable Fly"));
    assert_eq!(
        json["normalized"][0],
        json!({ "input": "bench press", "canonical": "Bench Press" })
    );
    assert_eq!(
        json["exercises"][0],
        json!({ "name": "Bench Press", "target": "5x5 @ 82.5kg" })
    );
    // No temp file is left next to next.md.
    assert!(
        !root_entries(&vault)
            .iter()
            .any(|name| name.ends_with(".tmp"))
    );

    let text = run(
        &vault.root,
        &["next", "set", "--title", "X", "--exercise", "Zercher Squat"],
    );
    assert_eq!(text.code, 0);
    assert!(text.stderr.is_empty());
    assert!(
        text.stdout
            .contains("warning: new exercise not found in vault history: Zercher Squat")
    );
}

#[test]
fn next_set_without_metadata_and_overwrite() {
    let vault = TempVault::sample();
    vault.write("next.md", "# Old plan\n\n## Exercises\n- Squat\n");
    let out = run(
        &vault.root,
        &["next", "set", "--title", "Pull", "--exercise", "PULL-UPS"],
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(
        vault.read("next.md"),
        "# Pull\n\n## Exercises\n- Pull-ups\n"
    );
    let validated = run(
        &vault.root,
        &["validate", vault.path("next.md").to_str().unwrap()],
    );
    assert_eq!(validated.code, 0, "{}", validated.stdout);
}

#[test]
fn next_set_rejects_bad_input_without_touching_next_md() {
    let vault = TempVault::sample();
    let original = "# Keep\n\n## Exercises\n- Squat\n";
    vault.write("next.md", original);
    for args in [
        &["next", "set", "--exercise", "Squat"][..],
        &["next", "set", "--title", "T"],
        &["next", "set", "--title", "  ", "--exercise", "Squat"],
        &[
            "next",
            "set",
            "--title",
            "T",
            "--scheduled",
            "2026-13-01",
            "--exercise",
            "Squat",
        ],
        &[
            "next",
            "set",
            "--title",
            "T",
            "--scheduled",
            "tomorrow",
            "--exercise",
            "Squat",
        ],
        &["next", "set", "--title", "T", "--exercise", " | 5x5"],
        &["next", "set", "--title", "T", "--exercise", "a | b | c"],
        &[
            "next",
            "set",
            "--title",
            "T",
            "--days",
            "3",
            "--exercise",
            "Squat",
        ],
    ] {
        let out = run(&vault.root, args);
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
        assert_eq!(vault.read("next.md"), original, "{args:?}");
    }
    assert_eq!(
        root_entries(&vault)
            .iter()
            .filter(|n| n.contains("next"))
            .count(),
        1
    );
}

#[test]
fn next_set_reports_write_failure() {
    let vault = TempVault::empty();
    // A non-empty directory named next.md makes the final rename fail.
    vault.write("next.md/keep", "x");
    let out = run(
        &vault.root,
        &["next", "set", "--title", "T", "--exercise", "Squat"],
    );
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("write"), "{}", out.stderr);
    assert_eq!(vault.read("next.md/keep"), "x");
    assert_eq!(root_entries(&vault), ["next.md"]);
}

#[test]
fn next_show_and_clear() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["next", "show", "--json"]).json();
    assert_eq!(json["exists"], false);
    let text = run(&vault.root, &["next", "show"]);
    assert_eq!(text.code, 0);
    assert!(text.stdout.contains("No next.md"));

    run(
        &vault.root,
        &[
            "next",
            "set",
            "--title",
            "Legs",
            "--note",
            "n",
            "--exercise",
            "Squat | 5x5",
        ],
    );
    let json = run(&vault.root, &["next", "show", "--json"]).json();
    assert_eq!(json["exists"], true);
    assert_eq!(json["title"], "Legs");
    assert_eq!(json["note"], "n");
    assert_eq!(json["scheduled"], serde_json::Value::Null);
    assert_eq!(
        json["exercises"],
        json!([{ "name": "Squat", "target": "5x5" }])
    );
    assert_eq!(json["errors"], json!([]));
    let text = run(&vault.root, &["next", "show"]).stdout;
    assert_eq!(text, vault.read("next.md"));

    let cleared = run(&vault.root, &["next", "clear", "--json"]).json();
    assert_eq!(cleared["cleared"], true);
    assert!(!vault.exists("next.md"));
    let again = run(&vault.root, &["next", "clear", "--json"]);
    assert_eq!(again.code, 0);
    assert_eq!(again.json()["cleared"], false);
}

#[test]
fn next_show_reports_hand_edited_problems() {
    let vault = TempVault::empty();
    vault.write(
        "next.md",
        "# Hand edited\nscheduled: soon\n\n## Exercises\n- Squat\nrandom\n",
    );
    let json = run(&vault.root, &["next", "show", "--json"]).json();
    assert_eq!(json["title"], "Hand edited");
    assert_eq!(json["exercises"][0]["name"], "Squat");
    assert_eq!(json["errors"].as_array().unwrap().len(), 1);
    assert_eq!(json["warnings"].as_array().unwrap().len(), 1);
}

// ------------------------------------------------------------- coach

#[test]
fn coach_show_reads_coach_preferences_and_body() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["coach", "show", "--json"]).json();
    assert_eq!(json["exists"], true);
    assert_eq!(json["coach"]["content"], "# Coach\n\nFocus on bench.\n");
    assert_eq!(json["preferences"], serde_json::Value::Null);
    assert_eq!(json["body"]["path"], "body.md");
    let text = run(&vault.root, &["coach", "show"]).stdout;
    assert!(text.contains("==> coach.md <==\n# Coach"));
    assert!(text.contains("==> body.md <==\nweight: 80kg"));

    let empty = TempVault::empty();
    let out = run(&empty.root, &["coach", "show", "--json"]);
    assert_eq!(out.code, 0);
    assert_eq!(out.json()["exists"], false);
}

#[test]
fn stdin_is_ignored_outside_mcp() {
    let vault = TempVault::sample();
    let out = bin()
        .args(["exercises", "--vault"])
        .arg(&vault.root)
        .stdin(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
}

// ------------------------------------------------------------- exercises add/rm

#[test]
fn exercises_add_update_and_remove_round_trip() {
    let vault = TempVault::sample();

    // Add a new custom exercise.
    let out = run(
        &vault.root,
        &[
            "exercises",
            "add",
            "--name",
            "Bulgarian Split Squat",
            "--force",
            "--type",
            "compound",
            "--primary",
            "quads,glutes",
            "--secondary",
            "hamstrings,core",
            "--equipment",
            "dumbbell,bench",
            "--json",
        ],
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    let added = out.json();
    assert_eq!(added["written"], true);
    assert_eq!(added["updated"], false);
    assert_eq!(added["exercise"]["id"], "bulgarian-split-squat");
    assert_eq!(added["exercise"]["name"], "Bulgarian Split Squat");
    assert_eq!(added["exercise"]["type"], "compound");
    assert_eq!(
        added["exercise"]["primaryMuscles"],
        json!(["quads", "glutes"])
    );
    assert_eq!(
        added["exercise"]["secondaryMuscles"],
        json!(["hamstrings", "core"])
    );
    assert_eq!(added["exercise"]["equipment"], json!(["dumbbell", "bench"]));
    assert_eq!(added["exercise"]["custom"], true);
    assert!(
        !root_entries(&vault)
            .iter()
            .any(|name| name.ends_with(".tmp"))
    );

    // Duplicate against exercises.json (case + whitespace insensitive) is rejected without --update.
    let dup = run(
        &vault.root,
        &[
            "exercises",
            "add",
            "--name",
            "  bulgarian   split squat ",
            "--type",
            "compound",
            "--primary",
            "quads",
        ],
    );
    assert_eq!(dup.code, 1);
    assert!(
        dup.stderr.contains("Bulgarian Split Squat"),
        "{}",
        dup.stderr
    );

    // Duplicate against workout history is also rejected without --update.
    let dup_hist = run(
        &vault.root,
        &[
            "exercises",
            "add",
            "--name",
            "bench press",
            "--type",
            "compound",
            "--primary",
            "chest",
        ],
    );
    assert_eq!(dup_hist.code, 1);
    assert!(
        dup_hist.stderr.contains("Bench Press"),
        "{}",
        dup_hist.stderr
    );

    // --update merges into existing entry and preserves unknown keys (like `aliases`).
    let upd = run(
        &vault.root,
        &[
            "exercises",
            "add",
            "--name",
            "Lat Pulldown",
            "--type",
            "compound",
            "--primary",
            "lats,back",
            "--secondary",
            "biceps",
            "--equipment",
            "cable",
            "--update",
            "--force",
            "--json",
        ],
    );
    assert_eq!(upd.code, 0, "{}", upd.stderr);
    let upd_json = upd.json();
    assert_eq!(upd_json["updated"], true);
    assert_eq!(upd_json["exercise"]["aliases"], json!(["Pulldown"]));
    assert_eq!(
        upd_json["exercise"]["primaryMuscles"],
        json!(["lats", "back"])
    );

    // Validation passes on the updated exercises.json.
    let val = run(&vault.root, &["validate", "--json"]);
    assert_eq!(val.code, 0, "{}", val.stdout);

    // Remove by id keeps other entries and their unknown keys intact.
    let rm_by_id = run(
        &vault.root,
        &[
            "exercises",
            "rm",
            "--name",
            "bulgarian-split-squat",
            "--json",
        ],
    );
    assert_eq!(rm_by_id.code, 0, "{}", rm_by_id.stderr);
    assert_eq!(rm_by_id.json()["removed"], true);
    let raw: serde_json::Value = serde_json::from_str(&vault.read("exercises.json")).unwrap();
    let arr = raw.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["name"], "Lat Pulldown");
    assert_eq!(arr[0]["aliases"], json!(["Pulldown"]));

    // Remove by name (case-insensitive).
    let rm_by_name = run(
        &vault.root,
        &["exercises", "rm", "--name", "lat pulldown", "--json"],
    );
    assert_eq!(rm_by_name.code, 0);
    assert_eq!(rm_by_name.json()["removed"], true);

    // Removing again is idempotent.
    let rm_again = run(
        &vault.root,
        &["exercises", "rm", "--name", "lat pulldown", "--json"],
    );
    assert_eq!(rm_again.code, 0);
    assert_eq!(rm_again.json()["removed"], false);
}

#[test]
fn exercises_add_guards_standard_and_custom_aliases_and_keeps_metadata() {
    let vault = TempVault::empty();
    let add = |name: &str, extra: &[&str]| {
        let mut args = vec![
            "exercises",
            "add",
            "--name",
            name,
            "--type",
            "compound",
            "--primary",
            "chest",
            "--json",
        ];
        args.extend_from_slice(extra);
        run(&vault.root, &args)
    };

    for alias in ["卧推", " DB-BENCH "] {
        let blocked = add(alias, &["--update"]);
        assert_eq!(blocked.code, 1);
        let expected = if alias == "卧推" {
            "Bench Press"
        } else {
            "Dumbbell Bench Press"
        };
        assert_eq!(blocked.json()["matched"], expected);
    }
    assert!(!vault.path("exercises.json").exists());

    let added = add(
        "卧推",
        &[
            "--force",
            "--instructions",
            "Brace.",
            "--instructions",
            "Press.",
            "--base-exercise",
            "Bench Press",
        ],
    );
    assert_eq!(added.code, 0, "{}", added.stdout);
    assert_eq!(
        added.json()["exercise"]["instructions"],
        json!(["Brace.", "Press."])
    );
    assert_eq!(added.json()["exercise"]["baseExercise"], "Bench Press");

    let updated = add("卧推", &["--force", "--update"]);
    assert_eq!(updated.code, 0, "{}", updated.stdout);
    assert_eq!(updated.json()["exercise"]["baseExercise"], "Bench Press");

    vault.write(
        "exercises.json",
        r#"[{"name":"Custom Bench","aliases":["Custom B.P."],"unrecognized":true}]"#,
    );
    let blocked = add("custom bp", &["--update"]);
    assert_eq!(blocked.code, 1);
    assert_eq!(blocked.json()["matched"], "Custom Bench");
    let updated = add("Custom Bench", &["--update"]);
    assert_eq!(updated.code, 0, "{}", updated.stdout);
    assert_eq!(updated.json()["exercise"]["unrecognized"], true);
}

#[test]
fn validate_warns_about_unregistered_plan_exercises() {
    let vault = TempVault::empty();
    vault.write(
        "exercises.json",
        r#"[{"name":"Custom Bench","aliases":["Custom B.P."]}]"#,
    );
    vault.write(
        "next.md",
        "# Next\n\n## Exercises\n- 卧推\n- Custom BP\n- Unregistered Lift\n",
    );
    vault.write(
        "programs/push.md",
        "# Push\n\n## Exercises\n- DB Bench\n- Another Unregistered Lift\n",
    );
    let out = run(&vault.root, &["validate", "--json"]);
    assert_eq!(out.code, 0, "{}", out.stdout);
    let json = out.json();
    assert_eq!(json["warning_count"], 2);
    for (path, name) in [
        ("next.md", "Unregistered Lift"),
        ("programs/push.md", "Another Unregistered Lift"),
    ] {
        let report = json["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| file["path"] == path)
            .unwrap();
        let warning = report["warnings"][0]["message"].as_str().unwrap();
        assert!(
            warning.contains(name) && warning.contains("syntax exercises add"),
            "{warning}"
        );
    }
}

#[test]
fn exercises_add_validates_inputs() {
    let vault = TempVault::empty();
    for args in [
        &[
            "exercises",
            "add",
            "--type",
            "compound",
            "--primary",
            "chest",
        ][..],
        &["exercises", "add", "--name", "Fly", "--primary", "chest"],
        &["exercises", "add", "--name", "Fly", "--type", "isolation"],
        &[
            "exercises",
            "add",
            "--name",
            "Fly",
            "--type",
            "bogus",
            "--primary",
            "chest",
        ],
        &[
            "exercises",
            "add",
            "--name",
            "Fly",
            "--type",
            "isolation",
            "--primary",
            " , ",
        ],
        &[
            "exercises",
            "add",
            "--name",
            "!!!",
            "--type",
            "isolation",
            "--primary",
            "chest",
        ],
    ] {
        let out = run(&vault.root, args);
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
    }
    assert!(!vault.exists("exercises.json"));
}

#[test]
fn validate_checks_exercises_json_errors() {
    let vault = TempVault::empty();
    vault.write("exercises.json", "{not valid json");
    let out = run(&vault.root, &["validate", "--json"]);
    assert_eq!(out.code, 1);
    let json = out.json();
    assert_eq!(json["ok"], false);
    assert_eq!(json["files"][0]["kind"], "exercises");
    let list = run(&vault.root, &["exercises", "--json"]);
    assert_eq!(list.code, 1);
    assert!(
        list.json()["error"]
            .as_str()
            .unwrap()
            .contains("not valid JSON")
    );

    vault.write(
        "exercises.json",
        r#"[{"name":"","primaryMuscles":["chest"]},{"name":"Row","primaryMuscles":[1]}]"#,
    );
    let out = run(&vault.root, &["validate", "--json"]);
    assert_eq!(out.code, 1);
    let errors = out.json()["files"][0]["errors"].as_array().unwrap().clone();
    assert_eq!(errors.len(), 2);
}

#[test]
fn legacy_catalog_entries_with_empty_muscles_are_read_and_preserved() {
    let vault = TempVault::empty();
    let source = json!([
        {
            "id": "erg-row",
            "name": "Erg Row",
            "type": "compound",
            "primaryMuscles": [],
            "secondaryMuscles": [],
            "equipment": [],
            "custom": true,
            "variants": ["Wide Grip Row"],
        },
        {"name": "Legacy Squat", "aliases": ["Old Squat"]},
    ]);
    vault.write("exercises.json", &source.to_string());

    let validation = run(&vault.root, &["validate", "--json"]);
    assert_eq!(validation.code, 0, "{}", validation.stdout);
    let listed = run(&vault.root, &["exercises", "--json"]).json();
    assert_eq!(listed["count"], 2);
    assert_eq!(listed["exercises"][0]["id"], "erg-row");
    assert_eq!(listed["exercises"][0]["primary_muscles"], json!([]));
    assert_eq!(listed["exercises"][0]["variants"], json!(["Wide Grip Row"]));

    let updated = run(
        &vault.root,
        &[
            "exercises",
            "add",
            "--name",
            "Erg Row",
            "--type",
            "cardio",
            "--primary",
            "back",
            "--update",
            "--json",
        ],
    );
    assert_eq!(updated.code, 0, "{}", updated.stdout);
    let written: serde_json::Value = serde_json::from_str(&vault.read("exercises.json")).unwrap();
    assert_eq!(written[0]["variants"], source[0]["variants"]);
    assert_eq!(written[1], source[1]);
}

// ------------------------------------------------------------- routine

#[test]
fn routine_remove_prefers_exact_slug_and_rejects_ambiguous_titles() {
    let vault = TempVault::empty();
    vault.write("programs/a.md", "# Pull Day\n\n## Exercises\n- Row\n");
    vault.write("programs/b.md", "# Pull Day\n\n## Exercises\n- Curl\n");
    vault.write(
        "programs/pull-day.md",
        "# Pull Day\n\n## Exercises\n- Pull-up\n",
    );

    let ambiguous = run(&vault.root, &["routine", "rm", "Pull Day", "--json"]);
    assert_eq!(ambiguous.code, 2);
    assert!(
        ambiguous.json()["error"]
            .as_str()
            .unwrap()
            .contains("exact slug")
    );
    assert!(vault.exists("programs/pull-day.md"));

    let removed = run(&vault.root, &["routine", "rm", "pull-day", "--json"]);
    assert_eq!(removed.code, 0, "{}", removed.stdout);
    assert_eq!(removed.json()["slug"], "pull-day");
    assert!(!vault.exists("programs/pull-day.md"));
    assert!(vault.exists("programs/a.md"));
    assert!(vault.exists("programs/b.md"));
}

#[test]
fn routine_list_show_set_and_rm() {
    let vault = TempVault::sample();

    // List existing sample routine.
    let listed = run(&vault.root, &["routine", "list", "--json"]).json();
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["routines"][0]["slug"], "push");
    assert_eq!(listed["routines"][0]["title"], "Push Program");
    assert_eq!(
        listed["routines"][0]["exercises"],
        json!(["BENCH PRESS", "Dips"])
    );
    assert_eq!(
        listed["routines"][0]["targets"],
        json!([{ "muscle": "chest", "percent": 100 }])
    );

    // Create a new routine with targets, normalization, and a new exercise warning.
    let created = run(
        &vault.root,
        &[
            "routine",
            "set",
            "--title",
            "Upper Body (A)",
            "--exercise",
            "bench press",
            "--exercise",
            "pulldown",
            "--exercise",
            "Face Pull",
            "--target",
            "chest:60",
            "--target",
            "back:40",
            "--json",
        ],
    );
    assert_eq!(created.code, 0, "{}", created.stderr);
    let cj = created.json();
    assert_eq!(cj["slug"], "upper-body-a");
    assert_eq!(cj["path"], "programs/upper-body-a.md");
    assert_eq!(
        cj["exercises"],
        json!(["Bench Press", "Lat Pulldown", "Face Pull"])
    );
    assert_eq!(cj["new_exercises"], json!(["Face Pull"]));
    assert_eq!(cj["warnings"].as_array().unwrap().len(), 1);
    let expected_md = "# Upper Body (A)\n\n## Exercises\n- Bench Press\n- Lat Pulldown\n- Face Pull\n\n## Targets\n- chest: 60\n- back: 40\n";
    assert_eq!(vault.read("programs/upper-body-a.md"), expected_md);

    // Vault validates cleanly after writing the routine.
    let val = run(&vault.root, &["validate", "--json"]);
    assert_eq!(val.code, 0, "{}", val.stdout);

    // Show by slug and by title.
    let shown_slug = run(&vault.root, &["routine", "show", "upper-body-a", "--json"]).json();
    assert_eq!(shown_slug["title"], "Upper Body (A)");
    assert_eq!(shown_slug["markdown"], expected_md);
    let shown_title = run(
        &vault.root,
        &["routine", "show", "Upper Body (A)", "--json"],
    )
    .json();
    assert_eq!(shown_title["slug"], "upper-body-a");

    // Routine without targets matches RoutineFile.swift format exactly.
    let simple = run(
        &vault.root,
        &[
            "routine",
            "set",
            "--title",
            "Quick Legs",
            "--exercise",
            "Back Squat",
        ],
    );
    assert_eq!(simple.code, 0, "{}", simple.stderr);
    assert_eq!(
        vault.read("programs/quick-legs.md"),
        "# Quick Legs\n\n## Exercises\n- Back Squat\n"
    );

    // Remove by title and verify idempotency.
    let rm = run(&vault.root, &["routine", "rm", "Upper Body (A)", "--json"]);
    assert_eq!(rm.code, 0, "{}", rm.stderr);
    assert_eq!(rm.json()["removed"], true);
    assert!(!vault.exists("programs/upper-body-a.md"));

    let rm_again = run(&vault.root, &["routine", "rm", "upper-body-a", "--json"]);
    assert_eq!(rm_again.code, 0);
    assert_eq!(rm_again.json()["removed"], false);

    // Show missing routine returns error.
    let missing = run(&vault.root, &["routine", "show", "nope"]);
    assert_eq!(missing.code, 1);
}

// ------------------------------------------------------------- goals and schedule

#[test]
fn goal_list_show_set_and_rm() {
    let vault = TempVault::sample();
    let empty = run(&vault.root, &["goal", "list", "--json"]);
    assert_eq!(empty.code, 0, "{}", empty.stderr);
    assert_eq!(empty.json()["count"], 0);
    assert!(!vault.exists("goals.md"));

    let created = run(
        &vault.root,
        &[
            "goal",
            "set",
            "--title",
            "Half Marathon Sub 1:15",
            "--target-date",
            "2027-03-15",
            "--target",
            "Sub 1:15:00",
            "--current",
            "1:22:00",
            "--note",
            "Build mileage.\nLong run on Sundays.",
            "--json",
        ],
    );
    assert_eq!(created.code, 0, "{}", created.stdout);
    assert_eq!(created.json()["id"], "half-marathon-sub-1-15");
    let chinese = run(
        &vault.root,
        &["goal", "set", "--title", "卧推 100kg", "--status", "paused"],
    );
    assert_eq!(chinese.code, 0, "{}", chinese.stderr);

    // Partial update: only `current` changes, other fields stay.
    let updated = run(
        &vault.root,
        &[
            "goal",
            "set",
            "--title",
            "Half Marathon Sub 1:15",
            "--current",
            "1:20:00",
            "--json",
        ],
    )
    .json();
    assert_eq!(updated["created"], false);
    assert_eq!(updated["target"], "Sub 1:15:00");
    assert_eq!(
        vault.read("goals.md"),
        "# Goals\n\n## Half Marathon Sub 1:15\nid: half-marathon-sub-1-15\nstatus: active\ntarget_date: 2027-03-15\ntarget: Sub 1:15:00\ncurrent: 1:20:00\n\nBuild mileage.\nLong run on Sundays.\n\n## 卧推 100kg\nid: 卧推-100kg\nstatus: paused\n"
    );

    let paused = run(
        &vault.root,
        &["goal", "list", "--status", "paused", "--json"],
    )
    .json();
    assert_eq!(paused["count"], 1);
    assert_eq!(paused["goals"][0]["id"], "卧推-100kg");
    let shown = run(&vault.root, &["goal", "show", "卧推 100KG", "--json"]).json();
    assert_eq!(shown["title"], "卧推 100kg");

    // Clearing a field with an empty value.
    let cleared = run(
        &vault.root,
        &[
            "goal",
            "set",
            "--title",
            "Half Marathon Sub 1:15",
            "--note",
            "",
            "--json",
        ],
    )
    .json();
    assert_eq!(cleared["note"], serde_json::Value::Null);

    for args in [
        &["goal", "set", "--title", "x", "--status", "done"][..],
        &["goal", "set", "--title", "x", "--target-date", "2026-02-30"],
        &["goal", "set", "--title", "x", "--id", "Not A Slug"],
        &["goal", "set", "--title", "!!!"],
        &["goal", "set", "--title", "x", "--note", "## heading"],
        &["goal", "set"],
        &["goal", "show"],
        &["goal", "frob"],
        &["goal"],
        &["goal", "list", "--routine", "x"],
    ] {
        let out = run(&vault.root, args);
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
    }
    assert_eq!(run(&vault.root, &["goal", "show", "nope"]).code, 1);

    let validated = run(&vault.root, &["validate", "--strict", "--json"]);
    assert_eq!(validated.code, 0, "{}", validated.stdout);

    let rm = run(&vault.root, &["goal", "rm", "卧推-100kg", "--json"]).json();
    assert_eq!(rm["removed"], true);
    let rm = run(&vault.root, &["goal", "rm", "卧推-100kg", "--json"]).json();
    assert_eq!(rm["removed"], false);
}

#[test]
fn schedule_list_show_set_and_rm() {
    let vault = TempVault::sample();
    let empty = run(&vault.root, &["schedule", "list", "--json"]).json();
    assert_eq!(empty["count"], 0);
    assert!(!vault.exists("schedule.md"));

    run(&vault.root, &["goal", "set", "--title", "Bench 100kg"]);
    let created = run(
        &vault.root,
        &[
            "schedule",
            "set",
            "--date",
            "2026-12-03",
            "--title",
            "Push",
            "--routine",
            "Push Program",
            "--goal",
            "bench-100kg",
            "--note",
            "go heavy",
            "--exercise",
            "bench press | 5x5 @ 85kg",
            "--exercise",
            "Sled Zig Zag",
            "--json",
        ],
    );
    assert_eq!(created.code, 0, "{}", created.stdout);
    let cj = created.json();
    assert_eq!(cj["exercises"][0]["name"], "Bench Press");
    assert_eq!(cj["new_exercises"], json!(["Sled Zig Zag"]));
    assert_eq!(cj["warnings"].as_array().unwrap().len(), 1, "{cj}");

    let other = run(
        &vault.root,
        &[
            "schedule",
            "set",
            "--date",
            "2026-12-01",
            "--title",
            "长距离慢跑",
            "--goal",
            "missing",
            "--routine",
            "nope",
            "--json",
        ],
    )
    .json();
    let warnings = other["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "{other}");
    assert_eq!(
        vault.read("schedule.md"),
        "# Schedule\n\n## 2026-12-01 长距离慢跑\nroutine: nope\ngoal: missing\nstatus: planned\n\n## 2026-12-03 Push\nroutine: Push Program\ngoal: bench-100kg\nstatus: planned\nnote: go heavy\n\n- Bench Press | 5x5 @ 85kg\n- Sled Zig Zag\n"
    );

    // Range and status filters; SYNTAX_TODAY is 2026-11-30.
    let listed = run(&vault.root, &["schedule", "list", "--json"]).json();
    assert_eq!(listed["count"], 2);
    assert_eq!(listed["today"], "2026-11-30");
    assert_eq!(listed["next_planned"]["date"], "2026-12-01");
    let ranged = run(
        &vault.root,
        &[
            "schedule",
            "list",
            "--from",
            "2026-12-02",
            "--to",
            "2026-12-31",
            "--json",
        ],
    )
    .json();
    assert_eq!(ranged["count"], 1);
    assert_eq!(ranged["entries"][0]["title"], "Push");

    let done = run(
        &vault.root,
        &[
            "schedule",
            "set",
            "--date",
            "2026-12-01",
            "--title",
            "长距离慢跑",
            "--status",
            "completed",
            "--goal",
            "",
            "--routine",
            "",
        ],
    );
    assert_eq!(done.code, 0, "{}", done.stderr);
    let listed = run(
        &vault.root,
        &["schedule", "list", "--status", "planned", "--json"],
    )
    .json();
    assert_eq!(listed["count"], 1);
    assert_eq!(listed["next_planned"]["date"], "2026-12-03");

    let shown = run(&vault.root, &["schedule", "show", "2026-12-03", "--json"]).json();
    assert_eq!(shown["routine"], "Push Program");
    assert_eq!(shown["exercises"].as_array().unwrap().len(), 2);
    let text = run(&vault.root, &["schedule", "show", "2026-12-03"]).stdout;
    assert!(
        text.starts_with("2026-12-03 Push\nstatus: planned\n"),
        "{text}"
    );

    // Validate: unknown exercise is a warning; clean otherwise.
    let validated = run(&vault.root, &["validate", "--json"]).json();
    assert_eq!(validated["ok"], true);
    let schedule = validated["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["kind"] == "schedule")
        .unwrap()
        .clone();
    assert_eq!(schedule["path"], "schedule.md");
    assert_eq!(
        schedule["warnings"].as_array().unwrap().len(),
        1,
        "{schedule}"
    );

    for args in [
        &["schedule", "set", "--date", "2026-02-30", "--title", "x"][..],
        &["schedule", "set", "--date", "2026-12-05"],
        &["schedule", "set", "--title", "x"],
        &[
            "schedule",
            "set",
            "--date",
            "2026-12-05",
            "--title",
            "x",
            "--status",
            "done",
        ],
        &[
            "schedule",
            "set",
            "--date",
            "2026-12-05",
            "--title",
            "x",
            "--exercise",
            "| 5x5",
        ],
        &[
            "schedule",
            "list",
            "--from",
            "2026-12-05",
            "--to",
            "2026-12-01",
        ],
        &["schedule", "list", "--from", "tomorrow"],
        &["schedule", "show", "12/03"],
        &["schedule", "show"],
        &["schedule", "frob"],
        &["schedule"],
    ] {
        let out = run(&vault.root, args);
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
    }
    assert_eq!(
        run(&vault.root, &["schedule", "show", "2026-12-09"]).code,
        1
    );

    let rm = run(&vault.root, &["schedule", "rm", "2026-12-01", "--json"]).json();
    assert_eq!(rm["removed"], true);
    let rm = run(&vault.root, &["schedule", "rm", "2026-12-01", "--json"]).json();
    assert_eq!(rm["removed"], false);
}

#[test]
fn hand_edited_goals_and_schedule_are_validated_and_protected() {
    let vault = TempVault::sample();
    vault.write(
        "schedule.md",
        "# Schedule\n\n## 2026-12-01 A\nstatus: maybe\n\n## 2026-12-01 B\n",
    );
    vault.write("goals.md", "# Goals\n\n## A\nid: Bad Id\n");
    vault.write("notes/goals.md", "not a goals file\n");
    let validated = run(&vault.root, &["validate", "--json"]);
    assert_eq!(validated.code, 1);
    let json = validated.json();
    let kinds: Vec<_> = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["kind"] == "goals" || f["kind"] == "schedule")
        .map(|f| {
            (
                f["path"].as_str().unwrap().to_string(),
                f["errors"].as_array().unwrap().len(),
            )
        })
        .collect();
    assert_eq!(
        kinds,
        [("goals.md".to_string(), 1), ("schedule.md".to_string(), 2)]
    );

    // A file with errors is never rewritten.
    let before = vault.read("schedule.md");
    let out = run(
        &vault.root,
        &["schedule", "set", "--date", "2026-12-05", "--title", "x"],
    );
    assert_eq!(out.code, 1);
    assert!(
        out.stderr.contains("schedule.md has 2 error(s)"),
        "{}",
        out.stderr
    );
    assert_eq!(vault.read("schedule.md"), before);
    let out = run(&vault.root, &["goal", "set", "--title", "B"]);
    assert_eq!(out.code, 1);

    // Reads still work and report the problems.
    let listed = run(&vault.root, &["schedule", "list", "--json"]).json();
    assert_eq!(listed["errors"].as_array().unwrap().len(), 2);

    // next.md is untouched by schedule commands.
    assert!(!vault.exists("next.md"));
}
