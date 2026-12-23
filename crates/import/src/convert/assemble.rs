//! Rebuilding normalized workouts from markdown plus manifest rows.

use std::cell::Cell;

use syntax_workout_markdown::{Editability, MarkdownDocument, SetBody};

use crate::error::ImportError;
use crate::hash::import_id;
use crate::manifest::{ManifestExercise, ManifestRow};
use crate::model::{Layout, NormExercise, NormRow, NormSet, NormWorkout, RowRole, TzWarning};
use crate::time;

use super::group::{cell, superset_id};
use super::layout::source_name;
use super::render::{note_lines, sanitize_heading, strip_numbering};
use super::rows::{format_span, parse_human_duration, whole_u64};

// WHY: Test hook making `document_covers` fail so the rejection path in `assemble`
// can be exercised without crafting unparseable markdown.
thread_local! {
    static FORCE_UNCOVERED: Cell<bool> = const { Cell::new(false) };
}

fn document_covers(doc: &MarkdownDocument) -> bool {
    let covered = doc.covers_source();
    #[cfg(test)]
    if FORCE_UNCOVERED.with(|flag| flag.get()) {
        return false;
    }
    covered
}

pub(crate) fn assemble(
    markdown: &str,
    layout: Layout,
    occurrence: u32,
    tz_warning: Option<TzWarning>,
    exercises: &[ManifestExercise],
    md_sha256: String,
) -> Result<NormWorkout, ImportError> {
    let doc = MarkdownDocument::parse(markdown);
    if !document_covers(&doc) {
        return Err(ImportError::NotEditable {
            diagnostics: "document does not cover its source".into(),
        });
    }
    if let Editability::ReadOnly { diagnostics } = doc.editability() {
        let text = diagnostics
            .iter()
            .map(|item| format!("line {}: {}", item.line, item.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ImportError::NotEditable { diagnostics: text });
    }
    let (workout_notes_md, exercise_notes) = blockquotes(markdown)?;
    let mut flat = workout_notes_md.clone();
    for notes in &exercise_notes {
        flat.extend(notes.clone());
    }
    if flat != doc.notes() {
        return Err(ImportError::Inconsistent {
            message: "blockquote scan does not match MarkdownDocument::notes".into(),
        });
    }
    let mut meta = std::collections::BTreeMap::new();
    for entry in doc.metadata() {
        if meta.insert(entry.key, entry.value).is_some() {
            return Err(ImportError::Inconsistent {
                message: "duplicate metadata key".into(),
            });
        }
    }
    let require = |key: &str| -> Result<String, ImportError> {
        meta.get(key)
            .cloned()
            .ok_or_else(|| ImportError::Inconsistent {
                message: format!("missing metadata {key}"),
            })
    };
    let started_at = require("started_at")?;
    let timezone = require("timezone")?;
    let source = require("source")?;
    let import_id_md = require("import_id")?;
    let status = require("status")?;
    let hevy = matches!(layout, Layout::Hevy { .. });
    let expected_source = source_name(layout);
    if source != expected_source {
        return Err(ImportError::Inconsistent {
            message: format!("source is {source}"),
        });
    }
    if status != "finished" {
        return Err(ImportError::Inconsistent {
            message: format!("status is {status}"),
        });
    }
    let duration_md = meta.get("duration").cloned();
    let ended_at = meta.get("ended_at").cloned();
    if hevy && ended_at.is_none() {
        return Err(ImportError::Inconsistent {
            message: "missing metadata ended_at".into(),
        });
    }
    if !hevy && ended_at.is_some() {
        return Err(ImportError::Inconsistent {
            message: "unexpected metadata ended_at".into(),
        });
    }
    let hybrid = match meta.get("type").map(String::as_str) {
        None => false,
        Some("hybrid") => true,
        Some(other) => {
            return Err(ImportError::Inconsistent {
                message: format!("unexpected type {other}"),
            });
        }
    };
    for key in meta.keys() {
        if !matches!(
            key.as_str(),
            "started_at"
                | "ended_at"
                | "timezone"
                | "duration"
                | "source"
                | "import_id"
                | "status"
                | "type"
        ) {
            return Err(ImportError::Inconsistent {
                message: format!("unexpected metadata {key}"),
            });
        }
    }
    let heading = doc.heading().ok_or_else(|| ImportError::Inconsistent {
        message: "missing workout heading".into(),
    })?;
    let title_date = heading.date.ok_or_else(|| ImportError::Inconsistent {
        message: "heading has no date".into(),
    })?;
    let first_cells = exercises
        .first()
        .and_then(|exercise| exercise.rows.first())
        .map(|row| &row.cells)
        .ok_or_else(|| ImportError::Inconsistent {
            message: "workout has no rows".into(),
        })?;
    let raw_started_at = if hevy {
        cell(first_cells, "start_time").to_string()
    } else {
        cell(first_cells, "Date").to_string()
    };
    let workout_name = if hevy {
        cell(first_cells, "title").to_string()
    } else {
        cell(first_cells, "Workout Name").to_string()
    };
    let workout_number = first_cells
        .iter()
        .find(|cell| cell.column == "Workout #")
        .map(|cell| cell.raw.clone());
    let raw_duration = first_cells
        .iter()
        .find(|cell| cell.column == "Duration" || cell.column == "Duration (sec)")
        .map(|cell| cell.raw.clone())
        .unwrap_or_default();
    let workout_notes_raw = if hevy {
        cell(first_cells, "description").to_string()
    } else {
        cell(first_cells, "Workout Notes").to_string()
    };
    let local_wall = if hevy {
        time::canonical_wall(time::parse_hevy_wall(&raw_started_at).ok_or_else(|| {
            ImportError::Inconsistent {
                message: format!("start_time {raw_started_at} is not a Hevy date"),
            }
        })?)
    } else {
        raw_started_at.clone()
    };
    if title_date != local_wall[..10] {
        return Err(ImportError::Inconsistent {
            message: format!("title date {title_date} does not match {local_wall}"),
        });
    }
    if heading.title != sanitize_heading(&workout_name) {
        return Err(ImportError::Inconsistent {
            message: "title does not match the sanitized workout name".into(),
        });
    }
    let zone = time::require_timezone(&timezone)?;
    let resolved = time::resolve(&local_wall, &zone)?;
    if resolved.started_at != started_at {
        return Err(ImportError::Inconsistent {
            message: format!(
                "started_at {started_at} does not match {}",
                resolved.started_at
            ),
        });
    }
    if resolved.warning != tz_warning {
        return Err(ImportError::Inconsistent {
            message: "timezone warning does not match the resolved instant".into(),
        });
    }
    let expected_id = import_id(expected_source, &raw_started_at, &workout_name, occurrence);
    if import_id_md != expected_id {
        return Err(ImportError::Inconsistent {
            message: format!("import_id {import_id_md} does not match {expected_id}"),
        });
    }
    let expected_duration = if hevy {
        let end_raw = cell(first_cells, "end_time");
        let end_local = time::canonical_wall(time::parse_hevy_wall(end_raw).ok_or_else(|| {
            ImportError::Inconsistent {
                message: format!("end_time {end_raw} is not a Hevy date"),
            }
        })?);
        let end_resolved = time::resolve(&end_local, &zone)?;
        if ended_at.as_deref() != Some(end_resolved.started_at.as_str()) {
            return Err(ImportError::Inconsistent {
                message: "ended_at does not match end_time".into(),
            });
        }
        let start_instant: jiff::Timestamp =
            resolved
                .started_at
                .parse()
                .map_err(|err| ImportError::Inconsistent {
                    message: format!("started_at is not an instant: {err}"),
                })?;
        let end_instant: jiff::Timestamp =
            end_resolved
                .started_at
                .parse()
                .map_err(|err| ImportError::Inconsistent {
                    message: format!("ended_at is not an instant: {err}"),
                })?;
        let seconds = end_instant.as_second() - start_instant.as_second();
        if seconds < 0 {
            return Err(ImportError::Inconsistent {
                message: "end_time is before start_time".into(),
            });
        }
        Some(format_span(seconds as u64))
    } else {
        match layout {
            Layout::StrongC => whole_u64(&raw_duration).map(format_span),
            _ => parse_human_duration(&raw_duration).map(format_span),
        }
    };
    if duration_md != expected_duration {
        return Err(ImportError::Inconsistent {
            message: format!("duration {duration_md:?} does not match {expected_duration:?}"),
        });
    }
    if note_lines(&workout_notes_raw) != workout_notes_md {
        return Err(ImportError::Inconsistent {
            message: "workout notes do not match the manifest text".into(),
        });
    }
    let parsed = doc.exercises();
    if parsed.len() != exercises.len() || exercise_notes.len() != exercises.len() {
        return Err(ImportError::Inconsistent {
            message: format!(
                "markdown has {} exercises, manifest has {}",
                parsed.len(),
                exercises.len()
            ),
        });
    }
    let mut norm_exercises = Vec::new();
    let mut saw_strength = false;
    let mut saw_distance = false;
    for (index, (spec, parsed_exercise)) in exercises.iter().zip(parsed.iter()).enumerate() {
        let name_column = if hevy {
            "exercise_title"
        } else {
            "Exercise Name"
        };
        let name_original = spec
            .rows
            .first()
            .map(|row| cell(&row.cells, name_column).to_string())
            .unwrap_or_default();
        if parsed_exercise.raw_heading != sanitize_heading(&name_original) {
            return Err(ImportError::Inconsistent {
                message: format!(
                    "exercise heading {} does not match {}",
                    parsed_exercise.raw_heading, name_original
                ),
            });
        }
        if parsed_exercise.name != strip_numbering(&parsed_exercise.raw_heading) {
            return Err(ImportError::Inconsistent {
                message: "exercise view does not match the numbering strip".into(),
            });
        }
        let mut set_cursor = 0usize;
        let mut rows = Vec::new();
        for spec_row in &spec.rows {
            if spec_row.exercise_index != index {
                return Err(ImportError::Inconsistent {
                    message: "exercise_index does not match the manifest nesting".into(),
                });
            }
            match spec_row.role {
                RowRole::Set | RowRole::MdPartial => {
                    let md_set = parsed_exercise.sets.get(set_cursor).ok_or_else(|| {
                        ImportError::Inconsistent {
                            message: "manifest has more sets than the markdown".into(),
                        }
                    })?;
                    if spec_row.set_index != Some(set_cursor) {
                        return Err(ImportError::Inconsistent {
                            message: "set_index is not the markdown set order".into(),
                        });
                    }
                    let kind = spec_row.set_kind.ok_or_else(|| ImportError::Inconsistent {
                        message: "set row is missing a set kind".into(),
                    })?;
                    if (spec_row.role == RowRole::MdPartial) != spec_row.md_partial {
                        return Err(ImportError::Inconsistent {
                            message: "md_partial flag does not match the row role".into(),
                        });
                    }
                    match &md_set.parsed.body {
                        SetBody::Load { .. } => saw_strength = true,
                        SetBody::Distance { .. } | SetBody::Cardio { .. } => saw_distance = true,
                        _ => {}
                    }
                    rows.push(NormRow::Set(NormSet {
                        raw_line: md_set.raw.clone(),
                        parsed: md_set.parsed.clone(),
                        kind,
                        md_partial: spec_row.md_partial,
                        source_line: spec_row.line,
                        set_order: spec_row.set_order.clone().unwrap_or_default(),
                        cells: spec_row.cells.clone(),
                    }));
                    set_cursor += 1;
                }
                RowRole::EmptySet => rows.push(NormRow::EmptySet {
                    source_line: spec_row.line,
                    set_order: spec_row.set_order.clone().unwrap_or_default(),
                    cells: spec_row.cells.clone(),
                }),
                RowRole::RestTimer => rows.push(NormRow::RestTimer {
                    source_line: spec_row.line,
                    seconds_raw: cell(&spec_row.cells, "Seconds").to_string(),
                    cells: spec_row.cells.clone(),
                }),
                RowRole::ExerciseNote => rows.push(NormRow::ExerciseNote {
                    source_line: spec_row.line,
                    text: cell(&spec_row.cells, "Notes").to_string(),
                    cells: spec_row.cells.clone(),
                }),
                RowRole::Unwritten => rows.push(NormRow::Unwritten {
                    source_line: spec_row.line,
                    set_order: spec_row.set_order.clone().unwrap_or_default(),
                    cells: spec_row.cells.clone(),
                }),
            }
        }
        if set_cursor != parsed_exercise.sets.len() {
            return Err(ImportError::Inconsistent {
                message: "markdown has a set the manifest did not record".into(),
            });
        }
        norm_exercises.push(NormExercise {
            name_original,
            name_heading: parsed_exercise.raw_heading.clone(),
            name_view: parsed_exercise.name.clone(),
            notes_md: exercise_notes[index].clone(),
            rows,
        });
    }
    if hybrid != (saw_strength && saw_distance) {
        return Err(ImportError::Inconsistent {
            message: "type: hybrid does not match the sets".into(),
        });
    }
    let duration_minutes_floor = duration_md.as_deref().map(floor_minutes).transpose()?;
    Ok(NormWorkout {
        import_id: import_id_md,
        occurrence,
        layout,
        raw_started_at,
        local_wall,
        started_at,
        ended_at,
        utc: resolved.utc,
        timezone,
        tz_warning,
        workout_name,
        title_date,
        title: heading.title,
        workout_number,
        raw_duration,
        duration_md,
        duration_minutes_floor,
        status,
        hybrid,
        workout_notes_raw,
        workout_notes_md,
        exercises: norm_exercises,
        md_sha256,
    })
}

fn floor_minutes(duration_md: &str) -> Result<u64, ImportError> {
    if let Some(minutes) = duration_md.strip_suffix("min") {
        return minutes.parse().map_err(|_| ImportError::Inconsistent {
            message: format!("bad duration {duration_md}"),
        });
    }
    if let Some(seconds) = duration_md.strip_suffix('s') {
        let seconds: u64 = seconds.parse().map_err(|_| ImportError::Inconsistent {
            message: format!("bad duration {duration_md}"),
        })?;
        return Ok(seconds / 60);
    }
    Err(ImportError::Inconsistent {
        message: format!("bad duration {duration_md}"),
    })
}

fn blockquotes(source: &str) -> Result<(Vec<String>, Vec<Vec<String>>), ImportError> {
    let mut workout = Vec::new();
    let mut exercises: Vec<Vec<String>> = Vec::new();
    let mut current: Option<usize> = None;
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("## ") {
            if rest.is_empty() {
                return Err(ImportError::NotEditable {
                    diagnostics: "empty exercise heading".into(),
                });
            }
            exercises.push(Vec::new());
            current = Some(exercises.len() - 1);
            continue;
        }
        if let Some(text) = trimmed.strip_prefix("> ") {
            let text = text.trim();
            if text.is_empty() {
                return Err(ImportError::NotEditable {
                    diagnostics: "empty blockquote".into(),
                });
            }
            if let Some(index) = current {
                exercises[index].push(text.to_string());
            } else {
                workout.push(text.to_string());
            }
        }
    }
    Ok((workout, exercises))
}

pub(crate) fn manifest_exercises(workout: &NormWorkout) -> Vec<ManifestExercise> {
    workout
        .exercises
        .iter()
        .enumerate()
        .map(|(exercise_index, exercise)| {
            let mut set_index = 0usize;
            let rows = exercise
                .rows
                .iter()
                .map(|row| {
                    let role = row.role();
                    let assigned = if matches!(role, RowRole::Set | RowRole::MdPartial) {
                        let index = set_index;
                        set_index += 1;
                        Some(index)
                    } else {
                        None
                    };
                    let (set_kind, set_order, md_partial, line, cells) = match row {
                        NormRow::Set(set) => (
                            Some(set.kind),
                            Some(set.set_order.clone()),
                            set.md_partial,
                            set.source_line,
                            set.cells.clone(),
                        ),
                        NormRow::EmptySet {
                            source_line,
                            set_order,
                            cells,
                        }
                        | NormRow::Unwritten {
                            source_line,
                            set_order,
                            cells,
                        } => (
                            None,
                            Some(set_order.clone()),
                            false,
                            *source_line,
                            cells.clone(),
                        ),
                        NormRow::RestTimer {
                            source_line, cells, ..
                        }
                        | NormRow::ExerciseNote {
                            source_line, cells, ..
                        } => (
                            None,
                            cells
                                .iter()
                                .find(|cell| cell.column == "Set Order")
                                .map(|cell| cell.raw.clone()),
                            false,
                            *source_line,
                            cells.clone(),
                        ),
                    };
                    ManifestRow {
                        line,
                        role,
                        set_kind,
                        set_order,
                        md_partial,
                        exercise_index,
                        set_index: assigned,
                        superset_id: superset_id(&cells),
                        cells,
                    }
                })
                .collect();
            ManifestExercise { rows }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::FORCE_UNCOVERED;
    use crate::ImportError;
    use crate::model::{DistUnit, ImportOptions, VaultIndex, WeightUnit};
    use crate::plan;

    #[test]
    fn uncovered_source_is_rejected_by_assemble() {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                FORCE_UNCOVERED.with(|flag| flag.set(false));
            }
        }
        let _reset = Reset;
        FORCE_UNCOVERED.with(|flag| flag.set(true));
        let csv = b"Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n\
            2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,\n";
        let err = plan(
            csv,
            &ImportOptions::new("UTC")
                .weight_unit(WeightUnit::Kg)
                .distance_unit(DistUnit::M),
            &VaultIndex::default(),
        )
        .unwrap_err();
        match err {
            ImportError::NotEditable { diagnostics } => {
                assert!(
                    diagnostics.contains("does not cover its source"),
                    "{diagnostics}"
                );
            }
            other => panic!("expected the covers_source gate, got {other}"),
        }
    }
}
