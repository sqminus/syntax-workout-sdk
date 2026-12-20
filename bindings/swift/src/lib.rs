//! Narrow value API over the source-preserving Markdown prototype.
//!
//! Swift and Kotlin receive owned records and enums through UniFFI.
//! `parse_document` and `apply_command` take a markdown string and return a
//! new value. Heading edits and plan/routine operations also work on values,
//! as do `goals.md` and `schedule.md` (`read_goals`, `write_goals`,
//! `read_schedule`, `write_schedule`, `query_schedule`, `next_planned_entry`).
//! File I/O stays outside the boundary.
//!
//! [`BoundaryError`] separates three outcomes:
//! - [`BoundaryError::UnsupportedSyntax`]: the file contains a construct this
//!   prototype will not edit (`EditError::ReadOnly`).
//! - [`BoundaryError::Validation`]: the command itself is rejected.
//! - [`BoundaryError::InternalFailure`]: a Rust panic was caught here. The
//!   panic does not leave this function.
//!
//! `StartWorkout`, `AddSet`, `EditSet`, `DeleteSet`, and `FinishWorkout` are
//! implemented. A read-only document returns `unsupported_syntax`. A command
//! that does not apply returns `validation`. Semantics are in
//! `evidence/SYN-N37/commands.md`.

#![expect(
    missing_docs,
    reason = "UniFFI copies Rust doc comments into byte-checked generated Swift; records mirror syntax-workout-markdown"
)]

mod planning;
mod report;

pub use planning::{
    GoalRecord, GoalStatusView, GoalsView, IssueRecord, ScheduleEntryRecord, ScheduleStatusView,
    ScheduleView, goal_slug, next_planned_entry, query_schedule, read_goals, read_schedule,
    reschedule_entry, write_goals, write_schedule,
};
pub use report::comparison_report;

use syntax_workout_markdown::plan::{Plan, collapse_ws, parse_spec};
use syntax_workout_markdown::routine;
use syntax_workout_markdown::{
    AddSet, CardioLoad, EditError, Editability, ExerciseRef, MarkdownDocument, MassUnit, SetBody,
    SetDraft, SetLabel, SetUnit, Unpreserved,
};

uniffi::setup_scaffolding!("syntax_workout_uniffi");

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum EditabilityView {
    Editable,
    ReadOnly,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum MassUnitSpec {
    Kg,
    Lbs,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SetUnitView {
    Kg,
    Lbs,
    Bodyweight,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SetLabelView {
    Distance,
    Pace,
    Target,
    Time,
    Duration,
}

/// Mass on a distance × time set. Absent when the line has no `@<number>kg|lbs`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct CardioLoadView {
    pub weight: f64,
    pub unit: MassUnitSpec,
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum SetBodyView {
    Load {
        weight: Option<f64>,
        unit: SetUnitView,
        unit_explicit: bool,
        reps: u32,
    },
    Timed {
        duration: String,
    },
    Distance {
        distance: String,
    },
    Cardio {
        distance: String,
        duration: String,
        load: Option<CardioLoadView>,
    },
    Labeled {
        label: SetLabelView,
        value: String,
    },
}

/// One set to write. Fields match `SetDraft`. Absent measures stay `None`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SetSpec {
    pub weight: Option<f64>,
    pub unit: Option<MassUnitSpec>,
    pub bodyweight: bool,
    pub reps: Option<u32>,
    pub rpe: Option<f64>,
    pub warmup: bool,
    pub note: Option<String>,
    pub duration: Option<String>,
    pub distance: Option<String>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DiagnosticRecord {
    pub line: u32,
    pub construct: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HeadingView {
    pub date: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct MetadataRecord {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SetRecord {
    pub index: u32,
    pub raw: String,
    pub warmup: bool,
    pub note: Option<String>,
    pub rpe: Option<f64>,
    pub body: SetBodyView,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ExerciseRecord {
    pub index: u32,
    pub level: u8,
    pub raw_heading: String,
    pub name: String,
    pub sets: Vec<SetRecord>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct DocumentView {
    pub formatted: String,
    pub editability: EditabilityView,
    pub diagnostics: Vec<DiagnosticRecord>,
    pub heading: Option<HeadingView>,
    pub metadata: Vec<MetadataRecord>,
    pub exercises: Vec<ExerciseRecord>,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ApplyResult {
    pub candidate_markdown: String,
    pub view: DocumentView,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlanExercise {
    pub name: String,
    pub target: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlanView {
    pub title: Option<String>,
    pub note: Option<String>,
    pub scheduled: Option<String>,
    pub exercises: Vec<PlanExercise>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RoutineWrite {
    pub slug: String,
    pub markdown: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum HeadingEdit {
    AppendExercises {
        names: Vec<String>,
    },
    RenameExercise {
        exercise_index: u32,
        name: String,
    },
    RemoveEmptyExercise {
        exercise_index: u32,
    },
    RenameWorkout {
        title: String,
    },
    /// Add elapsed seconds when duration metadata is absent.
    SetDuration {
        seconds: u32,
    },
}

#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum WorkoutCommand {
    StartWorkout {
        title: Option<String>,
        date: Option<String>,
    },
    AddSet {
        exercise_index: u32,
        draft: SetSpec,
    },
    EditSet {
        exercise_index: u32,
        set_index: u32,
        draft: SetSpec,
    },
    DeleteSet {
        exercise_index: u32,
        set_index: u32,
    },
    FinishWorkout,
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum BoundaryError {
    #[error("unsupported syntax")]
    UnsupportedSyntax { diagnostics: Vec<DiagnosticRecord> },
    #[error("validation failed: {code}: {message}")]
    Validation { code: String, message: String },
    #[error("internal failure: {message}")]
    InternalFailure { message: String },
}

#[uniffi::export]
pub fn parse_document(markdown: String) -> Result<DocumentView, BoundaryError> {
    catch_boundary(move || document_view(&MarkdownDocument::parse(&markdown)))
}

#[uniffi::export]
pub fn apply_command(
    markdown: String,
    command: WorkoutCommand,
) -> Result<ApplyResult, BoundaryError> {
    catch_boundary(move || apply_command_inner(markdown, command))
}

/// Read the title, metadata, and exercises from `next.md` or a program.
#[uniffi::export]
pub fn read_plan(markdown: String) -> PlanView {
    let plan = Plan::parse(&markdown);
    PlanView {
        title: plan.title,
        note: plan.note,
        scheduled: plan.scheduled,
        exercises: plan
            .exercises
            .into_iter()
            .map(|exercise| PlanExercise {
                name: exercise.name,
                target: exercise.target,
            })
            .collect(),
    }
}

/// Return the slug and Markdown for a routine with the given exercise names.
#[uniffi::export]
pub fn write_routine(title: String, names: Vec<String>) -> Result<RoutineWrite, BoundaryError> {
    catch_boundary(move || {
        let invalid = |message: String| BoundaryError::Validation {
            code: "invalid_routine".into(),
            message,
        };
        let title = collapse_ws(&title);
        let slug = routine::slug(&title);
        if slug.is_empty() || names.is_empty() {
            return Err(invalid(
                "Enter a routine name with letters or numbers and at least one exercise.".into(),
            ));
        }
        if names.iter().any(|name| name.contains('|')) {
            return Err(invalid(
                "Routine exercise names cannot contain a vertical bar.".into(),
            ));
        }
        let exercises = names
            .iter()
            .map(|name| parse_spec(name).map_err(invalid))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(RoutineWrite {
            slug,
            markdown: routine::render(&title, &exercises, &[]),
        })
    })
}

#[uniffi::export]
pub fn edit_heading(markdown: String, edit: HeadingEdit) -> Result<ApplyResult, BoundaryError> {
    catch_boundary(move || {
        let mut document = MarkdownDocument::parse(&markdown);
        let edited = match edit {
            HeadingEdit::AppendExercises { names } => document.append_exercises(names),
            HeadingEdit::RenameExercise {
                exercise_index,
                name,
            } => document.rename_exercise(
                ExerciseRef(fit_usize(exercise_index, "exercise index")?),
                name,
            ),
            HeadingEdit::RemoveEmptyExercise { exercise_index } => document
                .remove_empty_exercise(ExerciseRef(fit_usize(exercise_index, "exercise index")?)),
            HeadingEdit::RenameWorkout { title } => document.rename_workout(title),
            HeadingEdit::SetDuration { seconds } => document.set_duration(seconds),
        };
        if let Err(error) = edited {
            return Err(map_edit_error(error)?);
        }
        apply_result(&document)
    })
}

/// Catches a panic and returns [`BoundaryError::InternalFailure`].
///
/// This is not a workout operation. The comparison test calls it to prove a
/// Rust panic stays inside the boundary.
#[uniffi::export]
pub fn probe_panic_is_internal() -> Result<(), BoundaryError> {
    catch_boundary(|| -> Result<(), BoundaryError> { panic!("boundary-probe") })
}

fn catch_boundary<T>(body: impl FnOnce() -> Result<T, BoundaryError>) -> Result<T, BoundaryError> {
    // The hook is process-global. Hold a lock so two calls cannot swap it at
    // once, and put the previous hook back before returning. The empty hook
    // keeps the panic message out of stderr; the caller receives
    // `InternalFailure` instead.
    static HOOK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = HOOK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
    std::panic::set_hook(previous);
    match caught {
        Ok(result) => result,
        Err(payload) => Err(BoundaryError::InternalFailure {
            message: panic_message(payload),
        }),
    }
}

fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    let text = if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string payload".to_string()
    };
    let text = text.replace(['\n', '\r'], " ");
    format!("panic: {text}")
}

fn apply_command_inner(
    markdown: String,
    command: WorkoutCommand,
) -> Result<ApplyResult, BoundaryError> {
    let mut document = MarkdownDocument::parse(&markdown);
    let edited = match command {
        WorkoutCommand::StartWorkout { title, date } => document.start_workout(title, date),
        WorkoutCommand::AddSet {
            exercise_index,
            draft,
        } => document.apply(AddSet {
            exercise: ExerciseRef(fit_usize(exercise_index, "exercise index")?),
            set: set_draft(draft),
        }),
        WorkoutCommand::EditSet {
            exercise_index,
            set_index,
            draft,
        } => document.edit_set(
            ExerciseRef(fit_usize(exercise_index, "exercise index")?),
            fit_usize(set_index, "set index")?,
            set_draft(draft),
        ),
        WorkoutCommand::DeleteSet {
            exercise_index,
            set_index,
        } => document.delete_set(
            ExerciseRef(fit_usize(exercise_index, "exercise index")?),
            fit_usize(set_index, "set index")?,
        ),
        WorkoutCommand::FinishWorkout => document.finish_workout(),
    };
    if let Err(error) = edited {
        return Err(map_edit_error(error)?);
    }
    apply_result(&document)
}

fn apply_result(document: &MarkdownDocument) -> Result<ApplyResult, BoundaryError> {
    let candidate_markdown = document.format().to_string();
    let view = document_view(document)?;
    Ok(ApplyResult {
        candidate_markdown,
        view,
    })
}

fn fit_usize(value: u32, what: &str) -> Result<usize, BoundaryError> {
    usize::try_from(value).map_err(|_| BoundaryError::InternalFailure {
        message: format!("{what} does not fit in usize"),
    })
}

fn map_edit_error(error: EditError) -> Result<BoundaryError, BoundaryError> {
    match error {
        EditError::ReadOnly { diagnostics } => Ok(BoundaryError::UnsupportedSyntax {
            diagnostics: diagnostics
                .into_iter()
                .map(diagnostic_record)
                .collect::<Result<Vec<_>, _>>()?,
        }),
        EditError::UnknownExercise {
            index,
            exercise_count,
        } => Ok(BoundaryError::Validation {
            code: "unknown_exercise".into(),
            message: format!(
                "unknown exercise index {index}; document has {exercise_count} exercises"
            ),
        }),
        EditError::UnknownSet {
            exercise_index,
            set_index,
            set_count,
        } => Ok(BoundaryError::Validation {
            code: "unknown_set".into(),
            message: format!(
                "unknown set index {set_index} on exercise {exercise_index}; that exercise has {set_count} sets"
            ),
        }),
        EditError::InvalidSet { reason } => Ok(BoundaryError::Validation {
            code: "invalid_set".into(),
            message: reason,
        }),
        EditError::InvalidHeading { reason } => Ok(BoundaryError::Validation {
            code: "invalid_heading".into(),
            message: reason,
        }),
        EditError::NotStarted => Ok(BoundaryError::Validation {
            code: "not_started".into(),
            message: "FinishWorkout needs a heading or an exercise".into(),
        }),
        EditError::AlreadyStarted => Ok(BoundaryError::Validation {
            code: "already_started".into(),
            message: "workout already has a heading; StartWorkout does not rewrite it".into(),
        }),
        EditError::AlreadyFinished => Ok(BoundaryError::Validation {
            code: "already_finished".into(),
            message: "workout is already finished (status: finished)".into(),
        }),
        EditError::Rejected { reason } => Ok(BoundaryError::Validation {
            code: "rejected_write".into(),
            message: reason,
        }),
    }
}

fn set_draft(spec: SetSpec) -> SetDraft {
    SetDraft {
        weight: spec.weight,
        unit: spec.unit.map(|unit| match unit {
            MassUnitSpec::Kg => MassUnit::Kg,
            MassUnitSpec::Lbs => MassUnit::Lbs,
        }),
        bodyweight: spec.bodyweight,
        reps: spec.reps,
        rpe: spec.rpe,
        warmup: spec.warmup,
        note: spec.note,
        duration: spec.duration,
        distance: spec.distance,
    }
}

fn document_view(document: &MarkdownDocument) -> Result<DocumentView, BoundaryError> {
    let mut exercises = Vec::new();
    for exercise in document.exercises() {
        let mut sets = Vec::new();
        for set in exercise.sets {
            sets.push(SetRecord {
                index: fit_u32(set.index, "set index")?,
                raw: set.raw,
                warmup: set.parsed.warmup,
                note: set.parsed.note,
                rpe: set.parsed.rpe,
                body: body_view(set.parsed.body),
            });
        }
        exercises.push(ExerciseRecord {
            index: fit_u32(exercise.index, "exercise index")?,
            level: exercise.level,
            raw_heading: exercise.raw_heading,
            name: exercise.name,
            sets,
        });
    }
    let heading = document.heading().map(|heading| HeadingView {
        date: heading.date,
        title: heading.title,
    });
    Ok(DocumentView {
        formatted: document.format().to_string(),
        editability: match document.editability() {
            Editability::Editable => EditabilityView::Editable,
            Editability::ReadOnly { .. } => EditabilityView::ReadOnly,
        },
        diagnostics: document
            .diagnostics()
            .iter()
            .cloned()
            .map(diagnostic_record)
            .collect::<Result<Vec<_>, _>>()?,
        heading,
        metadata: document
            .metadata()
            .into_iter()
            .map(|entry| MetadataRecord {
                key: entry.key,
                value: entry.value,
            })
            .collect(),
        exercises,
    })
}

fn body_view(body: SetBody) -> SetBodyView {
    match body {
        SetBody::Load {
            weight,
            unit,
            unit_explicit,
            reps,
        } => SetBodyView::Load {
            weight,
            unit: match unit {
                SetUnit::Kg => SetUnitView::Kg,
                SetUnit::Lbs => SetUnitView::Lbs,
                SetUnit::Bodyweight => SetUnitView::Bodyweight,
            },
            unit_explicit,
            reps,
        },
        SetBody::Timed { duration } => SetBodyView::Timed { duration },
        SetBody::Distance { distance } => SetBodyView::Distance { distance },
        SetBody::Cardio {
            distance,
            duration,
            load,
        } => SetBodyView::Cardio {
            distance,
            duration,
            load: load.map(|CardioLoad { weight, unit }| CardioLoadView {
                weight,
                unit: match unit {
                    MassUnit::Kg => MassUnitSpec::Kg,
                    MassUnit::Lbs => MassUnitSpec::Lbs,
                },
            }),
        },
        SetBody::Labeled { label, value } => SetBodyView::Labeled {
            label: match label {
                SetLabel::Distance => SetLabelView::Distance,
                SetLabel::Pace => SetLabelView::Pace,
                SetLabel::Target => SetLabelView::Target,
                SetLabel::Time => SetLabelView::Time,
                SetLabel::Duration => SetLabelView::Duration,
            },
            value,
        },
    }
}

fn diagnostic_record(
    diagnostic: syntax_workout_markdown::Diagnostic,
) -> Result<DiagnosticRecord, BoundaryError> {
    Ok(DiagnosticRecord {
        line: fit_u32(diagnostic.line, "diagnostic line")?,
        construct: construct_id(diagnostic.construct).to_string(),
        message: diagnostic.message,
    })
}

fn construct_id(construct: Unpreserved) -> &'static str {
    match construct {
        Unpreserved::Streams => "fenced-streams",
        Unpreserved::Laps => "fenced-laps",
        Unpreserved::OtherFence => "other-fence",
        Unpreserved::UnclosedFence => "unclosed-fence",
        Unpreserved::UnparsedSet => "unparsed-set",
        Unpreserved::UnattachedList => "unattached-list",
        Unpreserved::ExtraHeading => "extra-heading",
        Unpreserved::UnknownLine => "unknown-line",
        Unpreserved::MixedNewlines => "mixed-newlines",
    }
}

pub(crate) fn f64_bits(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}

fn fit_u32(value: usize, what: &str) -> Result<u32, BoundaryError> {
    u32::try_from(value).map_err(|_| BoundaryError::InternalFailure {
        message: format!("{what} does not fit in u32"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> String {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/markdown/tests/fixtures/syn-n05")
            .join(name);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
    }

    fn kg_reps(weight: f64, reps: u32) -> SetSpec {
        SetSpec {
            weight: Some(weight),
            unit: Some(MassUnitSpec::Kg),
            bodyweight: false,
            reps: Some(reps),
            rpe: None,
            warmup: false,
            note: None,
            duration: None,
            distance: None,
        }
    }

    #[test]
    fn panic_strategy_can_unwind() {
        let caught = std::panic::catch_unwind(|| panic!("unwind-check"));
        assert!(caught.is_err());
    }

    #[test]
    fn panic_stays_inside_the_boundary() {
        for _ in 0..2 {
            match probe_panic_is_internal() {
                Err(BoundaryError::InternalFailure { message }) => {
                    assert_eq!(message, "panic: boundary-probe");
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn parse_and_add_set_match_the_markdown_crate() {
        let original = fixture("push-day.workout.md");
        let parsed = parse_document(original.clone()).unwrap();
        let direct = MarkdownDocument::parse(&original);
        assert_eq!(parsed.formatted, direct.format());
        assert!(matches!(parsed.editability, EditabilityView::Editable));
        assert!(parsed.diagnostics.is_empty());
        assert_eq!(
            parsed.exercises.len(),
            direct.exercises().len(),
            "exercise count crossed the boundary"
        );
        assert_eq!(parsed.exercises[0].name, "Bench Press");
        assert_eq!(
            parsed.exercises[1].sets[1].raw,
            direct.exercises()[1].sets[1].raw
        );

        let mut edited = direct;
        edited
            .apply(AddSet {
                exercise: ExerciseRef(1),
                set: SetDraft::kg(100.0, 3).rpe(9.0).warmup().note("last set"),
            })
            .unwrap();
        let via_boundary = apply_command(
            original,
            WorkoutCommand::AddSet {
                exercise_index: 1,
                draft: SetSpec {
                    weight: Some(100.0),
                    unit: Some(MassUnitSpec::Kg),
                    bodyweight: false,
                    reps: Some(3),
                    rpe: Some(9.0),
                    warmup: true,
                    note: Some("last set".into()),
                    duration: None,
                    distance: None,
                },
            },
        )
        .unwrap();
        assert_eq!(via_boundary.candidate_markdown, edited.format());
        assert_eq!(via_boundary.view.formatted, edited.format());
        assert_eq!(
            via_boundary.view.exercises[1].sets.len(),
            edited.exercises()[1].sets.len()
        );
        assert_eq!(via_boundary.view.exercises[1].sets[2].rpe, Some(9.0));
    }

    #[test]
    fn read_only_add_set_is_unsupported_syntax() {
        let original = fixture("run-with-streams.workout.md");
        let parsed = parse_document(original.clone()).unwrap();
        assert!(matches!(parsed.editability, EditabilityView::ReadOnly));
        assert!(
            parsed
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.construct == "fenced-streams")
        );
        let error = apply_command(
            original.clone(),
            WorkoutCommand::AddSet {
                exercise_index: 0,
                draft: kg_reps(80.0, 5),
            },
        )
        .unwrap_err();
        match error {
            BoundaryError::UnsupportedSyntax { diagnostics } => {
                assert!(
                    diagnostics
                        .iter()
                        .any(|diagnostic| diagnostic.construct == "fenced-streams")
                );
                assert!(
                    diagnostics
                        .iter()
                        .any(|diagnostic| diagnostic.construct == "fenced-laps")
                );
            }
            other => panic!("{other:?}"),
        }
        let again = MarkdownDocument::parse(&original);
        assert_eq!(again.format(), original);
    }

    #[test]
    fn invalid_commands_are_validation_failures() {
        let original = fixture("push-day.workout.md");
        let unknown = apply_command(
            original.clone(),
            WorkoutCommand::AddSet {
                exercise_index: 9,
                draft: kg_reps(80.0, 5),
            },
        )
        .unwrap_err();
        assert!(matches!(
            unknown,
            BoundaryError::Validation { ref code, .. } if code == "unknown_exercise"
        ));

        let mut bad_duration = kg_reps(0.0, 0);
        bad_duration.weight = None;
        bad_duration.unit = None;
        bad_duration.reps = None;
        bad_duration.duration = Some("60m".into());
        let invalid = apply_command(
            original.clone(),
            WorkoutCommand::AddSet {
                exercise_index: 3,
                draft: bad_duration,
            },
        )
        .unwrap_err();
        assert!(matches!(
            invalid,
            BoundaryError::Validation { ref code, .. } if code == "invalid_set"
        ));

        let started = apply_command(
            original.clone(),
            WorkoutCommand::StartWorkout {
                title: Some("Push Day A".into()),
                date: Some("2026-02-19".into()),
            },
        )
        .unwrap_err();
        assert!(matches!(
            started,
            BoundaryError::Validation { ref code, .. } if code == "already_started"
        ));

        let bad_set = apply_command(
            original.clone(),
            WorkoutCommand::EditSet {
                exercise_index: 0,
                set_index: 9,
                draft: kg_reps(80.0, 5),
            },
        )
        .unwrap_err();
        assert!(matches!(
            bad_set,
            BoundaryError::Validation { ref code, .. } if code == "unknown_set"
        ));

        let finished = apply_command(original.clone(), WorkoutCommand::FinishWorkout).unwrap();
        assert!(finished.candidate_markdown.contains("status: finished\n"));
        assert_eq!(
            finished
                .candidate_markdown
                .replacen("status: finished\n", "", 1),
            original
        );
        let again =
            apply_command(finished.candidate_markdown, WorkoutCommand::FinishWorkout).unwrap_err();
        assert!(matches!(
            again,
            BoundaryError::Validation { ref code, .. } if code == "already_finished"
        ));
    }
}
