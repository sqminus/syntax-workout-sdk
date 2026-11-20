//! Pure Strong CSV import planning.
//!
//! [`detect`], [`normalize`], [`plan`], [`preview`], and [`project`] do not
//! touch the filesystem. [`plan`] returns the markdown, manifest, and optional
//! source copy the app should write.
//!
//! Strong layouts B, C, and D and Hevy are mapped. Re-import dedup, property
//! tests, and the CLI are SYN-N40c.
//! The crate does not depend on `syntax-workout-core` and does not change the
//! `.workout.md` grammar.

mod convert;
mod error;
mod hash;
mod manifest;
mod model;
mod read;
mod time;

pub use error::{FieldFault, ImportError};
pub use manifest::{Manifest, ManifestExercise, ManifestOptions, ManifestRow, ManifestWorkout};
pub use model::*;

use std::collections::HashSet;

use manifest::IMPORTER_VERSION;

/// Classify a CSV from its header and delimiter.
///
/// Strong B, C, and D and the four Hevy unit-column layouts return [`Detected`].
/// Strong A and any other header return an error and describe why.
pub fn detect(csv: &[u8]) -> Result<Detected, ImportError> {
    let table = read::read_table(csv)?;
    convert::identify(&table)
}

/// Normalized workouts for a Strong B, C, or D file, or a Hevy file.
pub fn normalize(csv: &[u8], opts: &ImportOptions) -> Result<Vec<NormWorkout>, ImportError> {
    Ok(convert::prepare(csv, opts)?
        .workouts
        .into_iter()
        .map(|built| built.norm)
        .collect())
}

/// Workouts, warnings, and the first and last local/UTC stamps. Writes nothing.
pub fn preview(
    csv: &[u8],
    opts: &ImportOptions,
    existing: &VaultIndex,
) -> Result<ImportPreview, ImportError> {
    let _ = existing.import_ids.len();
    let outcome = convert::prepare(csv, opts)?;
    let assisted = assisted_names(&outcome.warnings);
    let first = outcome.workouts.first().map(|built| stamp(&built.norm));
    let last = outcome.workouts.last().map(|built| stamp(&built.norm));
    let (sidecar_only_rows, md_partial_rows) = counts(&outcome);
    Ok(ImportPreview {
        detected: outcome.detected,
        warnings: outcome.warnings,
        workout_count: outcome.workouts.len(),
        sidecar_only_rows,
        md_partial_rows,
        first,
        last,
        assisted_exercises: assisted,
    })
}

/// Files to write for one import. A rejection is `Err` and contains no files.
pub fn plan(
    csv: &[u8],
    opts: &ImportOptions,
    existing: &VaultIndex,
) -> Result<ImportPlan, ImportError> {
    let outcome = convert::prepare(csv, opts)?;
    let (sidecar_only_rows, md_partial_rows) = counts(&outcome);
    let mut used: HashSet<String> = existing.workout_paths.iter().cloned().collect();
    let mut files = Vec::new();
    let mut manifest_workouts = Vec::new();
    for built in &outcome.workouts {
        let path = allocate_path(&built.norm.local_wall, &mut used);
        files.push(PlannedFile {
            relative_path: path.clone(),
            contents: built.markdown.as_bytes().to_vec(),
            kind: FileKind::Workout,
        });
        manifest_workouts.push(manifest::ManifestWorkout {
            import_id: built.norm.import_id.clone(),
            occurrence: built.norm.occurrence,
            md_path: path,
            md_sha256: built.norm.md_sha256.clone(),
            tz_warning: built.norm.tz_warning.clone(),
            exercises: convert::manifest_exercises(&built.norm),
        });
    }
    let manifest = manifest::Manifest {
        importer_version: IMPORTER_VERSION.to_string(),
        source: source_label(outcome.detected.layout).to_string(),
        layout: outcome.detected.layout.as_str().to_string(),
        delimiter: (outcome.detected.delimiter as char).to_string(),
        bom: outcome.detected.bom,
        options: manifest::ManifestOptions {
            timezone: opts.timezone.clone(),
            weight_unit: opts.weight_unit,
            distance_unit: opts.distance_unit,
            keep_source_copy: opts.keep_source_copy,
        },
        source_sha256: outcome.source_sha256.clone(),
        batch_id: outcome.batch_id.clone(),
        warnings: outcome.warnings.clone(),
        sidecar_only_rows,
        md_partial_rows,
        workouts: manifest_workouts,
    };
    let manifest_bytes =
        manifest::to_bytes(&manifest).map_err(|err| ImportError::Inconsistent {
            message: format!("manifest json: {err}"),
        })?;
    let batch = format!(".syntax/imports/{}", outcome.batch_id);
    files.push(PlannedFile {
        relative_path: format!("{batch}/manifest.json"),
        contents: manifest_bytes,
        kind: FileKind::Manifest,
    });
    if opts.keep_source_copy {
        files.push(PlannedFile {
            relative_path: format!("{batch}/source.csv"),
            contents: csv.to_vec(),
            kind: FileKind::Source,
        });
    }
    Ok(ImportPlan {
        files,
        report: ImportReport {
            layout: outcome.detected.layout,
            delimiter: outcome.detected.delimiter,
            bom: outcome.detected.bom,
            source_sha256: outcome.source_sha256,
            batch_id: outcome.batch_id,
            workout_count: outcome.workouts.len(),
            sidecar_only_rows,
            md_partial_rows,
            warnings: outcome.warnings,
            supplied_import_ids: existing.import_ids.len(),
        },
    })
}

/// Rebuild normalized workouts from planned markdown and `manifest.json`.
///
/// `source.csv` is not read. The manifest's recorded markdown sha256 must
/// match the planned markdown bytes.
pub fn project(plan: &ImportPlan) -> Result<Vec<NormWorkout>, ImportError> {
    let manifest_file = plan
        .files
        .iter()
        .find(|file| file.kind == FileKind::Manifest)
        .ok_or_else(|| ImportError::Inconsistent {
            message: "plan has no manifest".into(),
        })?;
    let manifest =
        manifest::from_bytes(&manifest_file.contents).map_err(|err| ImportError::Inconsistent {
            message: format!("manifest json: {err}"),
        })?;
    let layout = Layout::parse(&manifest.layout).ok_or_else(|| ImportError::Inconsistent {
        message: format!("unknown layout {}", manifest.layout),
    })?;
    let mut workouts = Vec::new();
    for spec in &manifest.workouts {
        let markdown = plan
            .files
            .iter()
            .find(|file| file.relative_path == spec.md_path && file.kind == FileKind::Workout)
            .ok_or_else(|| ImportError::Inconsistent {
                message: format!("plan is missing {}", spec.md_path),
            })?;
        let digest = hash::sha256_hex(&markdown.contents);
        if digest != spec.md_sha256 {
            return Err(ImportError::Inconsistent {
                message: format!("sha256 of {} does not match the manifest", spec.md_path),
            });
        }
        let text = std::str::from_utf8(&markdown.contents).map_err(|_| ImportError::NotUtf8)?;
        workouts.push(convert::assemble(
            text,
            layout,
            spec.occurrence,
            spec.tz_warning.clone(),
            &spec.exercises,
            digest,
        )?);
    }
    Ok(workouts)
}

fn counts(outcome: &convert::Outcome) -> (usize, usize) {
    let sidecar = outcome
        .workouts
        .iter()
        .map(|built| built.norm.sidecar_only_rows())
        .sum();
    let partial = outcome
        .workouts
        .iter()
        .map(|built| built.norm.md_partial_rows())
        .sum();
    (sidecar, partial)
}

fn stamp(workout: &NormWorkout) -> PreviewInstant {
    PreviewInstant {
        workout_name: workout.workout_name.clone(),
        wall_time: workout.raw_started_at.clone(),
        local: workout.started_at.clone(),
        utc: workout.utc.clone(),
    }
}

fn assisted_names(warnings: &[ImportWarning]) -> Vec<String> {
    warnings
        .iter()
        .find_map(|warning| match warning {
            ImportWarning::AssistedWeightMeaningUnconfirmed { exercises } => {
                Some(exercises.clone())
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn source_label(layout: Layout) -> &'static str {
    match layout {
        Layout::Hevy { .. } => "hevy",
        _ => "strong",
    }
}

fn allocate_path(wall: &str, used: &mut HashSet<String>) -> String {
    let date = &wall[..10];
    let hms: String = wall[11..19].chars().filter(|ch| *ch != ':').collect();
    let mut suffix = 1u32;
    loop {
        let path = if suffix == 1 {
            format!("workouts/{date}_{hms}.workout.md")
        } else {
            format!("workouts/{date}_{hms}-{suffix}.workout.md")
        };
        if used.insert(path.clone()) {
            return path;
        }
        suffix += 1;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn crate_manifest_does_not_depend_on_the_sdk_tree() {
        let manifest = include_str!("../Cargo.toml");
        assert!(
            !manifest.contains("syntax-workout-core"),
            "import must not depend on the workout tree"
        );
    }
}
