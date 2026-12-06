//! `summary`, `history`, and `pr`: read-only queries over logged workouts.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::date::{format_date, today};
use crate::vault::{ExerciseIndex, SetRecord, Vault, WorkoutRecord};

use super::{CommandError, CommandResult, Output, num, round2};

/// Workouts, working sets, volume, and exercises over the last `days` days,
/// or all time when `None`.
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

/// The last `limit` workouts (default 10), or with `exercise`, that
/// exercise's recent sessions.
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

/// Best e1RM, volume, and reps per exercise.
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
                if record
                    .best_weight
                    .as_ref()
                    .is_none_or(|best| weight > best.0)
                {
                    record.best_weight = Some((weight, reps, date.clone(), path.clone()));
                }
                let e1rm = syntax_workout_core::stats::estimate_1rm(weight, reps);
                if record.best_e1rm.as_ref().is_none_or(|best| e1rm > best.0) {
                    record.best_e1rm = Some((e1rm, weight, reps, date.clone(), path.clone()));
                }
                let volume = weight * f64::from(reps);
                if record
                    .best_volume
                    .as_ref()
                    .is_none_or(|best| volume > best.0)
                {
                    record.best_volume = Some((volume, weight, reps, date.clone(), path));
                }
            }
        }
    }
    let mut items = Vec::new();
    let mut text = String::new();
    let opt_date = |date: &String| (!date.is_empty()).then(|| date.clone());
    let shown = |date: &String| {
        if date.is_empty() {
            "undated".to_string()
        } else {
            date.clone()
        }
    };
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
            let _ = writeln!(
                text,
                "  best e1RM:   {} kg  ({} kg × {r}, {})",
                num(*e),
                num(*w),
                shown(d)
            );
        }
        if let Some((v, w, r, d, _)) = &record.best_volume {
            let _ = writeln!(
                text,
                "  best volume: {} kg  ({} kg × {r}, {})",
                num(*v),
                num(*w),
                shown(d)
            );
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
