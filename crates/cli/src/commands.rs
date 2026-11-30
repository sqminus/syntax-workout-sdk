//! Subcommands shared by the CLI and the MCP server.
//!
//! Each command returns JSON plus a human-readable rendering. `--json` and
//! MCP `structuredContent` use the same JSON.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::date::{format_date, parse_date, today};
use crate::plan::{Plan, PlanExercise, collapse_ws, parse_spec};
use crate::validate::{self, ValidateOptions};
use crate::vault::{ExerciseIndex, SetRecord, Vault, WorkoutRecord};

#[derive(Debug, Clone)]
pub struct Output {
    pub json: Value,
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandError {
    pub message: String,
    /// 1 for runtime failures, 2 for bad input.
    pub code: i32,
}

impl CommandError {
    pub fn input(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 2,
        }
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            code: 1,
        }
    }
}

pub type CommandResult = Result<Output, CommandError>;

pub fn round2(value: f64) -> f64 {
    // `+ 0.0` turns the -0.0 that an empty float sum yields into 0.0.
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

// ---------------------------------------------------------------- summary

pub fn summary(vault: &Vault, days: Option<u32>) -> CommandResult {
    if days == Some(0) {
        return Err(CommandError::input("--days must be at least 1"));
    }
    let (workouts, issues) = vault.workouts();
    let cutoff = days.map(|days| today() - i64::from(days) + 1);
    let selected: Vec<&WorkoutRecord> = workouts
        .iter()
        .filter(|workout| match cutoff {
            Some(cutoff) => workout.day.is_some_and(|day| day >= cutoff),
            None => true,
        })
        .collect();
    let (_, program_issues) = vault.programs();
    let index = ExerciseIndex::build(&workouts, &[], vault.aliases());
    let mut exercises: Vec<String> = selected
        .iter()
        .flat_map(|workout| &workout.exercises)
        .map(|exercise| index.key_for(&exercise.name))
        .collect();
    exercises.sort();
    exercises.dedup();
    let total_sets: usize = selected.iter().map(|workout| workout.working_sets()).sum();
    let volume: f64 = selected.iter().map(|workout| workout.volume_kg()).sum();
    let last = selected
        .iter()
        .filter_map(|workout| workout.day)
        .max()
        .map(format_date);
    let next_exists = vault.next_path().is_file();
    let coach_exists = vault.path("coach.md").is_file();
    let unreadable: Vec<Value> = issues
        .iter()
        .chain(&program_issues)
        .map(|issue| json!({ "path": issue.path, "message": issue.message }))
        .collect();
    let json = json!({
        "vault": vault.root.display().to_string(),
        "days": days,
        "since": cutoff.map(format_date),
        "workout_count": selected.len(),
        "total_sets": total_sets,
        "total_volume_kg": round2(volume),
        "last_workout_date": last,
        "exercise_count": exercises.len(),
        "next_exists": next_exists,
        "coach_exists": coach_exists,
        "unreadable": unreadable,
    });
    let mut text = String::new();
    match (days, cutoff) {
        (Some(days), Some(cutoff)) => {
            let _ = writeln!(text, "Last {days} days (since {})", format_date(cutoff));
        }
        _ => {
            let _ = writeln!(text, "All time");
        }
    }
    let _ = writeln!(text, "workouts:     {}", selected.len());
    let _ = writeln!(text, "sets:         {total_sets}");
    let _ = writeln!(text, "volume:       {} kg", num(volume));
    let _ = writeln!(text, "last workout: {}", last.as_deref().unwrap_or("-"));
    let _ = writeln!(text, "exercises:    {}", exercises.len());
    let _ = writeln!(text, "next.md:      {}", yes_no(next_exists));
    let _ = writeln!(text, "coach.md:     {}", yes_no(coach_exists));
    for issue in issues.iter().chain(&program_issues) {
        let _ = writeln!(text, "unreadable:   {}: {}", issue.path, issue.message);
    }
    Ok(Output::ok(json, text))
}

fn yes_no(value: bool) -> &'static str {
    if value { "yes" } else { "no" }
}

// ---------------------------------------------------------------- history

fn set_json(set: &SetRecord) -> Value {
    json!({
        "index": set.index,
        "raw": set.raw,
        "weight_kg": set.weight_kg.map(round2),
        "reps": set.reps,
        "bodyweight": set.bodyweight,
        "warmup": set.warmup,
        "rpe": set.rpe,
        "e1rm_kg": set.e1rm().map(round2),
    })
}

fn unknown_exercise(index: &ExerciseIndex, name: &str) -> CommandError {
    let suggestions = index.suggestions(name);
    let mut message = format!("no exercise named `{name}` in this vault");
    if !suggestions.is_empty() {
        let _ = write!(message, "; did you mean: {}", suggestions.join(", "));
    }
    CommandError::runtime(message)
}

pub fn history(vault: &Vault, exercise: Option<&str>, limit: Option<usize>) -> CommandResult {
    let limit = limit.unwrap_or(10);
    if limit == 0 {
        return Err(CommandError::input("--limit must be at least 1"));
    }
    let (workouts, _) = vault.workouts();
    let Some(name) = exercise else {
        let recent: Vec<&WorkoutRecord> = workouts.iter().rev().take(limit).collect();
        let items: Vec<Value> = recent
            .iter()
            .map(|workout| {
                json!({
                    "date": workout.date,
                    "title": workout.title,
                    "path": workout.path,
                    "exercises": workout.exercises.iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
                    "sets": workout.working_sets(),
                    "volume_kg": round2(workout.volume_kg()),
                })
            })
            .collect();
        let mut text = String::new();
        if recent.is_empty() {
            text.push_str("No workouts found.\n");
        }
        for workout in &recent {
            let _ = writeln!(
                text,
                "{}  {}  ({} exercises, {} sets, {} kg)",
                workout.date.as_deref().unwrap_or("----------"),
                workout.title,
                workout.exercises.len(),
                workout.working_sets(),
                num(workout.volume_kg())
            );
        }
        return Ok(Output::ok(
            json!({ "exercise": null, "workouts": items }),
            text,
        ));
    };

    let (programs, _) = vault.programs();
    let index = ExerciseIndex::build(&workouts, &programs, vault.aliases());
    let Some(entry) = index.get(name) else {
        return Err(unknown_exercise(&index, name));
    };
    let key = index.key_for(name);
    let mut sessions = Vec::new();
    let mut text = format!("{}\n", entry.canonical);
    for workout in workouts.iter().rev() {
        let sets: Vec<&SetRecord> = workout
            .exercises
            .iter()
            .filter(|exercise| index.key_for(&exercise.name) == key)
            .flat_map(|exercise| &exercise.sets)
            .collect();
        if sets.is_empty() {
            continue;
        }
        if sessions.len() == limit {
            break;
        }
        let best = sets
            .iter()
            .filter(|set| !set.warmup)
            .filter_map(|set| set.e1rm())
            .fold(None, |best: Option<f64>, value| {
                Some(best.map_or(value, |b| b.max(value)))
            });
        let _ = writeln!(
            text,
            "{}  {}{}",
            workout.date.as_deref().unwrap_or("----------"),
            workout.title,
            best.map(|b| format!("  (best e1RM {} kg)", num(b)))
                .unwrap_or_default()
        );
        for set in &sets {
            let _ = writeln!(
                text,
                "  - {}{}",
                set.raw,
                set.e1rm()
                    .filter(|_| !set.warmup)
                    .map(|e| format!("  e1RM {} kg", num(e)))
                    .unwrap_or_default()
            );
        }
        sessions.push(json!({
            "date": workout.date,
            "title": workout.title,
            "path": workout.path,
            "best_e1rm_kg": best.map(round2),
            "sets": sets.iter().map(|set| set_json(set)).collect::<Vec<_>>(),
        }));
    }
    if sessions.is_empty() {
        text.push_str("No logged sets (planned in programs only).\n");
    }
    Ok(Output::ok(
        json!({ "exercise": entry.canonical, "sessions": sessions }),
        text,
    ))
}

// ---------------------------------------------------------------- pr

#[derive(Default)]
struct Records {
    canonical: String,
    best_weight: Option<(f64, u32, String, String)>,
    best_e1rm: Option<(f64, f64, u32, String, String)>,
    best_volume: Option<(f64, f64, u32, String, String)>,
    best_reps: Option<(u32, String, String)>,
}

pub fn pr(vault: &Vault, exercise: Option<&str>) -> CommandResult {
    let (workouts, _) = vault.workouts();
    let (programs, _) = vault.programs();
    let index = ExerciseIndex::build(&workouts, &programs, vault.aliases());
    let filter = match exercise {
        Some(name) => match index.get(name) {
            Some(_) => Some(index.key_for(name)),
            None => return Err(unknown_exercise(&index, name)),
        },
        None => None,
    };
    let mut records: BTreeMap<String, Records> = BTreeMap::new();
    // Oldest first with strict `>`, so a tie keeps the first date it was set.
    for workout in &workouts {
        let date = workout.date.clone().unwrap_or_default();
        for ex in &workout.exercises {
            let key = index.key_for(&ex.name);
            if filter.as_ref().is_some_and(|filter| *filter != key) {
                continue;
            }
            let record = records.entry(key.clone()).or_default();
            record.canonical = index
                .entries
                .get(&key)
                .map(|entry| entry.canonical.clone())
                .unwrap_or_else(|| ex.name.clone());
            for set in ex.sets.iter().filter(|set| !set.warmup) {
                let path = workout.path.clone();
                if let Some(reps) = set.reps
                    && reps > 0
                    && record.best_reps.as_ref().is_none_or(|best| reps > best.0)
                    && set.weight_kg.is_none()
                {
                    record.best_reps = Some((reps, date.clone(), path.clone()));
                }
                let (Some(weight), Some(reps)) = (set.weight_kg, set.reps) else {
                    continue;
                };
                if weight <= 0.0 || reps == 0 {
                    continue;
                }
                if record.best_weight.as_ref().is_none_or(|best| weight > best.0) {
                    record.best_weight = Some((weight, reps, date.clone(), path.clone()));
                }
                let e1rm = crate::vault::epley(weight, reps);
                if record.best_e1rm.as_ref().is_none_or(|best| e1rm > best.0) {
                    record.best_e1rm = Some((e1rm, weight, reps, date.clone(), path.clone()));
                }
                let volume = weight * f64::from(reps);
                if record.best_volume.as_ref().is_none_or(|best| volume > best.0) {
                    record.best_volume = Some((volume, weight, reps, date.clone(), path));
                }
            }
        }
    }
    let mut items = Vec::new();
    let mut text = String::new();
    let opt_date = |date: &String| (!date.is_empty()).then(|| date.clone());
    let shown = |date: &String| if date.is_empty() { "undated".to_string() } else { date.clone() };
    for record in records.values() {
        if record.best_weight.is_none() && record.best_reps.is_none() {
            continue;
        }
        items.push(json!({
            "exercise": record.canonical,
            "best_weight": record.best_weight.as_ref().map(|(w, r, d, p)| json!({
                "weight_kg": round2(*w), "reps": r, "date": opt_date(d), "path": p,
            })),
            "best_e1rm": record.best_e1rm.as_ref().map(|(e, w, r, d, p)| json!({
                "e1rm_kg": round2(*e), "weight_kg": round2(*w), "reps": r, "date": opt_date(d), "path": p,
            })),
            "best_volume_set": record.best_volume.as_ref().map(|(v, w, r, d, p)| json!({
                "volume_kg": round2(*v), "weight_kg": round2(*w), "reps": r, "date": opt_date(d), "path": p,
            })),
            "best_reps": record.best_reps.as_ref().map(|(r, d, p)| json!({
                "reps": r, "date": opt_date(d), "path": p,
            })),
        }));
        let _ = writeln!(text, "{}", record.canonical);
        if let Some((w, r, d, _)) = &record.best_weight {
            let _ = writeln!(text, "  best weight: {} kg × {r}  ({})", num(*w), shown(d));
        }
        if let Some((e, w, r, d, _)) = &record.best_e1rm {
            let _ = writeln!(text, "  best e1RM:   {} kg  ({} kg × {r}, {})", num(*e), num(*w), shown(d));
        }
        if let Some((v, w, r, d, _)) = &record.best_volume {
            let _ = writeln!(text, "  best volume: {} kg  ({} kg × {r}, {})", num(*v), num(*w), shown(d));
        }
        if let Some((r, d, _)) = &record.best_reps {
            let _ = writeln!(text, "  best reps:   {r} (unweighted, {})", shown(d));
        }
    }
    if items.is_empty() {
        text.push_str("No weighted or rep-based sets found.\n");
    }
    Ok(Output::ok(json!({ "records": items }), text))
}

// ---------------------------------------------------------------- exercises

pub fn exercises(vault: &Vault) -> CommandResult {
    let index = vault.exercise_index();
    let mut entries: Vec<_> = index.entries.values().collect();
    entries.sort_by(|a, b| {
        a.canonical
            .to_lowercase()
            .cmp(&b.canonical.to_lowercase())
            .then_with(|| a.canonical.cmp(&b.canonical))
    });
    let items: Vec<Value> = entries
        .iter()
        .map(|entry| {
            json!({
                "name": entry.canonical,
                "sessions": entry.sessions,
                "last_performed": entry.last_date,
                "programs": entry.programs,
                "custom": entry.custom,
            })
        })
        .collect();
    let mut text = String::new();
    if entries.is_empty() {
        text.push_str("No exercises found.\n");
    }
    let width = entries
        .iter()
        .map(|entry| entry.canonical.chars().count())
        .max()
        .unwrap_or(0);
    for entry in &entries {
        let _ = writeln!(
            text,
            "{:<width$}  {:>3} sessions  last {}",
            entry.canonical,
            entry.sessions,
            entry.last_date.as_deref().unwrap_or("-"),
        );
    }
    Ok(Output::ok(
        json!({ "count": items.len(), "exercises": items }),
        text,
    ))
}

// ---------------------------------------------------------------- validate

pub fn validate(vault: &Vault, path: Option<&Path>, strict: bool) -> CommandResult {
    let target = path.map(Path::to_path_buf).unwrap_or_else(|| vault.root.clone());
    if !target.exists() {
        return Err(CommandError::runtime(format!(
            "{}: no such file or directory",
            target.display()
        )));
    }
    let report = validate::validate_path(&target, &ValidateOptions { strict });
    let json = report.to_json();
    let text = report.render();
    Ok(Output {
        code: if report.ok() { 0 } else { 1 },
        json,
        text,
    })
}

// ---------------------------------------------------------------- next

pub fn next_show(vault: &Vault) -> CommandResult {
    let path = vault.next_path();
    let source = match fs::read_to_string(&path) {
        Ok(source) => source,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(Output::ok(
                json!({ "exists": false, "path": "next.md" }),
                "No next.md in this vault.\n".into(),
            ));
        }
        Err(err) => return Err(CommandError::runtime(format!("next.md: {err}"))),
    };
    let plan = Plan::parse(&source);
    let mut json = plan.to_json();
    json["exists"] = json!(true);
    json["path"] = json!("next.md");
    json["errors"] = json!(plan.errors.iter().map(|i| i.to_json()).collect::<Vec<_>>());
    json["warnings"] = json!(plan.warnings.iter().map(|i| i.to_json()).collect::<Vec<_>>());
    json["markdown"] = json!(source);
    let mut text = source;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(Output::ok(json, text))
}

pub struct NextSet {
    pub title: String,
    pub note: Option<String>,
    pub scheduled: Option<String>,
    pub exercises: Vec<String>,
}

fn single_line(field: &str, value: &str) -> Result<String, CommandError> {
    if value.contains(['\n', '\r']) {
        return Err(CommandError::input(format!("{field} must be a single line")));
    }
    Ok(collapse_ws(value))
}

pub fn next_set(vault: &Vault, request: NextSet) -> CommandResult {
    let title = single_line("title", &request.title)?;
    if title.is_empty() {
        return Err(CommandError::input("title must not be empty"));
    }
    let note = match request.note.as_deref() {
        Some(note) => Some(single_line("note", note)?).filter(|note| !note.is_empty()),
        None => None,
    };
    let scheduled = match request.scheduled.as_deref().map(str::trim) {
        Some("") | None => None,
        Some(value) if parse_date(value).is_some() => Some(value.to_string()),
        Some(value) => {
            return Err(CommandError::input(format!(
                "scheduled must be a valid YYYY-MM-DD date, got `{value}`"
            )));
        }
    };
    if request.exercises.is_empty() {
        return Err(CommandError::input("at least one --exercise is required"));
    }
    let index = vault.exercise_index();
    let mut exercises = Vec::new();
    let mut new_names: Vec<String> = Vec::new();
    let mut normalized = Vec::new();
    for spec in &request.exercises {
        let parsed = parse_spec(spec).map_err(CommandError::input)?;
        let name = match index.canonical(&parsed.name) {
            Some(canonical) => {
                if canonical != parsed.name {
                    normalized.push(json!({ "input": parsed.name, "canonical": canonical }));
                }
                canonical
            }
            None => {
                // A new name repeated in one request keeps its first spelling.
                let key = crate::vault::exercise_key(&parsed.name);
                match new_names
                    .iter()
                    .find(|name| crate::vault::exercise_key(name) == key)
                {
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
    let plan = Plan {
        title: Some(title),
        note,
        scheduled,
        exercises,
        ..Plan::default()
    };
    let markdown = plan.render();
    let path = vault.next_path();
    write_atomic(&path, markdown.as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;
    let warnings: Vec<String> = new_names
        .iter()
        .map(|name| format!("new exercise not found in vault history: {name}"))
        .collect();
    let mut json = plan.to_json();
    json["path"] = json!("next.md");
    json["written"] = json!(true);
    json["normalized"] = json!(normalized);
    json["new_exercises"] = json!(new_names);
    json["warnings"] = json!(warnings);
    json["markdown"] = json!(markdown);
    let mut text = format!("Wrote {}\n", path.display());
    for warning in &warnings {
        let _ = writeln!(text, "warning: {warning}");
    }
    Ok(Output::ok(json, text))
}

pub fn next_clear(vault: &Vault) -> CommandResult {
    let path = vault.next_path();
    let cleared = match fs::remove_file(&path) {
        Ok(()) => true,
        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
        Err(err) => {
            return Err(CommandError::runtime(format!(
                "remove {}: {err}",
                path.display()
            )));
        }
    };
    let text = if cleared {
        format!("Removed {}\n", path.display())
    } else {
        "No next.md to clear.\n".to_string()
    };
    Ok(Output::ok(
        json!({ "cleared": cleared, "path": "next.md" }),
        text,
    ))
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

// ---------------------------------------------------------------- coach

pub const COACH_FILES: [&str; 3] = ["coach.md", "preferences.md", "body.md"];

pub fn coach_show(vault: &Vault) -> CommandResult {
    let mut json = serde_json::Map::new();
    let mut text = String::new();
    for name in COACH_FILES {
        let key = name.trim_end_matches(".md");
        match fs::read_to_string(vault.path(name)) {
            Ok(content) => {
                if !text.is_empty() {
                    text.push('\n');
                }
                let _ = writeln!(text, "==> {name} <==");
                text.push_str(&content);
                if !content.ends_with('\n') {
                    text.push('\n');
                }
                json.insert(key.into(), json!({ "path": name, "content": content }));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                json.insert(key.into(), Value::Null);
            }
            Err(err) => return Err(CommandError::runtime(format!("{name}: {err}"))),
        }
    }
    json.insert("exists".into(), json!(!json["coach"].is_null()));
    if json["coach"].is_null() {
        text = format!("No coach.md in this vault.\n{text}");
    }
    Ok(Output::ok(Value::Object(json), text))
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
        // rename(file, non-empty dir) fails on every platform.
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
