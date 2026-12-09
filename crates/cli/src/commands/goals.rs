//! `goal list|show|set|rm`: athlete goals in `goals.md`.

use std::fmt::Write as _;

use serde_json::{Value, json};
use syntax_workout_markdown::goals::{Goal, GoalStatus, Goals, check_goal, goal_slug};
use syntax_workout_markdown::schedule::{Schedule, goal_matches};

use crate::date::parse_date;
use crate::plan::issue_json;
use crate::vault::Vault;

use super::schedule::entry_json;
use super::{CommandError, CommandResult, Output, single_line, write_atomic};

/// File name of the goals document at the vault root.
pub const GOALS_FILE: &str = "goals.md";

/// `{"key", "value"}` for each unknown metadata line.
pub(super) fn extra_json(extra: &[(String, String)]) -> Value {
    json!(
        extra
            .iter()
            .map(|(key, value)| json!({ "key": key, "value": value }))
            .collect::<Vec<_>>()
    )
}

/// JSON for one goal.
pub fn goal_json(goal: &Goal) -> Value {
    json!({
        "id": goal.id,
        "title": goal.title,
        "status": goal.status.as_str(),
        "target_date": goal.target_date,
        "target": goal.target,
        "current": goal.current,
        "note": goal.note,
        "extra": extra_json(&goal.extra),
    })
}

/// Parses `--status` for goals.
pub fn parse_goal_status(value: &str) -> Result<GoalStatus, CommandError> {
    GoalStatus::parse(value).ok_or_else(|| {
        CommandError::input(format!(
            "goal status must be active, completed, paused, or archived, got `{}`",
            value.trim()
        ))
    })
}

pub(super) fn load_goals(vault: &Vault) -> Result<Goals, CommandError> {
    Goals::read(&vault.path(GOALS_FILE))
        .map_err(|err| CommandError::runtime(format!("{GOALS_FILE}: {err}")))
}

/// Refuses to rewrite a file whose current contents have errors, so a write
/// never drops lines the parser could not read.
pub(super) fn ensure_writable(
    file: &str,
    errors: &[syntax_workout_markdown::plan::Issue],
) -> Result<(), CommandError> {
    if errors.is_empty() {
        return Ok(());
    }
    let first = &errors[0];
    let at = first
        .line
        .map(|line| format!(":{line}"))
        .unwrap_or_default();
    Err(CommandError::runtime(format!(
        "{file} has {} error(s) (first: {file}{at}: {}); fix it by hand or run `syntax validate {file}` before writing",
        errors.len(),
        first.message
    )))
}

fn status_line(goal: &Goal) -> String {
    let mut parts = Vec::new();
    if let Some(target) = &goal.target {
        parts.push(format!("target {target}"));
    }
    if let Some(current) = &goal.current {
        parts.push(format!("current {current}"));
    }
    if let Some(date) = &goal.target_date {
        parts.push(format!("by {date}"));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("  ({})", parts.join(", "))
    }
}

/// Lists goals, optionally filtered by status.
pub fn goal_list(vault: &Vault, status: Option<&str>) -> CommandResult {
    let status = status.map(parse_goal_status).transpose()?;
    let goals = load_goals(vault)?;
    let selected = goals.with_status(status);
    let width = selected
        .iter()
        .map(|goal| goal.id.chars().count())
        .max()
        .unwrap_or(0);
    let mut text = String::new();
    if selected.is_empty() {
        text.push_str("No goals found.\n");
    }
    for goal in &selected {
        let _ = writeln!(
            text,
            "{:<width$}  [{}]  {}{}",
            goal.id,
            goal.status.as_str(),
            goal.title,
            status_line(goal)
        );
    }
    Ok(Output::ok(
        json!({
            "path": GOALS_FILE,
            "count": selected.len(),
            "goals": selected.iter().map(|goal| goal_json(goal)).collect::<Vec<_>>(),
            "errors": goals.errors.iter().map(issue_json).collect::<Vec<_>>(),
            "warnings": goals.warnings.iter().map(issue_json).collect::<Vec<_>>(),
        }),
        text,
    ))
}

/// Shows one goal by id, slug, or title, with the schedule entries that
/// reference it.
pub fn goal_show(vault: &Vault, query: &str) -> CommandResult {
    let goals = load_goals(vault)?;
    let Some(goal) = goals.find(query) else {
        return Err(CommandError::runtime(format!(
            "no goal matching `{}` in {GOALS_FILE}",
            query.trim()
        )));
    };
    let schedule = Schedule::read(&vault.path(super::schedule::SCHEDULE_FILE))
        .map_err(|err| CommandError::runtime(format!("schedule.md: {err}")))?;
    let linked: Vec<_> = schedule
        .between(None, None, None)
        .into_iter()
        .filter(|entry| {
            entry
                .goal
                .as_deref()
                .is_some_and(|value| goal_matches(&goal.id, value))
        })
        .collect();
    let mut json = goal_json(goal);
    json["path"] = json!(GOALS_FILE);
    json["scheduled"] = json!(linked.iter().map(|e| entry_json(e)).collect::<Vec<_>>());

    let mut text = format!("{}\n", goal.title);
    let _ = writeln!(text, "id: {}", goal.id);
    let _ = writeln!(text, "status: {}", goal.status.as_str());
    for (key, value) in [
        ("target_date", &goal.target_date),
        ("target", &goal.target),
        ("current", &goal.current),
    ] {
        if let Some(value) = value {
            let _ = writeln!(text, "{key}: {value}");
        }
    }
    if let Some(note) = &goal.note {
        let _ = write!(text, "\n{note}\n");
    }
    if !linked.is_empty() {
        let _ = write!(text, "\nScheduled:\n");
        for entry in &linked {
            let _ = writeln!(
                text,
                "  {}  [{}]  {}",
                entry.date,
                entry.status.as_str(),
                entry.title
            );
        }
    }
    Ok(Output::ok(json, text))
}

/// Arguments of `goal set`. `None` keeps an existing value; `Some("")`
/// clears an optional field.
#[derive(Debug, Default, Clone)]
pub struct GoalSet {
    /// Goal title (required).
    pub title: String,
    /// Explicit id; defaults to the slug of the title.
    pub id: Option<String>,
    /// `active`, `completed`, `paused`, or `archived`.
    pub status: Option<String>,
    /// `YYYY-MM-DD`.
    pub target_date: Option<String>,
    /// Free-text target.
    pub target: Option<String>,
    /// Free-text current level.
    pub current: Option<String>,
    /// Note; may span several lines.
    pub note: Option<String>,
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

/// Creates or updates one goal in `goals.md`, matched by id.
pub fn goal_set(vault: &Vault, request: GoalSet) -> CommandResult {
    let title = single_line("title", &request.title)?;
    if title.is_empty() {
        return Err(CommandError::input("title must not be empty"));
    }
    let id = match request.id.as_deref().map(str::trim) {
        Some(id) if !id.is_empty() => {
            if goal_slug(id) != id {
                return Err(CommandError::input(format!(
                    "id `{id}` must be a lowercase slug such as `{}`",
                    goal_slug(id)
                )));
            }
            id.to_string()
        }
        _ => {
            let slug = goal_slug(&title);
            if slug.is_empty() {
                return Err(CommandError::input(format!(
                    "title `{title}` has no letters or digits; pass --id"
                )));
            }
            slug
        }
    };
    let status = request
        .status
        .as_deref()
        .map(parse_goal_status)
        .transpose()?;
    if let Some(date) = request.target_date.as_deref().map(str::trim)
        && !date.is_empty()
        && parse_date(date).is_none()
    {
        return Err(CommandError::input(format!(
            "target_date must be a valid YYYY-MM-DD date, got `{date}`"
        )));
    }

    let mut goals = load_goals(vault)?;
    ensure_writable(GOALS_FILE, &goals.errors)?;
    let index = goals.goals.iter().position(|goal| goal.id == id);
    let created = index.is_none();
    let existing = index.map(|i| goals.goals[i].clone()).unwrap_or_default();
    let note = match request.note.as_deref() {
        None => existing.note.clone(),
        Some(note) => {
            let note = note.replace("\r\n", "\n").trim().to_string();
            (!note.is_empty()).then_some(note)
        }
    };
    let goal = Goal {
        id: id.clone(),
        title,
        status: status.unwrap_or(existing.status),
        target_date: optional_line(
            "target_date",
            request.target_date.as_deref(),
            &existing.target_date,
        )?,
        target: optional_line("target", request.target.as_deref(), &existing.target)?,
        current: optional_line("current", request.current.as_deref(), &existing.current)?,
        note,
        extra: existing.extra,
    };
    let problems = check_goal(&goal);
    if let Some(problem) = problems.first() {
        return Err(CommandError::input(problem.clone()));
    }
    match index {
        Some(i) => goals.goals[i] = goal.clone(),
        None => goals.goals.push(goal.clone()),
    }
    let markdown = goals.render();
    let path = vault.path(GOALS_FILE);
    write_atomic(&path, markdown.as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;

    let mut json = goal_json(&goal);
    json["path"] = json!(GOALS_FILE);
    json["written"] = json!(true);
    json["created"] = json!(created);
    json["markdown"] = json!(markdown);
    let verb = if created { "Added" } else { "Updated" };
    Ok(Output::ok(
        json,
        format!("{verb} goal `{id}` in {}\n", path.display()),
    ))
}

/// Removes one goal by id, slug, or title.
pub fn goal_rm(vault: &Vault, query: &str) -> CommandResult {
    if query.trim().is_empty() {
        return Err(CommandError::input("goal id must not be empty"));
    }
    let mut goals = load_goals(vault)?;
    let Some(index) = goals.position(query) else {
        return Ok(Output::ok(
            json!({ "removed": false, "id": goal_slug(query), "path": GOALS_FILE }),
            format!("No goal matching `{}` to remove.\n", query.trim()),
        ));
    };
    ensure_writable(GOALS_FILE, &goals.errors)?;
    let removed = goals.goals.remove(index);
    let path = vault.path(GOALS_FILE);
    write_atomic(&path, goals.render().as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;
    Ok(Output::ok(
        json!({ "removed": true, "id": removed.id, "title": removed.title, "path": GOALS_FILE }),
        format!("Removed goal `{}` from {}\n", removed.id, path.display()),
    ))
}
