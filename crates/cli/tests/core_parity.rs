//! Enforces one source of truth for 1RM (`estimate_1rm`) and lb/kg conversion (`LBS_TO_KG`).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use syntax_workout_core::builder::{WorkoutBuilder, reps, session, weight};
use syntax_workout_core::stats::{LBS_TO_KG, compute_tree_stats, lbs_to_kg};
use syntax_workout_core::{ExecutionMode, WeightUnit};

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

struct ScratchVault(PathBuf);

impl ScratchVault {
    fn new() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "syntax-cli-core-parity-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }

    fn write(&self, rel: &str, contents: &str) {
        let path = self.0.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn run_json(&self, args: &[&str]) -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_syntax"))
            .env_remove("SYNTAX_VAULT")
            .env("SYNTAX_TODAY", "2026-11-30")
            .args(args)
            .arg("--vault")
            .arg(&self.0)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "syntax {args:?} failed (code {:?}):\n{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        serde_json::from_str(&stdout)
            .unwrap_or_else(|e| panic!("syntax {args:?} did not return JSON ({e}):\n{stdout}"))
    }
}

impl Drop for ScratchVault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn cli_and_core_agree_on_1rm_and_lb_kg_table() {
    // Exact international avoirdupois pound definition: 1 lb = 0.45359237 kg.
    assert!((LBS_TO_KG - 0.453_592_37).abs() < 1e-12);
    assert!((lbs_to_kg(1.0) - 0.453_592_37).abs() < 1e-12);

    let cases: &[(&str, f64, WeightUnit, &str, u32)] = &[
        ("Bench Single", 100.0, WeightUnit::Kg, "kg", 1),
        ("Bench Five", 100.0, WeightUnit::Kg, "kg", 5),
        ("Bench Eight", 80.0, WeightUnit::Kg, "kg", 8),
        ("Squat Lbs Single", 135.0, WeightUnit::Lbs, "lbs", 1),
        ("Squat Lbs Five", 135.0, WeightUnit::Lbs, "lbs", 5),
        ("Deadlift Lbs Five", 225.0, WeightUnit::Lbs, "lbs", 5),
        ("Deadlift Lbs Triple", 315.0, WeightUnit::Lbs, "lbs", 3),
    ];

    for (exercise_name, amount, unit, unit_str, rep_count) in cases {
        let exercise_name = *exercise_name;
        let amount = *amount;
        let unit_str = *unit_str;
        let rep_count = *rep_count;
        let workout = WorkoutBuilder::new("parity")
            .root(session("Parity", |s| {
                s.block(ExecutionMode::Sequential, |b| {
                    b.exercise(exercise_name, |e| {
                        e.set(vec![weight(amount, unit.clone()), reps(rep_count)], None);
                    });
                });
            }))
            .build();
        let core_stats = compute_tree_stats(&workout.root);
        let core_ex = &core_stats.exercises[0];
        let core_e1rm = core_ex.estimated_1rm.expect("positive weight and reps");

        let expected_kg = match unit {
            WeightUnit::Kg => amount,
            WeightUnit::Lbs => amount * 0.453_592_37,
            other => unreachable!("unexpected weight unit: {other:?}"),
        };
        assert!(
            (core_stats.total_volume_kg - expected_kg * f64::from(rep_count)).abs() < 1e-9,
            "core volume for {amount}{unit_str} x {rep_count} did not use exact 0.45359237 kg/lb: got {}",
            core_stats.total_volume_kg
        );

        let vault = ScratchVault::new();
        vault.write(
            "workouts/2026-11-27_090000.workout.md",
            &format!(
                "# 2026-11-27 Parity\n\n## {exercise_name}\n- {amount}{unit_str} × {rep_count}\n"
            ),
        );

        let summary = vault.run_json(&["summary", "--json"]);
        let history = vault.run_json(&["history", "--exercise", exercise_name, "--json"]);
        let prs = vault.run_json(&["pr", "--exercise", exercise_name, "--json"]);

        let cli_volume = summary["total_volume_kg"].as_f64().unwrap();
        let cli_set_e1rm = history["sessions"][0]["sets"][0]["e1rm_kg"]
            .as_f64()
            .unwrap();
        let cli_best_e1rm = history["sessions"][0]["best_e1rm_kg"].as_f64().unwrap();
        let cli_pr_e1rm = prs["records"][0]["best_e1rm"]["e1rm_kg"].as_f64().unwrap();

        assert_eq!(
            cli_volume,
            round2(core_stats.total_volume_kg),
            "CLI summary total_volume_kg disagrees with core for {amount}{unit_str} x {rep_count}"
        );
        assert_eq!(
            cli_set_e1rm,
            round2(core_e1rm),
            "CLI history set e1rm_kg disagrees with core for {amount}{unit_str} x {rep_count}"
        );
        assert_eq!(
            cli_best_e1rm,
            round2(core_e1rm),
            "CLI history best_e1rm_kg disagrees with core for {amount}{unit_str} x {rep_count}"
        );
        assert_eq!(
            cli_pr_e1rm,
            round2(core_e1rm),
            "CLI prs best_e1rm.e1rm_kg disagrees with core for {amount}{unit_str} x {rep_count}"
        );
    }

    // Ranking parity: 90kg x 4 (e1RM = 102.0) must beat 100kg x 1 (e1RM = 100.0) in both core and CLI.
    let ranking_workout = WorkoutBuilder::new("rank")
        .root(session("Rank", |s| {
            s.block(ExecutionMode::Sequential, |b| {
                b.exercise("Bench Press", |e| {
                    e.set(vec![weight(100.0, WeightUnit::Kg), reps(1)], None)
                        .set(vec![weight(90.0, WeightUnit::Kg), reps(4)], None);
                });
            });
        }))
        .build();
    let core_best = compute_tree_stats(&ranking_workout.root).exercises[0]
        .estimated_1rm
        .unwrap();

    let vault = ScratchVault::new();
    vault.write(
        "workouts/2026-11-27_090000.workout.md",
        "# 2026-11-27 Rank\n\n## Bench Press\n- 100kg × 1\n- 90kg × 4\n",
    );
    let prs = vault.run_json(&["pr", "--exercise", "Bench Press", "--json"]);
    let cli_best = prs["records"][0]["best_e1rm"]["e1rm_kg"].as_f64().unwrap();
    assert_eq!(round2(core_best), 102.0);
    assert_eq!(cli_best, round2(core_best));
}

fn collect_source_files(dir: &Path, out: &mut Vec<PathBuf>) {
    const SKIP_DIRS: &[&str] = &[
        "target",
        "node_modules",
        ".venv",
        ".git",
        "generated",
        "oracle",
        "fixtures",
    ];
    const EXTS: &[&str] = &["rs", "py", "pyi", "js", "mjs", "ts", "swift", "kt"];

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !SKIP_DIRS.contains(&name) {
                collect_source_files(&path, out);
            }
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTS.contains(&e))
        {
            out.push(path);
        }
    }
}

#[test]
fn no_duplicate_lb_kg_or_1rm_definitions_outside_core() {
    let root = workspace_root();
    let canonical_stats = root.join("crates/core/src/stats.rs");
    let this_test = root.join("crates/cli/tests/core_parity.rs");

    let mut files = Vec::new();
    collect_source_files(&root.join("crates"), &mut files);
    collect_source_files(&root.join("bindings"), &mut files);
    files.sort();

    let forbidden: &[(&str, &str)] = &[
        (
            "0.453592",
            "use syntax_workout_core::stats::lbs_to_kg / LBS_TO_KG",
        ),
        (
            "0.453_592",
            "use syntax_workout_core::stats::lbs_to_kg / LBS_TO_KG",
        ),
        (
            "2.20462",
            "use syntax_workout_core::stats::kg_to_lbs / LBS_TO_KG",
        ),
        (
            "2.204_62",
            "use syntax_workout_core::stats::kg_to_lbs / LBS_TO_KG",
        ),
        (
            "const LBS_TO_KG",
            "import syntax_workout_core::stats::LBS_TO_KG instead of redefining it",
        ),
        (
            "fn epley(",
            "use syntax_workout_core::stats::estimate_1rm instead of redefining Epley",
        ),
        (
            "/ 30.0",
            "use syntax_workout_core::stats::estimate_1rm instead of duplicating Epley",
        ),
    ];

    let mut violations = Vec::new();
    for file in files {
        if file == canonical_stats || file == this_test {
            continue;
        }
        let Ok(content) = fs::read_to_string(&file) else {
            continue;
        };
        let rel = file.strip_prefix(&root).unwrap_or(&file);
        for (idx, line) in content.lines().enumerate() {
            for &(needle, fix) in forbidden {
                if line.contains(needle) {
                    violations.push(format!(
                        "{}:{}: found `{needle}` — {fix}\n    {}",
                        rel.display(),
                        idx + 1,
                        line.trim()
                    ));
                }
            }
        }
    }

    assert!(
        violations.is_empty(),
        "Duplicate lb/kg conversion or 1RM formula found outside crates/core/src/stats.rs:\n{}",
        violations.join("\n")
    );
}
