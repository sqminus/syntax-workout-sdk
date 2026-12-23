//! `exercises`, `exercises add`, and `exercises rm`: the vault's exercise catalog.

use std::fmt::Write as _;
use std::fs;

use serde_json::{Value, json};

use crate::catalog::{self, CatalogDraft};
use crate::plan::collapse_ws;
use crate::vault::Vault;

use super::{CommandError, CommandResult, Output, single_line, write_atomic};

/// Lists every known exercise with sessions, last date, programs, and
/// catalog fields.
pub fn exercises(vault: &Vault) -> CommandResult {
    let catalog = catalog::load_catalog(&vault.exercises_path()).map_err(CommandError::runtime)?;
    let index = vault.index_with_catalog(&catalog);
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
            let mut obj = serde_json::Map::new();
            obj.insert("name".into(), json!(entry.canonical));
            obj.insert("sessions".into(), json!(entry.sessions));
            obj.insert("last_performed".into(), json!(entry.last_date));
            obj.insert("programs".into(), json!(entry.programs));
            obj.insert("custom".into(), json!(entry.custom));
            if let Some(id) = &entry.id {
                obj.insert("id".into(), json!(id));
            }
            if let Some(kind) = &entry.exercise_type {
                obj.insert("type".into(), json!(kind));
            }
            if let Some(primary) = &entry.primary_muscles {
                obj.insert("primary_muscles".into(), json!(primary));
            }
            if let Some(secondary) = &entry.secondary_muscles {
                obj.insert("secondary_muscles".into(), json!(secondary));
            }
            if let Some(equipment) = &entry.equipment {
                obj.insert("equipment".into(), json!(equipment));
            }
            if let Some(variants) = &entry.variants {
                obj.insert("variants".into(), json!(variants));
            }
            Value::Object(obj)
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
        let suffix = if entry.custom { "  [custom]" } else { "" };
        let _ = writeln!(
            text,
            "{:<width$}  {:>3} sessions  last {}{suffix}",
            entry.canonical,
            entry.sessions,
            entry.last_date.as_deref().unwrap_or("-"),
        );
    }
    Ok(Output::ok(
        json!({
            "count": items.len(),
            "exercises": items,
            "builtin_exercises": catalog::standard_exercises(),
        }),
        text,
    ))
}

/// Arguments of `exercises add`.
pub struct ExerciseAdd {
    /// Exercise name.
    pub name: String,
    /// Exercise type, e.g. `compound`.
    pub exercise_type: String,
    /// Primary muscles; at least one.
    pub primary_muscles: Vec<String>,
    /// Secondary muscles.
    pub secondary_muscles: Vec<String>,
    /// Equipment.
    pub equipment: Vec<String>,
    /// Replace an existing custom exercise with the same identity.
    pub update: bool,
    /// Add even when the name matches a catalog or vault exercise.
    pub force: bool,
    /// Instruction steps, in order.
    pub instructions: Vec<String>,
    /// Catalog exercise this one is a variant of.
    pub base_exercise: Option<String>,
}

fn clean_tokens(field: &str, values: &[String]) -> Result<Vec<String>, CommandError> {
    let mut out = Vec::new();
    for raw in values {
        if raw.contains(['\n', '\r']) {
            return Err(CommandError::input(format!("{field} must be single-line")));
        }
        let token = collapse_ws(raw);
        if !token.is_empty()
            && !out
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&token))
        {
            out.push(token);
        }
    }
    Ok(out)
}

fn parse_catalog_draft(request: &ExerciseAdd) -> Result<CatalogDraft, CommandError> {
    let name = single_line("name", &request.name)?;
    if name.is_empty() {
        return Err(CommandError::input("name must not be empty"));
    }
    if catalog::identifier(&name).is_empty() {
        return Err(CommandError::input(format!(
            "name `{name}` must contain at least one letter or digit"
        )));
    }
    let exercise_type = request.exercise_type.trim().to_ascii_lowercase();
    if !catalog::is_valid_type(&exercise_type) {
        return Err(CommandError::input(format!(
            "type must be one of {}, got `{}`",
            catalog::VALID_TYPES.join(", "),
            request.exercise_type.trim()
        )));
    }
    let primary_muscles = clean_tokens("primary", &request.primary_muscles)?;
    if primary_muscles.is_empty() {
        return Err(CommandError::input(
            "at least one primary muscle is required",
        ));
    }
    let instructions: Vec<String> = request
        .instructions
        .iter()
        .map(|s| single_line("instructions", s))
        .collect::<Result<_, _>>()?;
    if instructions.iter().any(String::is_empty) {
        return Err(CommandError::input(
            "instructions must not contain empty steps",
        ));
    }
    let base_exercise = request
        .base_exercise
        .as_deref()
        .map(|b| single_line("base-exercise", b))
        .transpose()?;
    if base_exercise.as_deref() == Some("") {
        return Err(CommandError::input("base-exercise must not be empty"));
    }
    Ok(CatalogDraft {
        name,
        exercise_type,
        primary_muscles,
        secondary_muscles: clean_tokens("secondary", &request.secondary_muscles)?,
        equipment: clean_tokens("equipment", &request.equipment)?,
        instructions,
        base_exercise,
    })
}

fn check_exercise_duplicates(
    vault: &Vault,
    rows: &[serde_json::Map<String, Value>],
    name: &str,
    update: bool,
    force: bool,
) -> Result<(), CommandError> {
    let key = catalog::match_key(name);
    for row in rows {
        let identity = catalog::custom_identity(row, name);
        let option = if identity && !update {
            "--update"
        } else if !identity && !force && catalog::custom_match_keys(row).any(|alias| alias == key) {
            "--force"
        } else {
            continue;
        };
        let matched = catalog::row_name(row).unwrap_or_else(|| catalog::row_identifier(row));
        return Err(CommandError::duplicate(name, &matched, option));
    }
    if !force
        && !update
        && let Some(existing) = vault.exercise_index().canonical(name)
    {
        return Err(CommandError::duplicate(
            name,
            &existing,
            "--update or --force",
        ));
    }
    Ok(())
}

/// Adds (or with `update`, replaces) a custom exercise in `exercises.json`.
pub fn exercises_add(vault: &Vault, request: ExerciseAdd) -> CommandResult {
    let draft = parse_catalog_draft(&request)?;
    if !request.force
        && let Some(matched) = catalog::standard_match(&draft.name)
    {
        return Err(CommandError::duplicate(&draft.name, matched, "--force"));
    }
    let path = vault.exercises_path();
    let _lock = lock_exercises(vault)?;
    let mut rows = catalog::load_rows(&path).map_err(CommandError::runtime)?;
    check_exercise_duplicates(vault, &rows, &draft.name, request.update, request.force)?;
    let (stored, updated) = catalog::upsert_row(&mut rows, &draft);
    let rendered = catalog::format_rows(&rows).map_err(CommandError::runtime)?;
    write_atomic(&path, rendered.as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;
    let verb = if updated { "Updated" } else { "Added" };
    let id = catalog::row_identifier(&stored);
    let text = format!("{verb} {} ({id}) in {}\n", draft.name, path.display());
    Ok(Output::ok(
        json!({
            "path": "exercises.json",
            "written": true,
            "updated": updated,
            "exercise": Value::Object(stored),
        }),
        text,
    ))
}

fn lock_exercises(vault: &Vault) -> Result<fs::File, CommandError> {
    let path = vault.path(".exercises.json.lock");
    let lock = fs::File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .and_then(|file| {
            file.lock()?;
            Ok(file)
        })
        .map_err(|err| CommandError::runtime(format!("lock {}: {err}", path.display())))?;
    Ok(lock)
}

/// Removes a custom exercise from `exercises.json`.
pub fn exercises_rm(vault: &Vault, name: &str) -> CommandResult {
    let query = single_line("name", name)?;
    if query.is_empty() {
        return Err(CommandError::input("name must not be empty"));
    }
    let path = vault.exercises_path();
    if !path.exists() {
        return Ok(Output::ok(
            json!({ "path": "exercises.json", "removed": false, "name": query }),
            "No exercises.json in this vault.\n".into(),
        ));
    }
    let _lock = lock_exercises(vault)?;
    let mut rows = catalog::load_rows(&path).map_err(CommandError::runtime)?;
    let Some((removed_id, removed_name)) = catalog::remove_rows(&mut rows, &query) else {
        return Ok(Output::ok(
            json!({ "path": "exercises.json", "removed": false, "name": query }),
            format!("No custom exercise matching `{query}` in exercises.json.\n"),
        ));
    };
    let rendered = catalog::format_rows(&rows).map_err(CommandError::runtime)?;
    write_atomic(&path, rendered.as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;
    Ok(Output::ok(
        json!({
            "path": "exercises.json",
            "removed": true,
            "id": removed_id,
            "name": removed_name,
        }),
        format!(
            "Removed {removed_name} ({removed_id}) from {}\n",
            path.display()
        ),
    ))
}
