#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const TODAY: &str = "2026-11-30";

pub const PUSH_A: &str = "# 2026-11-20 Push A\n\n## Bench Press\n- 40kg × 10 *warmup*\n- 80kg × 5\n- 85kg × 3 @RPE9\n\n## Pull-ups\n- BW × 10\n";
pub const PUSH_B: &str =
    "# 2026-11-27 Push B\n\n## bench press\n- 80kg × 8\n\n## Overhead Press\n- 135lbs × 5\n";
pub const OLD: &str = "# 2026-10-01 Old\n\n## Bench Press\n- 85kg × 3\n";
pub const PROGRAM: &str =
    "# Push Program\n\n## Targets\n- chest: 100\n\n## Exercises\n- BENCH PRESS | 3x5\n- Dips\n";

pub struct TempVault {
    pub root: PathBuf,
}

impl TempVault {
    pub fn empty() -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "syntax-cli-test-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    /// Three workouts, one program, a custom alias, coach.md and body.md.
    pub fn sample() -> Self {
        let vault = Self::empty();
        vault.write("workouts/2026-11-20_090000.workout.md", PUSH_A);
        vault.write("workouts/2026-11-27_090000.workout.md", PUSH_B);
        vault.write("workouts/old/2026-10-01_090000.workout.md", OLD);
        vault.write("programs/push.md", PROGRAM);
        vault.write(
            "exercises.json",
            r#"[{"id":"x","name":"Lat Pulldown","type":"compound","primaryMuscles":["lats"],"secondaryMuscles":["biceps"],"equipment":["cable"],"aliases":["Pulldown"],"custom":true}]"#,
        );
        vault.write("coach.md", "# Coach\n\nFocus on bench.\n");
        vault.write("body.md", "weight: 80kg\n");
        vault
    }

    pub fn write(&self, rel: &str, contents: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    pub fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.root.join(rel)).unwrap()
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.root.join(rel).exists()
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn root_entries(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.root)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for TempVault {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn bin() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_syntax"));
    command
        .env_remove("SYNTAX_VAULT")
        .env("SYNTAX_TODAY", TODAY);
    command
}

pub struct Run {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|err| panic!("stdout is not JSON ({err}):\n{}", self.stdout))
    }
}

fn finish(output: Output) -> Run {
    Run {
        code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8(output.stderr).unwrap(),
    }
}

/// Runs `syntax <args> --vault <vault>`.
pub fn run(vault: &Path, args: &[&str]) -> Run {
    finish(
        bin()
            .args(args)
            .arg("--vault")
            .arg(vault)
            .stdin(Stdio::null())
            .output()
            .unwrap(),
    )
}

pub fn run_plain(args: &[&str]) -> Run {
    finish(bin().args(args).stdin(Stdio::null()).output().unwrap())
}

pub fn fixture_vault() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../markdown/tests/fixtures/syn-n03/syntax-app/fixtures/vault")
}
