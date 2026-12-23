//! `schedule list|show|set|rm`: the training calendar in `schedule.md`.

use std::fmt::Write as _;

use serde_json::{Value, json};
use syntax_workout_markdown::schedule::{
    Schedule, ScheduleEntry, ScheduleStatus, check_entry, goal_matches, routine_matches,
};

use crate::date::{format_date, parse_date, today};
use crate::plan::issue_json;
use crate::vault::Vault;

use super::goals::{ensure_writable, extra_json, load_goals};
use super::routines::routine_names;
use super::{CommandError, CommandResult, Output, normalize_exercises, single_line, write_atomic};

/// File name of the schedule document at the vault root.
pub const SCHEDULE_FILE: &str = "schedule.md";

/// JSON for one schedule entry.
pub fn entry_json(entry: &ScheduleEntry) -> Value {
    json!({
        "date": entry.date,
        "id": entry.id,
        "start": entry.start,
        "duration": entry.duration,
        "title": entry.title,
        "routine": entry.routine,
        "goal": entry.goal,
        "status": entry.status.as_str(),
        "note": entry.note,
        "exercises": entry.exercises.iter()
            .map(|exercise| json!({ "name": exercise.name, "target": exercise.target }))
            .collect::<Vec<_>>(),
        "extra": extra_json(&entry.extra),
    })
}

/// Parses `--status` for schedule entries.
pub fn parse_schedule_status(value: &str) -> Result<ScheduleStatus, CommandError> {
    ScheduleStatus::parse(value).ok_or_else(|| {
        CommandError::input(format!(
            "schedule status must be planned, completed, or skipped, got `{}`",
            value.trim()
        ))
    })
}

fn date_arg(field: &str, value: &str) -> Result<String, CommandError> {
    let value = value.trim();
    if parse_date(value).is_none() {
        return Err(CommandError::input(format!(
            "{field} must be a valid YYYY-MM-DD date, got `{value}`"
        )));
    }
    Ok(value.to_string())
}

fn load_schedule(vault: &Vault) -> Result<Schedule, CommandError> {
    Schedule::read(&vault.path(SCHEDULE_FILE))
        .map_err(|err| CommandError::runtime(format!("{SCHEDULE_FILE}: {err}")))
}

fn entry_line(entry: &ScheduleEntry) -> String {
    let mut line = format!(
        "{}  [{}]  {}",
        entry.date,
        entry.status.as_str(),
        entry.title
    );
    let mut parts = Vec::new();
    if let Some(start) = &entry.start {
        parts.push(start.clone());
    }
    if let Some(minutes) = entry.duration {
        parts.push(format!("{minutes} min"));
    }
    if let Some(id) = &entry.id {
        parts.push(format!("id {id}"));
    }
    if let Some(routine) = &entry.routine {
        parts.push(format!("routine {routine}"));
    }
    if let Some(goal) = &entry.goal {
        parts.push(format!("goal {goal}"));
    }
    if !entry.exercises.is_empty() {
        parts.push(format!("{} exercises", entry.exercises.len()));
    }
    if !parts.is_empty() {
        let _ = write!(line, "  ({})", parts.join(", "));
    }
    line
}

/// Lists entries in `from..=to`, optionally filtered by status, plus the next
/// planned entry on or after today.
pub fn schedule_list(
    vault: &Vault,
    from: Option<&str>,
    to: Option<&str>,
    status: Option<&str>,
) -> CommandResult {
    let from = from.map(|v| date_arg("--from", v)).transpose()?;
    let to = to.map(|v| date_arg("--to", v)).transpose()?;
    if let (Some(from), Some(to)) = (&from, &to)
        && from > to
    {
        return Err(CommandError::input(format!(
            "--from {from} is after --to {to}"
        )));
    }
    let status = status.map(parse_schedule_status).transpose()?;
    let schedule = load_schedule(vault)?;
    let entries = schedule.between(from.as_deref(), to.as_deref(), status);
    let today = format_date(today());
    let next = schedule.next_planned(&today);

    let mut text = String::new();
    if entries.is_empty() {
        text.push_str("No scheduled entries found.\n");
    }
    for entry in &entries {
        let _ = writeln!(text, "{}", entry_line(entry));
    }
    if let Some(next) = next {
        let _ = writeln!(text, "next planned: {} {}", next.date, next.title);
    }
    Ok(Output::ok(
        json!({
            "path": SCHEDULE_FILE,
            "from": from,
            "to": to,
            "today": today,
            "count": entries.len(),
            "entries": entries.iter().map(|e| entry_json(e)).collect::<Vec<_>>(),
            "next_planned": next.map(entry_json),
            "errors": schedule.errors.iter().map(issue_json).collect::<Vec<_>>(),
            "warnings": schedule.warnings.iter().map(issue_json).collect::<Vec<_>>(),
        }),
        text,
    ))
}

/// Shows the entry on one date.
pub fn schedule_show(vault: &Vault, date: &str) -> CommandResult {
    let date = date_arg("date", date)?;
    let schedule = load_schedule(vault)?;
    let Some(entry) = schedule.entry(&date) else {
        return Err(CommandError::runtime(format!(
            "no entry for {date} in {SCHEDULE_FILE}"
        )));
    };
    let mut json = entry_json(entry);
    json["path"] = json!(SCHEDULE_FILE);
    let mut text = format!("{} {}\n", entry.date, entry.title);
    let _ = writeln!(text, "status: {}", entry.status.as_str());
    if let Some(minutes) = entry.duration {
        let _ = writeln!(text, "duration: {minutes}");
    }
    for (key, value) in [
        ("id", &entry.id),
        ("start", &entry.start),
        ("routine", &entry.routine),
        ("goal", &entry.goal),
        ("note", &entry.note),
    ] {
        if let Some(value) = value {
            let _ = writeln!(text, "{key}: {value}");
        }
    }
    for exercise in &entry.exercises {
        match &exercise.target {
            Some(target) => {
                let _ = writeln!(text, "- {} | {target}", exercise.name);
            }
            None => {
                let _ = writeln!(text, "- {}", exercise.name);
            }
        }
    }
    Ok(Output::ok(json, text))
}

/// Arguments of `schedule set`. `None` keeps an existing value; `Some("")`
/// clears an optional field. Empty `exercises` keeps the existing list.
#[derive(Debug, Default, Clone)]
pub struct ScheduleSet {
    /// `YYYY-MM-DD` (required); one entry per date.
    pub date: String,
    /// Session title (required on creation).
    pub title: Option<String>,
    /// Immutable once assigned.
    pub id: Option<String>,
    /// Assign a token to newly created MCP entries.
    pub generate_id: bool,
    /// Local HH:MM.
    pub start: Option<String>,
    /// Whole minutes.
    pub duration: Option<u32>,
    /// Routine slug or title.
    pub routine: Option<String>,
    /// Goal id.
    pub goal: Option<String>,
    /// `planned`, `completed`, or `skipped`.
    pub status: Option<String>,
    /// Single-line note.
    pub note: Option<String>,
    /// Exercise specs, `Name` or `Name | Target`.
    pub exercises: Vec<String>,
}

fn optional_line(
    field: &str,
    value: Option<&str>,
    keep: &Option<String>,
) -> Result<Option<String>, CommandError> {
    match value {
        None => Ok(keep.clone()),
        Some(value) => Ok(Some(single_line(field, value)?).filter(|v| !v.is_empty())),
    }
}

fn resolve_schedule_id(
    schedule: &Schedule,
    date: &str,
    created: bool,
    existing_id: Option<String>,
    requested_id: Option<String>,
    generate_id: bool,
) -> Result<Option<String>, CommandError> {
    if let Some(token) = requested_id {
        if existing_id.as_ref().is_some_and(|old| old != &token) {
            return Err(CommandError::input("cannot replace a schedule id"));
        }
        if schedule
            .entries
            .iter()
            .any(|e| e.date != date && e.id.as_ref() == Some(&token))
        {
            return Err(CommandError::input(
                "duplicate schedule id; use syntax_schedule_move",
            ));
        }
        return Ok(Some(token));
    }
    if created && generate_id {
        return Ok(
            std::iter::repeat_with(|| syntax_workout_core::NodeId::new().0).find(|token| {
                !schedule
                    .entries
                    .iter()
                    .any(|e| e.id.as_ref() == Some(token))
            }),
        );
    }
    Ok(existing_id)
}

fn check_schedule_refs(
    vault: &Vault,
    entry: &ScheduleEntry,
    warnings: &mut Vec<String>,
) -> Result<(), CommandError> {
    if let Some(routine) = &entry.routine
        && !routine_names(vault)?
            .iter()
            .any(|known| routine_matches(known, routine))
    {
        warnings.push(format!(
            "routine `{routine}` is not in programs/; create it with `syntax routine set`"
        ));
    }
    if let Some(goal) = &entry.goal
        && !load_goals(vault)?
            .goals
            .iter()
            .any(|known| goal_matches(&known.id, goal))
    {
        warnings.push(format!(
            "goal `{goal}` is not in goals.md; create it with `syntax goal set`"
        ));
    }
    Ok(())
}

/// Creates or updates the entry on one date in `schedule.md`.
pub fn schedule_set(vault: &Vault, request: ScheduleSet) -> CommandResult {
    let date = date_arg("date", &request.date)?;
    let status = request
        .status
        .as_deref()
        .map(parse_schedule_status)
        .transpose()?;
    let mut schedule = load_schedule(vault)?;
    ensure_writable(SCHEDULE_FILE, &schedule.errors)?;
    schedule
        .check_edit_warnings()
        .map_err(CommandError::input)?;
    let index = schedule.position(&date);
    let created = index.is_none();
    let existing = index
        .map(|i| schedule.entries[i].clone())
        .unwrap_or_default();
    let title = single_line("title", request.title.as_deref().unwrap_or(&existing.title))?;
    let id = resolve_schedule_id(
        &schedule,
        &date,
        created,
        existing.id,
        request.id,
        request.generate_id,
    )?;
    let (exercises, normalized, new_names, mut warnings) = if request.exercises.is_empty() {
        (
            existing.exercises.clone(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        )
    } else {
        let n = normalize_exercises(vault, &request.exercises)?;
        (n.exercises, n.normalized, n.new_names, n.warnings)
    };
    let entry = ScheduleEntry {
        date: date.clone(),
        id,
        start: request.start.or(existing.start),
        duration: request.duration.or(existing.duration),
        title,
        routine: optional_line("routine", request.routine.as_deref(), &existing.routine)?,
        goal: optional_line("goal", request.goal.as_deref(), &existing.goal)?,
        status: status.unwrap_or(existing.status),
        note: optional_line("note", request.note.as_deref(), &existing.note)?,
        exercises,
        extra: existing.extra,
    };
    if let Some(problem) = check_entry(&entry).first() {
        return Err(CommandError::input(problem.clone()));
    }
    check_schedule_refs(vault, &entry, &mut warnings)?;
    match index {
        Some(i) => schedule.entries[i] = entry.clone(),
        None => schedule.entries.push(entry.clone()),
    }
    let markdown = schedule.render();
    let path = vault.path(SCHEDULE_FILE);
    write_atomic(&path, markdown.as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;
    let mut json = entry_json(&entry);
    json["path"] = json!(SCHEDULE_FILE);
    json["written"] = json!(true);
    json["created"] = json!(created);
    json["normalized"] = json!(normalized);
    json["new_exercises"] = json!(new_names);
    json["warnings"] = json!(warnings);
    json["markdown"] = json!(markdown);
    let verb = if created { "Added" } else { "Updated" };
    let mut text = format!("{verb} {date} in {}\n", path.display());
    for warning in &warnings {
        let _ = writeln!(text, "warning: {warning}");
    }
    Ok(Output::ok(json, text))
}

/// Moves one existing session in a single atomic write.
pub fn schedule_move(vault: &Vault, id: &str, date: &str) -> CommandResult {
    let date = date_arg("date", date)?;
    let mut schedule = load_schedule(vault)?;
    ensure_writable(SCHEDULE_FILE, &schedule.errors)?;
    let mut json = entry_json(
        schedule
            .reschedule(id, &date)
            .map_err(CommandError::input)?,
    );
    let path = vault.path(SCHEDULE_FILE);
    let markdown = schedule.render();
    write_atomic(&path, markdown.as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;
    json["path"] = json!(SCHEDULE_FILE);
    json["written"] = json!(true);
    json["markdown"] = json!(markdown);
    Ok(Output::ok(json, format!("Scheduled {id} on {date}\n")))
}

/// Removes the entry on one date.
pub fn schedule_rm(vault: &Vault, date: &str) -> CommandResult {
    let date = date_arg("date", date)?;
    let mut schedule = load_schedule(vault)?;
    let Some(index) = schedule.position(&date) else {
        return Ok(Output::ok(
            json!({ "removed": false, "date": date, "path": SCHEDULE_FILE }),
            format!("No entry for {date} to remove.\n"),
        ));
    };
    ensure_writable(SCHEDULE_FILE, &schedule.errors)?;
    schedule
        .check_edit_warnings()
        .map_err(CommandError::input)?;
    let removed = schedule.entries.remove(index);
    let path = vault.path(SCHEDULE_FILE);
    write_atomic(&path, schedule.render().as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;
    Ok(Output::ok(
        json!({ "removed": true, "date": date, "title": removed.title, "path": SCHEDULE_FILE }),
        format!("Removed {date} from {}\n", path.display()),
    ))
}
