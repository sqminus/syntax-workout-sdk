//! CSV → normalized workouts → markdown and manifest rows.

use crate::error::{FieldFault, ImportError};
use crate::hash::sha256_hex;
use crate::model::{Detected, ImportOptions, ImportWarning, NormWorkout, TzWarning};
use crate::read;
use crate::time;

mod assemble;
mod group;
mod layout;
mod render;
mod rows;

pub(crate) use assemble::{assemble, manifest_exercises};
pub(crate) use layout::identify;

use group::{group_workouts, remember_assisted};
use layout::{columns, source_name, units_for};
use render::render_workout;
use rows::validate_row;

pub(crate) struct Built {
    pub norm: NormWorkout,
    pub markdown: String,
}

pub(crate) struct Outcome {
    pub detected: Detected,
    pub warnings: Vec<ImportWarning>,
    pub source_sha256: String,
    pub batch_id: String,
    pub workouts: Vec<Built>,
}

pub(crate) fn prepare(bytes: &[u8], opts: &ImportOptions) -> Result<Outcome, ImportError> {
    let table = read::read_table(bytes)?;
    let detected = identify(&table)?;
    let (weight_unit, distance_unit) = units_for(detected.layout, opts)?;
    let zone = time::require_timezone(&opts.timezone)?;
    let cols = columns(&detected.header);
    let mut faults = Vec::new();
    let mut src_rows = Vec::new();
    for record in table.records.iter().skip(1) {
        match validate_row(record, &cols, detected.layout) {
            Ok(row) => src_rows.push(row),
            Err(mut row_faults) => faults.append(&mut row_faults),
        }
    }
    if !faults.is_empty() {
        faults.sort_by(|a, b| a.line.cmp(&b.line).then(a.column.cmp(&b.column)));
        return Err(ImportError::InvalidFields { faults });
    }
    if src_rows.is_empty() {
        return Err(ImportError::NoWorkoutRows);
    }

    let mut warnings = Vec::new();
    if table.bom {
        warnings.push(ImportWarning::BomPresent);
    }
    let groups = group_workouts(&src_rows, &cols);
    let mut assisted = Vec::new();
    let mut workouts = Vec::new();
    for group in groups {
        let resolved = time::resolve(&group.local_wall, &zone)?;
        push_group_warnings(&group, &resolved, &mut warnings);
        for row in &group.rows {
            remember_assisted(&mut assisted, &row.exercise);
        }
        let end_resolved = resolve_end_time(&group, &resolved, &zone)?;
        let built = render_workout(
            &group,
            detected.layout,
            weight_unit,
            distance_unit,
            &opts.timezone,
            &resolved,
            end_resolved.as_ref(),
        )?;
        let digest = sha256_hex(built.markdown.as_bytes());
        let norm = assemble(
            &built.markdown,
            detected.layout,
            group.occurrence,
            resolved.warning.clone(),
            &built.exercises,
            digest,
        )?;
        workouts.push(Built {
            norm,
            markdown: built.markdown,
        });
    }
    if !assisted.is_empty() {
        warnings.push(ImportWarning::AssistedWeightMeaningUnconfirmed {
            exercises: assisted,
        });
    }
    let source_sha256 = sha256_hex(bytes);
    let batch_id = format!("{}-{}", source_name(detected.layout), &source_sha256[..12]);
    Ok(Outcome {
        detected,
        warnings,
        source_sha256,
        batch_id,
        workouts,
    })
}

fn push_group_warnings(
    group: &group::Group,
    resolved: &time::ResolvedTime,
    warnings: &mut Vec<ImportWarning>,
) {
    if let Some(warning) = &resolved.warning {
        warnings.push(match warning {
            TzWarning::RepeatedHour { offset } => ImportWarning::RepeatedHour {
                wall_time: group.key.date.clone(),
                offset: offset.clone(),
            },
            TzWarning::SkippedHour { shifted_to } => ImportWarning::SkippedHour {
                wall_time: group.key.date.clone(),
                shifted_to: shifted_to.clone(),
            },
        });
    }
    if group.occurrence > 1 {
        warnings.push(ImportWarning::SplitWorkout {
            wall_time: group.key.date.clone(),
            workout_name: group.key.name.clone(),
            occurrence: group.occurrence,
        });
    }
    if group.notes_differ {
        warnings.push(ImportWarning::InconsistentWorkoutNotes {
            wall_time: group.key.date.clone(),
            workout_name: group.key.name.clone(),
        });
    }
    if group.duration_differs {
        warnings.push(ImportWarning::InconsistentDuration {
            wall_time: group.key.date.clone(),
            workout_name: group.key.name.clone(),
        });
    }
}

fn resolve_end_time(
    group: &group::Group,
    resolved: &time::ResolvedTime,
    zone: &jiff::tz::TimeZone,
) -> Result<Option<time::ResolvedTime>, ImportError> {
    if group.end_local.is_empty() {
        return Ok(None);
    }
    let end_resolved = time::resolve(&group.end_local, zone)?;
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
    if end_instant < start_instant {
        return Err(ImportError::InvalidFields {
            faults: vec![FieldFault {
                line: group.rows[0].line,
                column: "end_time".into(),
                reason: "end_time is before start_time".into(),
            }],
        });
    }
    Ok(Some(end_resolved))
}
