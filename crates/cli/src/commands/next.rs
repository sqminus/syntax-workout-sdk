//! `next show`, `next set`, and `next clear`: the planned next session in `next.md`.

use std::fmt::Write as _;
use std::fs;
use std::io;

use serde_json::json;

use crate::date::parse_date;
use crate::plan::{Plan, issue_json, plan_json};
use crate::vault::Vault;

use super::{
    CommandError, CommandResult, NormalizedExercises, Output, normalize_exercises, single_line,
    write_atomic,
};

/// Prints `next.md`.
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
    let mut json = plan_json(&plan);
    json["exists"] = json!(true);
    json["path"] = json!("next.md");
    json["errors"] = json!(plan.errors.iter().map(issue_json).collect::<Vec<_>>());
    json["warnings"] = json!(plan.warnings.iter().map(issue_json).collect::<Vec<_>>());
    json["markdown"] = json!(source);
    let mut text = source;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(Output::ok(json, text))
}

/// Arguments of `next set`.
pub struct NextSet {
    /// Session title.
    pub title: String,
    /// Optional `note:` line.
    pub note: Option<String>,
    /// Optional `scheduled:` date, `YYYY-MM-DD`.
    pub scheduled: Option<String>,
    /// Exercise specs, `Name` or `Name | Target`.
    pub exercises: Vec<String>,
}

/// Writes `next.md` atomically. Exercise names are matched to vault spellings.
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
    let NormalizedExercises {
        exercises,
        normalized,
        new_names,
        warnings,
    } = normalize_exercises(vault, &request.exercises)?;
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

    let mut json = plan_json(&plan);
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

/// Deletes `next.md` if it exists.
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
