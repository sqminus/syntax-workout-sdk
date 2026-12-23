//! Plan a Strong or Hevy CSV import into Syntax `.workout.md` files.
//!
//! The library is pure: [`detect`], [`normalize`], [`preview`], [`plan`], and
//! [`project`] take bytes and return values, and never touch the filesystem.
//! [`plan`] returns the markdown files, a `manifest.json` sidecar, and an
//! optional byte-exact `source.csv` for the caller to write.
//!
//! - Strong layouts B, C, and D and the four Hevy unit-column layouts are
//!   mapped; Strong A is recognized and rejected.
//! - Wall-clock times resolve in an explicit IANA timezone, including DST
//!   folds and gaps ([`TzWarning`]).
//! - Re-import is idempotent: [`VaultIndex`] skips matching `import_id`s,
//!   reports conflicts instead of overwriting, and skips cross-source
//!   duplicates unless [`ImportOptions::import_cross_source`] is set.
//! - Any [`ImportError`] rejects the whole file.
//!
//! The `cli` feature builds the `syntax-import` binary, which does the file
//! I/O. The crate does not depend on `syntax-workout-core` and does not change
//! the `.workout.md` grammar.
//!
//! # Example
//!
//! ```
//! use syntax_workout_import::{FileKind, ImportOptions, Layout, VaultIndex, detect, plan};
//!
//! let csv = concat!(
//!     r#""Workout #";"Date";"Workout Name";"Duration (sec)";"Exercise Name";"Set Order";"#,
//!     r#""Weight (kg)";"Reps";"RPE";"Distance (meters)";"Seconds";"Notes";"Workout Notes""#,
//!     "\n",
//!     r#""1";"2024-11-28 17:36:08";"Pull";"2134";"Bent Over Row (Barbell)";"1";"#,
//!     r#""60.0";"8";"";"";"";"";"""#,
//!     "\n",
//! );
//!
//! assert_eq!(detect(csv.as_bytes())?.layout, Layout::StrongC);
//!
//! let opts = ImportOptions::new("Europe/London");
//! let planned = plan(csv.as_bytes(), &opts, &VaultIndex::default())?;
//! assert_eq!(planned.report.workout_count, 1);
//!
//! let workout = planned.files.iter().find(|f| f.kind == FileKind::Workout).unwrap();
//! let markdown = String::from_utf8(workout.contents.clone()).unwrap();
//! assert!(markdown.starts_with("# 2024-11-28 Pull\n"));
//! assert!(markdown.contains("- 60kg × 8"));
//! # Ok::<(), syntax_workout_import::ImportError>(())
//! ```

mod convert;
mod error;
mod hash;
mod manifest;
mod model;
#[cfg(test)]
mod properties;
mod read;
mod time;

pub use error::{FieldFault, ImportError};
pub use manifest::{Manifest, ManifestExercise, ManifestOptions, ManifestRow, ManifestWorkout};
pub use model::*;

use std::collections::{HashMap, HashSet};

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
    let planned = plan(csv, opts, existing)?;
    let outcome = convert::prepare(csv, opts)?;
    let assisted = assisted_names(&outcome.warnings);
    let first = outcome.workouts.first().map(|built| stamp(&built.norm));
    let last = outcome.workouts.last().map(|built| stamp(&built.norm));
    Ok(ImportPreview {
        detected: outcome.detected,
        warnings: planned.report.warnings,
        workout_count: planned.report.workout_count,
        sidecar_only_rows: planned.report.sidecar_only_rows,
        md_partial_rows: planned.report.md_partial_rows,
        already_imported: planned.report.already_imported.len(),
        conflicts: planned.report.conflicts.len(),
        cross_source_skipped: planned.report.cross_source_skipped.len(),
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
    let known = known_shas(existing);
    let mut used: HashSet<String> = existing.workout_paths.iter().cloned().collect();
    let mut files = Vec::new();
    let mut manifest_workouts = Vec::new();
    // INVARIANT: Sidecar JSON keeps the warnings from parsing. Dedup warnings stay on the
    // report, so a second plan of the same file can reproduce the first manifest.
    let manifest_warnings = outcome.warnings.clone();
    let mut warnings = outcome.warnings.clone();
    let mut already_imported = Vec::new();
    let mut conflicts = Vec::new();
    let mut workout_conflicts = 0usize;
    let mut cross_source_skipped = Vec::new();
    let mut sidecar_only_rows = 0usize;
    let mut md_partial_rows = 0usize;
    let mut manifest_sidecar_only_rows = 0usize;
    let mut manifest_md_partial_rows = 0usize;
    for built in &outcome.workouts {
        let id = &built.norm.import_id;
        let sha = &built.norm.md_sha256;
        if let Some(existing_sha) = known.get(id) {
            if existing_sha == sha {
                already_imported.push(id.clone());
                warnings.push(ImportWarning::AlreadyImported {
                    import_id: id.clone(),
                });
                if let Some(path) = indexed_path(existing, id) {
                    manifest_sidecar_only_rows += built.norm.sidecar_only_rows();
                    manifest_md_partial_rows += built.norm.md_partial_rows();
                    manifest_workouts.push(manifest_workout(built, path.to_string()));
                }
                continue;
            }
            conflicts.push(ImportConflict {
                import_id: id.clone(),
                existing_sha256: existing_sha.clone(),
                new_sha256: sha.clone(),
            });
            workout_conflicts += 1;
            warnings.push(ImportWarning::Conflict {
                import_id: id.clone(),
                existing_sha256: existing_sha.clone(),
                new_sha256: sha.clone(),
            });
            continue;
        }
        if let Some(prior) = cross_source_match(built, existing) {
            warnings.push(ImportWarning::CrossSourceDuplicate {
                import_id: id.clone(),
                existing_import_id: prior.import_id.clone(),
                name: built.norm.workout_name.clone(),
            });
            if !opts.import_cross_source {
                cross_source_skipped.push(CrossSourceSkip {
                    import_id: id.clone(),
                    existing_import_id: prior.import_id.clone(),
                    name: built.norm.workout_name.clone(),
                });
                continue;
            }
        }
        let path = allocate_path(&built.norm.local_wall, &mut used);
        files.push(PlannedFile {
            relative_path: path.clone(),
            contents: built.markdown.as_bytes().to_vec(),
            kind: FileKind::Workout,
        });
        sidecar_only_rows += built.norm.sidecar_only_rows();
        md_partial_rows += built.norm.md_partial_rows();
        manifest_sidecar_only_rows += built.norm.sidecar_only_rows();
        manifest_md_partial_rows += built.norm.md_partial_rows();
        manifest_workouts.push(manifest_workout(built, path));
    }
    if !manifest_workouts.is_empty() {
        let manifest = Manifest {
            importer_version: IMPORTER_VERSION.to_string(),
            source: source_label(outcome.detected.layout).to_string(),
            layout: outcome.detected.layout.as_str().to_string(),
            delimiter: (outcome.detected.delimiter as char).to_string(),
            bom: outcome.detected.bom,
            options: ManifestOptions {
                timezone: opts.timezone.clone(),
                weight_unit: opts.weight_unit,
                distance_unit: opts.distance_unit,
                keep_source_copy: opts.keep_source_copy,
                import_cross_source: opts.import_cross_source,
            },
            source_sha256: outcome.source_sha256.clone(),
            batch_id: outcome.batch_id.clone(),
            warnings: manifest_warnings,
            sidecar_only_rows: manifest_sidecar_only_rows,
            md_partial_rows: manifest_md_partial_rows,
            workouts: manifest_workouts,
        };
        let manifest_bytes =
            manifest::to_bytes(&manifest).map_err(|err| ImportError::Inconsistent {
                message: format!("manifest json: {err}"),
            })?;
        let batch = format!(".syntax/imports/{}", outcome.batch_id);
        place_sidecar(
            &mut files,
            &mut conflicts,
            existing,
            format!("{batch}/manifest.json"),
            manifest_bytes,
            FileKind::Manifest,
        );
        if opts.keep_source_copy {
            place_sidecar(
                &mut files,
                &mut conflicts,
                existing,
                format!("{batch}/source.csv"),
                csv.to_vec(),
                FileKind::Source,
            );
        }
    }
    Ok(ImportPlan {
        files,
        report: ImportReport {
            layout: outcome.detected.layout,
            delimiter: outcome.detected.delimiter,
            bom: outcome.detected.bom,
            source_sha256: outcome.source_sha256,
            batch_id: outcome.batch_id,
            workout_count: outcome.workouts.len()
                - already_imported.len()
                - workout_conflicts
                - cross_source_skipped.len(),
            sidecar_only_rows,
            md_partial_rows,
            warnings,
            supplied_import_ids: existing.import_ids.len(),
            already_imported,
            conflicts,
            cross_source_skipped,
        },
    })
}

fn manifest_workout(built: &convert::Built, path: String) -> ManifestWorkout {
    ManifestWorkout {
        import_id: built.norm.import_id.clone(),
        occurrence: built.norm.occurrence,
        md_path: path,
        md_sha256: built.norm.md_sha256.clone(),
        tz_warning: built.norm.tz_warning.clone(),
        exercises: convert::manifest_exercises(&built.norm),
    }
}

fn indexed_path<'a>(existing: &'a VaultIndex, import_id: &str) -> Option<&'a str> {
    existing
        .workouts
        .iter()
        .find(|workout| workout.import_id == import_id && !workout.md_path.is_empty())
        .map(|workout| workout.md_path.as_str())
}

/// Drop a sidecar that already matches, or record a conflict when it does not.
/// A conflicting sidecar stays in `files` so the writer can see it, but the
/// conflict flag tells the writer to leave every planned file unwritten.
fn place_sidecar(
    files: &mut Vec<PlannedFile>,
    conflicts: &mut Vec<ImportConflict>,
    existing: &VaultIndex,
    path: String,
    contents: Vec<u8>,
    kind: FileKind,
) {
    if let Some(prior) = existing
        .existing_files
        .iter()
        .find(|file| file.relative_path == path)
    {
        if prior.contents == contents {
            return;
        }
        conflicts.push(ImportConflict {
            import_id: path.clone(),
            existing_sha256: hash::sha256_hex(&prior.contents),
            new_sha256: hash::sha256_hex(&contents),
        });
    }
    files.push(PlannedFile {
        relative_path: path,
        contents,
        kind,
    });
}

fn known_shas(existing: &VaultIndex) -> HashMap<String, String> {
    let mut known = HashMap::new();
    for workout in &existing.workouts {
        known.insert(workout.import_id.clone(), workout.md_sha256.clone());
    }
    for (id, sha) in &existing.import_ids {
        known.insert(id.clone(), sha.clone());
    }
    known
}

fn cross_source_match<'a>(
    built: &convert::Built,
    existing: &'a VaultIndex,
) -> Option<&'a IndexedWorkout> {
    let source = source_label(built.norm.layout);
    existing.workouts.iter().find(|prior| {
        prior.source != source
            && prior.name == built.norm.workout_name
            && within_two_minutes(&prior.local_wall, &built.norm.local_wall)
    })
}

fn within_two_minutes(left: &str, right: &str) -> bool {
    if left.len() < 19 || right.len() < 19 || left[..10] != right[..10] {
        return false;
    }
    let seconds = |value: &str| -> i64 {
        let hour: i64 = value[11..13].parse().unwrap_or(0);
        let minute: i64 = value[14..16].parse().unwrap_or(0);
        let second: i64 = value[17..19].parse().unwrap_or(0);
        hour * 3600 + minute * 60 + second
    };
    (seconds(left) - seconds(right)).abs() < 120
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
