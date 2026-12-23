//! Subcommands shared by the CLI and the MCP server.
//!
//! Each command returns JSON plus a human-readable rendering. `--json` and
//! MCP `structuredContent` use the same JSON.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::plan::{PlanExercise, collapse_ws, parse_spec};
use crate::vault::{Vault, exercise_key};

/// Successful command output.
#[derive(Debug, Clone)]
pub struct Output {
    /// Machine-readable result, printed by `--json` and returned over MCP.
    pub json: Value,
    /// Human-readable rendering.
    pub text: String,
    /// Process exit code. Validation failures are 1 without being an error.
    pub code: i32,
}

impl Output {
    fn ok(json: Value, text: String) -> Self {
        Self {
            json,
            text,
            code: 0,
        }
    }
}

/// A failed command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandError {
    /// Human-readable message.
    pub message: String,
    /// 1 for runtime failures, 2 for bad input.
    pub code: i32,
    /// Existing exercise name a duplicate collided with.
    pub matched: Option<String>,
}

impl CommandError {
    /// Bad input (exit code 2).
    pub fn input(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 2,
            matched: None,
        }
    }

    /// `{"error": message}`, plus `matched` when set.
    pub fn to_json(&self) -> Value {
        let mut body = json!({ "error": self.message });
        if let Some(matched) = &self.matched {
            body["matched"] = json!(matched);
        }
        body
    }

    fn duplicate(name: &str, matched: &str, option: &str) -> Self {
        let mut error = Self::runtime(format!(
            "exercise `{name}` already exists as `{matched}` (pass {option} to continue)"
        ));
        error.matched = Some(matched.to_string());
        error
    }

    /// Runtime failure (exit code 1).
    pub fn runtime(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
            matched: None,
        }
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CommandError {}

/// Result of every command.
pub type CommandResult = Result<Output, CommandError>;

/// Rounds to two decimals.
pub fn round2(value: f64) -> f64 {
    // WHY: `+ 0.0` turns the -0.0 that an empty float sum yields into 0.0.
    (value * 100.0).round() / 100.0 + 0.0
}

/// `80`, `82.5`, `61.23`.
pub fn num(value: f64) -> String {
    let rounded = round2(value);
    if rounded.fract() == 0.0 {
        format!("{rounded:.0}")
    } else {
        let text = format!("{rounded:.2}");
        text.trim_end_matches('0').to_string()
    }
}

mod check;
mod coach;
mod goals;
mod library;
mod next;
mod queries;
mod routines;
mod schedule;

pub use check::validate;
pub use coach::{COACH_FILES, coach_show};
pub use goals::{GOALS_FILE, GoalSet, goal_json, goal_list, goal_rm, goal_set, goal_show};
pub use library::{ExerciseAdd, exercises, exercises_add, exercises_rm};
pub use next::{NextSet, next_clear, next_set, next_show};
pub use queries::{history, pr, summary};
pub use routines::{RoutineSet, routine_list, routine_rm, routine_set, routine_show};
pub use schedule::{
    SCHEDULE_FILE, ScheduleSet, entry_json, schedule_list, schedule_move, schedule_rm,
    schedule_set, schedule_show,
};

fn single_line(field: &str, value: &str) -> Result<String, CommandError> {
    if value.contains(['\n', '\r']) {
        return Err(CommandError::input(format!(
            "{field} must be a single line"
        )));
    }
    Ok(collapse_ws(value))
}

/// Writes `contents` to a sibling temp file, syncs it, then renames it over
/// `path`. A reader sees the old file or the new file, never a partial one.
pub fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?
        .to_string_lossy()
        .into_owned();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let tmp = dir.join(format!(".{name}.{}.{nanos}.tmp", std::process::id()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Exercise specs resolved against the vault's spellings.
struct NormalizedExercises {
    exercises: Vec<PlanExercise>,
    /// `{"input", "canonical"}` for each respelled name.
    normalized: Vec<Value>,
    /// Names not found in the vault, first spelling kept.
    new_names: Vec<String>,
    warnings: Vec<String>,
}

fn normalize_exercises(
    vault: &Vault,
    specs: &[String],
) -> Result<NormalizedExercises, CommandError> {
    let index = vault.exercise_index();
    let mut exercises = Vec::new();
    let mut new_names: Vec<String> = Vec::new();
    let mut normalized = Vec::new();
    for spec in specs {
        let parsed = parse_spec(spec).map_err(CommandError::input)?;
        let name = match index.canonical(&parsed.name) {
            Some(canonical) => {
                if canonical != parsed.name {
                    normalized.push(json!({ "input": parsed.name, "canonical": canonical }));
                }
                canonical
            }
            None => {
                // INVARIANT: A new name repeated in one request keeps its first spelling.
                let key = exercise_key(&parsed.name);
                match new_names.iter().find(|name| exercise_key(name) == key) {
                    Some(first) => first.clone(),
                    None => {
                        new_names.push(parsed.name.clone());
                        parsed.name
                    }
                }
            }
        };
        exercises.push(PlanExercise {
            name,
            target: parsed.target,
        });
    }
    let warnings: Vec<String> = new_names
        .iter()
        .map(|name| format!("new exercise not found in vault history: {name}"))
        .collect();
    Ok(NormalizedExercises {
        exercises,
        normalized,
        new_names,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "syntax-cli-unit-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn write_atomic_replaces_and_leaves_no_temp_file() {
        let dir = scratch("atomic-ok");
        let target = dir.join("next.md");
        write_atomic(&target, b"one\n").unwrap();
        write_atomic(&target, b"two\n").unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "two\n");
        assert_eq!(entries(&dir), ["next.md"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_atomic_failure_keeps_target_and_cleans_temp() {
        let dir = scratch("atomic-fail");
        // WHY: rename(file, non-empty dir) fails on every platform.
        let target = dir.join("next.md");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("keep"), "x").unwrap();
        assert!(write_atomic(&target, b"new").is_err());
        assert!(target.is_dir());
        assert_eq!(fs::read_to_string(target.join("keep")).unwrap(), "x");
        assert_eq!(entries(&dir), ["next.md"]);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_atomic_into_missing_dir_fails_cleanly() {
        let dir = scratch("atomic-missing");
        let target = dir.join("nope").join("next.md");
        assert!(write_atomic(&target, b"x").is_err());
        assert_eq!(entries(&dir), Vec::<String>::new());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn number_formatting() {
        assert_eq!(num(80.0), "80");
        assert_eq!(num(82.5), "82.5");
        assert_eq!(num(116.666_666), "116.67");
        assert_eq!(num(0.0), "0");
        assert_eq!(num(-0.0), "0");
        assert_eq!(round2(-0.0).to_string(), "0");
    }
}
