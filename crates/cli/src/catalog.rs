//! Reading, editing, and validating `<vault>/exercises.json`.
//!
//! Schema matches `SyntaxApp/Catalog/CustomExerciseStore.swift`:
//! a JSON array of objects with `id`, `name`, `type`, `primaryMuscles`,
//! `secondaryMuscles`, `equipment`, and `custom: true`. Unknown keys
//! (such as `aliases` and `variants`) are preserved on update and removal.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::LazyLock;

use serde_json::{Map, Value, json};

use crate::plan::{Issue, collapse_ws};
use crate::vault::exercise_key;

/// Accepted values of an exercise's `type`.
pub const VALID_TYPES: &[&str] = &["compound", "isolation", "cardio", "timed"];

static STANDARD: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../catalog/exercise-catalog.json"))
        .expect("embedded exercise catalog must be valid JSON")
});

static STANDARD_NAMES: LazyLock<HashMap<String, &'static str>> = LazyLock::new(|| {
    let mut names = HashMap::new();
    for row in standard_exercises() {
        let name = row["name"]
            .as_str()
            .expect("standard exercise must have a name");
        names.insert(match_key(name), name);
        if let Some(aliases) = row["aliases"].as_array() {
            for alias in aliases.iter().filter_map(Value::as_str) {
                names.insert(match_key(alias), name);
            }
        }
    }
    names
});

/// Rows of the embedded standard catalog (`catalog/exercise-catalog.json`).
pub fn standard_exercises() -> &'static [Value] {
    STANDARD["exercises"]
        .as_array()
        .expect("embedded exercise catalog must contain an exercises array")
}

/// Lowercase alphanumerics only; used for duplicate detection.
pub fn match_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect()
}

/// The standard catalog name whose name or alias has the same [`match_key`].
pub fn standard_match(name: &str) -> Option<&'static str> {
    STANDARD_NAMES.get(&match_key(name)).copied()
}

/// [`match_key`] of a custom row's name and each alias.
pub fn custom_match_keys(row: &Map<String, Value>) -> impl Iterator<Item = String> + '_ {
    row.get("name")
        .and_then(Value::as_str)
        .into_iter()
        .chain(
            row.get("aliases")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        )
        .map(match_key)
}

/// Match keys of every custom exercise in `exercises.json` at `path`;
/// empty when the file is missing or unreadable.
pub fn custom_names(path: &Path) -> HashSet<String> {
    load_rows(path)
        .unwrap_or_default()
        .iter()
        .flat_map(custom_match_keys)
        .collect()
}

/// One exercise read from `exercises.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogExercise {
    /// `id`, or empty when absent.
    pub id: String,
    /// Display name.
    pub name: String,
    /// `type`, if present.
    pub exercise_type: Option<String>,
    /// `primaryMuscles`, if present.
    pub primary_muscles: Option<Vec<String>>,
    /// `secondaryMuscles`, if present.
    pub secondary_muscles: Option<Vec<String>>,
    /// `equipment`, if present.
    pub equipment: Option<Vec<String>>,
    /// Alternative names that resolve to this exercise.
    pub aliases: Vec<String>,
    /// `variants`, if present.
    pub variants: Option<Vec<String>>,
    /// `custom`; defaults to `true`.
    pub custom: bool,
}

/// Fields written by `exercises add`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogDraft {
    /// Display name.
    pub name: String,
    /// One of [`VALID_TYPES`].
    pub exercise_type: String,
    /// Primary muscles.
    pub primary_muscles: Vec<String>,
    /// Secondary muscles.
    pub secondary_muscles: Vec<String>,
    /// Equipment.
    pub equipment: Vec<String>,
    /// Instruction steps.
    pub instructions: Vec<String>,
    /// Catalog exercise this one is a variant of.
    pub base_exercise: Option<String>,
}

/// Whether `raw` is one of [`VALID_TYPES`].
pub fn is_valid_type(raw: &str) -> bool {
    VALID_TYPES.contains(&raw)
}

/// Uses the iOS identifier format for Latin names and Unicode code points
/// when the name has no ASCII letters or digits.
pub fn identifier(name: &str) -> String {
    let mut output = String::new();
    let mut dash = false;
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            output.push(ch);
            dash = false;
        } else if !output.is_empty() && !dash {
            output.push('-');
            dash = true;
        }
    }
    if output.ends_with('-') {
        output.pop();
    }
    if output.is_empty() {
        return name
            .to_lowercase()
            .chars()
            .filter(|ch| ch.is_alphanumeric())
            .map(|ch| format!("u{:x}", u32::from(ch)))
            .collect::<Vec<_>>()
            .join("-");
    }
    output
}

/// The row's `id`, else the [`identifier`] of its name.
pub fn row_identifier(row: &Map<String, Value>) -> String {
    if let Some(id) = row
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        return id.to_string();
    }
    identifier(row.get("name").and_then(Value::as_str).unwrap_or(""))
}

/// The row's name with whitespace collapsed, if non-empty.
pub fn row_name(row: &Map<String, Value>) -> Option<String> {
    row.get("name")
        .and_then(Value::as_str)
        .map(collapse_ws)
        .filter(|s| !s.is_empty())
}

fn opt_string_list(row: &Map<String, Value>, key: &str) -> Option<Vec<String>> {
    let arr = row.get(key)?.as_array()?;
    Some(
        arr.iter()
            .filter_map(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    )
}

/// Reads catalog metadata, allowing legacy rows with incomplete metadata.
pub fn load_catalog(path: &Path) -> Result<Vec<CatalogExercise>, String> {
    let rows = load_rows(path)?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let name = row_name(row)?;
            let id = row_identifier(row);
            let exercise_type = row
                .get("type")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let primary_muscles = opt_string_list(row, "primaryMuscles");
            let secondary_muscles = opt_string_list(row, "secondaryMuscles");
            let equipment = opt_string_list(row, "equipment");
            let aliases = opt_string_list(row, "aliases").unwrap_or_default();
            let variants = opt_string_list(row, "variants");
            let custom = row.get("custom").and_then(Value::as_bool).unwrap_or(true);
            Some(CatalogExercise {
                id,
                name,
                exercise_type,
                primary_muscles,
                secondary_muscles,
                equipment,
                aliases,
                variants,
                custom,
            })
        })
        .collect())
}

/// Strict load for write commands (`exercises add`, `exercises rm`).
pub fn load_rows(path: &Path) -> Result<Vec<Map<String, Value>>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("read {}: {err}", path.display())),
    };
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|err| format!("exercises.json is not valid JSON: {err}"))?;
    let Value::Array(items) = parsed else {
        return Err("exercises.json must be a JSON array".into());
    };
    items
        .into_iter()
        .enumerate()
        .map(|(index, item)| match item {
            Value::Object(map) => Ok(map),
            _ => Err(format!(
                "exercises.json entry {index} must be a JSON object"
            )),
        })
        .collect()
}

/// Whether `query` names this row by identifier, `id`, or name.
pub fn row_matches_query(row: &Map<String, Value>, query: &str) -> bool {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return false;
    }
    let query_id = identifier(trimmed);
    if !query_id.is_empty() && row_identifier(row) == query_id {
        return true;
    }
    if row
        .get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| id.eq_ignore_ascii_case(trimmed))
    {
        return true;
    }
    let query_key = exercise_key(trimmed);
    row.get("name")
        .and_then(Value::as_str)
        .is_some_and(|name| exercise_key(name) == query_key)
}

/// Whether the row is the same exercise as `name` (same identifier or match key).
pub fn custom_identity(row: &Map<String, Value>, name: &str) -> bool {
    row_identifier(row) == identifier(name)
        || row
            .get("name")
            .and_then(Value::as_str)
            .is_some_and(|stored| match_key(stored) == match_key(name))
}

/// Inserts or merges `draft` into `rows`. Returns `(stored_object, updated_existing)`.
/// Merging overwrites the known schema fields and preserves any unknown keys.
pub fn upsert_row(
    rows: &mut Vec<Map<String, Value>>,
    draft: &CatalogDraft,
) -> (Map<String, Value>, bool) {
    let id = identifier(&draft.name);
    let mut incoming = Map::new();
    incoming.insert("custom".into(), Value::Bool(true));
    incoming.insert("equipment".into(), json!(draft.equipment));
    incoming.insert("id".into(), Value::String(id.clone()));
    incoming.insert("name".into(), Value::String(draft.name.clone()));
    incoming.insert("primaryMuscles".into(), json!(draft.primary_muscles));
    incoming.insert("secondaryMuscles".into(), json!(draft.secondary_muscles));
    incoming.insert("type".into(), Value::String(draft.exercise_type.clone()));

    if !draft.instructions.is_empty() {
        incoming.insert("instructions".into(), json!(draft.instructions));
    }
    if let Some(base) = &draft.base_exercise {
        incoming.insert("baseExercise".into(), json!(base));
    }

    let existing_index = rows
        .iter()
        .position(|row| custom_identity(row, &draft.name));

    if let Some(index) = existing_index {
        let target = &mut rows[index];
        incoming.insert("id".into(), json!(row_identifier(target)));
        for (key, value) in incoming {
            target.insert(key, value);
        }
        (target.clone(), true)
    } else {
        rows.push(incoming.clone());
        (incoming, false)
    }
}

/// Removes all rows matching `query` by `id` or `name`.
/// Returns `Some((id, name))` of the first removed row.
pub fn remove_rows(rows: &mut Vec<Map<String, Value>>, query: &str) -> Option<(String, String)> {
    let mut removed: Option<(String, String)> = None;
    rows.retain(|row| {
        if row_matches_query(row, query) {
            if removed.is_none() {
                let id = row_identifier(row);
                let name = row_name(row).unwrap_or_else(|| id.clone());
                removed = Some((id, name));
            }
            false
        } else {
            true
        }
    });
    removed
}

/// Pretty JSON with a trailing newline, as written to `exercises.json`.
pub fn format_rows(rows: &[Map<String, Value>]) -> Result<String, String> {
    let mut text = serde_json::to_string_pretty(rows)
        .map_err(|err| format!("serialize exercises.json: {err}"))?;
    text.push('\n');
    Ok(text)
}

/// Validates `<vault>/exercises.json` content for `syntax validate`.
pub fn validate_source(source: &str) -> Vec<Issue> {
    let mut errors = Vec::new();
    let parsed: Value = match serde_json::from_str(source) {
        Ok(value) => value,
        Err(err) => {
            errors.push(Issue::new(None, format!("invalid JSON: {err}")));
            return errors;
        }
    };
    let Value::Array(items) = parsed else {
        errors.push(Issue::new(None, "exercises.json must be a JSON array"));
        return errors;
    };
    for (index, item) in items.iter().enumerate() {
        let Value::Object(map) = item else {
            errors.push(Issue::new(
                None,
                format!("entry {index}: must be a JSON object"),
            ));
            continue;
        };
        let name = match map.get("name").and_then(Value::as_str).map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => {
                errors.push(Issue::new(
                    None,
                    format!("entry {index}: missing or empty `name`"),
                ));
                String::new()
            }
        };
        let label = if name.is_empty() {
            format!("entry {index}")
        } else {
            format!("entry {index} ({name})")
        };
        // WHY: Legacy entries can have no muscle metadata. New drafts still
        // require at least one primary muscle.
        if let Some(muscles) = map.get("primaryMuscles")
            && !muscles.as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|m| m.as_str().is_some_and(|s| !s.trim().is_empty()))
            })
        {
            errors.push(Issue::new(
                None,
                format!("{label}: `primaryMuscles` must be an array of non-empty strings"),
            ));
        }
        if let Some(raw_type) = map.get("type") {
            match raw_type.as_str() {
                Some(kind) if is_valid_type(kind) => {}
                _ => errors.push(Issue::new(
                    None,
                    format!("{label}: `type` must be one of {}", VALID_TYPES.join(", ")),
                )),
            }
        }
        for key in ["secondaryMuscles", "equipment"] {
            if let Some(val) = map.get(key) {
                let ok = val
                    .as_array()
                    .is_some_and(|arr| arr.iter().all(|v| v.as_str().is_some()));
                if !ok {
                    errors.push(Issue::new(
                        None,
                        format!("{label}: `{key}` must be an array of strings"),
                    ));
                }
            }
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_matches_swift_store() {
        assert_eq!(identifier("Barbell Bench Press"), "barbell-bench-press");
        assert_eq!(identifier("  Pull-ups!  "), "pull-ups");
        assert_eq!(identifier("Dumbbell 21's"), "dumbbell-21-s");
        assert_eq!(identifier("---"), "");
        assert_eq!(identifier("Café Row"), "caf-row");
    }

    #[test]
    fn upsert_merges_and_preserves_unknown_keys() {
        let mut rows: Vec<Map<String, Value>> = serde_json::from_str(
            r#"[{"id":"cable-row","name":"Cable Row","aliases":["Seated Row"],"notes":"keep me","primaryMuscles":["back"]}]"#,
        )
        .unwrap();
        let draft = CatalogDraft {
            name: "Cable Row".into(),
            exercise_type: "compound".into(),
            primary_muscles: vec!["back".into(), "lats".into()],
            secondary_muscles: vec!["biceps".into()],
            equipment: vec!["cable".into()],
            instructions: Vec::new(),
            base_exercise: None,
        };
        let (stored, updated) = upsert_row(&mut rows, &draft);
        assert!(updated);
        assert_eq!(rows.len(), 1);
        assert_eq!(stored["aliases"], json!(["Seated Row"]));
        assert_eq!(stored["notes"], json!("keep me"));
        assert_eq!(stored["primaryMuscles"], json!(["back", "lats"]));
        assert_eq!(stored["custom"], json!(true));
    }

    #[test]
    fn remove_matches_by_id_or_name_and_keeps_others() {
        let mut rows: Vec<Map<String, Value>> = serde_json::from_str(
            r#"[
                {"id":"custom-a","name":"Alpha Lift","extra":1,"primaryMuscles":["chest"]},
                {"id":"beta-lift","name":"Beta Lift","extra":2,"primaryMuscles":["back"]}
            ]"#,
        )
        .unwrap();
        let removed = remove_rows(&mut rows, "custom-a").unwrap();
        assert_eq!(removed, ("custom-a".into(), "Alpha Lift".into()));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["extra"], json!(2));

        let removed2 = remove_rows(&mut rows, "beta lift").unwrap();
        assert_eq!(removed2, ("beta-lift".into(), "Beta Lift".into()));
        assert!(rows.is_empty());
    }

    #[test]
    fn validate_catches_invalid_entries() {
        assert!(
            validate_source(r#"[{"name":"Row","type":"compound","primaryMuscles":["back"]}]"#)
                .is_empty()
        );
        assert!(!validate_source("not json").is_empty());
        assert!(!validate_source("{}").is_empty());
        assert!(!validate_source(r#"[{"name":"","primaryMuscles":["back"]}]"#).is_empty());
        assert!(!validate_source(r#"[{"name":"Row","primaryMuscles":[" "]}]"#).is_empty());
        assert!(
            !validate_source(r#"[{"name":"Row","type":"bogus","primaryMuscles":["back"]}]"#)
                .is_empty()
        );
    }
}
