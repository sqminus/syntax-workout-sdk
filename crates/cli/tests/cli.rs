mod common;

use std::process::Stdio;

use common::*;
use serde_json::json;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.006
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
        assert!(out.stderr.starts_with("syntax: "), "{args:?}: {}", out.stderr);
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
    let expected = 400.0 + 255.0 + 640.0 + 135.0 * 0.453_592_37 * 5.0 + 255.0;
    assert!(close(json["total_volume_kg"].as_f64().unwrap(), expected));
    assert_eq!(json["last_workout_date"], "2026-11-27");
    assert_eq!(json["exercise_count"], 3);
    assert_eq!(json["next_exists"], false);
    assert_eq!(json["coach_exists"], true);
    assert_eq!(json["days"], serde_json::Value::Null);

    let text = run(&vault.root, &["summary"]);
    assert!(text.stdout.contains("workouts:     3"), "{}", text.stdout);
    assert!(text.stdout.contains("volume:       1856.17 kg"), "{}", text.stdout);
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
    assert_eq!(json["workouts"][0]["exercises"], json!(["bench press", "Overhead Press"]));
    assert_eq!(json["workouts"][2]["path"], "workouts/old/2026-10-01_090000.workout.md");

    let json = run(&vault.root, &["history", "--limit", "1", "--json"]).json();
    assert_eq!(json["workouts"].as_array().unwrap().len(), 1);

    let text = run(&vault.root, &["history"]).stdout;
    assert!(text.starts_with("2026-11-27  Push B"), "{text}");
}

#[test]
fn history_for_exercise_is_case_insensitive_with_epley() {
    let vault = TempVault::sample();
    let out = run(&vault.root, &["history", "--exercise", "BENCH   press", "--json"]);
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

    let json = run(&vault.root, &["history", "--exercise", "bench press", "--limit", "2", "--json"]).json();
    assert_eq!(json["sessions"].as_array().unwrap().len(), 2);

    let json = run(&vault.root, &["history", "--exercise", "pull-ups", "--json"]).json();
    assert_eq!(json["sessions"][0]["sets"][0]["bodyweight"], true);
    assert_eq!(json["sessions"][0]["sets"][0]["e1rm_kg"], serde_json::Value::Null);

    let text = run(&vault.root, &["history", "--exercise", "bench press"]).stdout;
    assert!(text.contains("e1RM 101.33 kg"), "{text}");
}

#[test]
fn history_unknown_exercise_suggests_names() {
    let vault = TempVault::sample();
    let out = run(&vault.root, &["history", "--exercise", "Incline Bench"]);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("did you mean: Bench Press"), "{}", out.stderr);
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
    let names: Vec<_> = records.iter().map(|r| r["exercise"].as_str().unwrap()).collect();
    assert_eq!(names, ["Bench Press", "Overhead Press", "Pull-ups"]);

    let bench = &records[0];
    // 85 × 3 appears on 2026-10-01 and 2026-11-20; the first date wins.
    assert_eq!(bench["best_weight"]["weight_kg"].as_f64(), Some(85.0));
    assert_eq!(bench["best_weight"]["reps"], 3);
    assert_eq!(bench["best_weight"]["date"], "2026-10-01");
    assert!(close(bench["best_e1rm"]["e1rm_kg"].as_f64().unwrap(), 101.33));
    assert_eq!(bench["best_e1rm"]["date"], "2026-11-27");
    assert_eq!(bench["best_volume_set"]["volume_kg"].as_f64(), Some(640.0));
    assert_eq!(bench["best_volume_set"]["date"], "2026-11-27");

    let ohp = &records[1];
    assert!(close(ohp["best_weight"]["weight_kg"].as_f64().unwrap(), 61.23));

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
    vault.write("workouts/b.workout.md", "# 2026-11-02 B\n\n## Deadlift\n- 150kg × 3\n");
    let json = run(&vault.root, &["pr", "--exercise", "SQUAT", "--json"]).json();
    let records = json["records"].as_array().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["best_weight"]["weight_kg"].as_f64(), Some(100.0));
    let text = run(&vault.root, &["pr", "--exercise", "squat"]).stdout;
    assert!(text.contains("best weight: 100 kg × 5  (2026-11-01)"), "{text}");
}

// ------------------------------------------------------------- exercises

#[test]
fn exercises_are_deduplicated_with_counts() {
    let vault = TempVault::sample();
    let json = run(&vault.root, &["exercises", "--json"]).json();
    assert_eq!(json["count"], 4);
    let list = json["exercises"].as_array().unwrap();
    let names: Vec<_> = list.iter().map(|e| e["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Bench Press", "Dips", "Overhead Press", "Pull-ups"]);
    assert_eq!(list[0]["sessions"], 3);
    assert_eq!(list[0]["last_performed"], "2026-11-27");
    assert_eq!(list[0]["programs"], json!(["programs/push.md"]));
    assert_eq!(list[1]["sessions"], 0);
    assert_eq!(list[1]["last_performed"], serde_json::Value::Null);

    let text = run(&vault.root, &["exercises"]).stdout;
    assert!(text.contains("Bench Press"));
    assert!(!text.contains("bench press"));
}

#[test]
fn exercises_follow_custom_aliases() {
    let vault = TempVault::sample();
    vault.write("workouts/c.workout.md", "# 2026-11-28 Pull\n\n## pulldown\n- 50kg × 10\n");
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
    assert_eq!(json["file_count"], 5);
    let kinds: Vec<_> = json["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| (f["path"].as_str().unwrap().to_string(), f["kind"].as_str().unwrap().to_string()))
        .collect();
    assert!(kinds.contains(&("next.md".into(), "next".into())));
    assert!(kinds.contains(&("programs/push.md".into(), "program".into())));
    assert!(kinds.contains(&("workouts/old/2026-10-01_090000.workout.md".into(), "workout".into())));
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
        ["next.md", "programs/broken.md", "workouts/bad.workout.md", "workouts/empty.workout.md"]
    );
    let next = json["files"].as_array().unwrap().iter().find(|f| f["path"] == "next.md").unwrap();
    let messages: Vec<_> = next["errors"].as_array().unwrap().iter().map(|e| e["message"].as_str().unwrap()).collect();
    assert!(messages.iter().any(|m| m.contains("scheduled")), "{messages:?}");
    assert!(messages.iter().any(|m| m.contains("no exercise items")), "{messages:?}");
    assert_eq!(next["errors"][0]["line"], 2);

    let text = run(&vault.root, &["validate"]);
    assert_eq!(text.code, 1);
    assert!(text.stdout.contains("workouts/bad.workout.md: error: missing"), "{}", text.stdout);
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
            "next", "set", "--title", "Push C", "--note", "keep RPE ≤ 8", "--scheduled", "2026-12-01",
            "--exercise", "bench press | 5x5 @ 82.5kg",
            "--exercise", "  overhead   PRESS ",
            "--exercise", "dips",
            "--exercise", "pulldown | 3x10",
            "--exercise", "Cable Fly",
            "--exercise", "cable fly | 2x15",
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
    assert_eq!(json["exercises"][0], json!({ "name": "Bench Press", "target": "5x5 @ 82.5kg" }));
    // No temp file is left next to next.md.
    assert!(!vault.root_entries().iter().any(|name| name.ends_with(".tmp")));

    let text = run(&vault.root, &["next", "set", "--title", "X", "--exercise", "Zercher Squat"]);
    assert_eq!(text.code, 0);
    assert!(text.stderr.is_empty());
    assert!(text.stdout.contains("warning: new exercise not found in vault history: Zercher Squat"));
}

#[test]
fn next_set_without_metadata_and_overwrite() {
    let vault = TempVault::sample();
    vault.write("next.md", "# Old plan\n\n## Exercises\n- Squat\n");
    let out = run(&vault.root, &["next", "set", "--title", "Pull", "--exercise", "PULL-UPS"]);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(vault.read("next.md"), "# Pull\n\n## Exercises\n- Pull-ups\n");
    let validated = run(&vault.root, &["validate", vault.path("next.md").to_str().unwrap()]);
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
        &["next", "set", "--title", "T", "--scheduled", "2026-13-01", "--exercise", "Squat"],
        &["next", "set", "--title", "T", "--scheduled", "tomorrow", "--exercise", "Squat"],
        &["next", "set", "--title", "T", "--exercise", " | 5x5"],
        &["next", "set", "--title", "T", "--exercise", "a | b | c"],
        &["next", "set", "--title", "T", "--days", "3", "--exercise", "Squat"],
    ] {
        let out = run(&vault.root, args);
        assert_eq!(out.code, 2, "{args:?}: {}", out.stderr);
        assert_eq!(vault.read("next.md"), original, "{args:?}");
    }
    assert_eq!(vault.root_entries().iter().filter(|n| n.contains("next")).count(), 1);
}

#[test]
fn next_set_reports_write_failure() {
    let vault = TempVault::empty();
    // A non-empty directory named next.md makes the final rename fail.
    vault.write("next.md/keep", "x");
    let out = run(&vault.root, &["next", "set", "--title", "T", "--exercise", "Squat"]);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("write"), "{}", out.stderr);
    assert_eq!(vault.read("next.md/keep"), "x");
    assert_eq!(vault.root_entries(), ["next.md"]);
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
        &["next", "set", "--title", "Legs", "--note", "n", "--exercise", "Squat | 5x5"],
    );
    let json = run(&vault.root, &["next", "show", "--json"]).json();
    assert_eq!(json["exists"], true);
    assert_eq!(json["title"], "Legs");
    assert_eq!(json["note"], "n");
    assert_eq!(json["scheduled"], serde_json::Value::Null);
    assert_eq!(json["exercises"], json!([{ "name": "Squat", "target": "5x5" }]));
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
    vault.write("next.md", "# Hand edited\nscheduled: soon\n\n## Exercises\n- Squat\nrandom\n");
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
