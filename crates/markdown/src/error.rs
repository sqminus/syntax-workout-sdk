//! Error type for `.workout.md` edit commands.

use std::fmt;

use crate::model::Diagnostic;

/// Why an edit command was rejected. The document is unchanged.
#[derive(Debug, Clone, PartialEq)]
pub enum EditError {
    /// The document contains an unpreserved construct.
    ReadOnly {
        /// The constructs that made the document read-only.
        diagnostics: Vec<Diagnostic>,
    },
    /// The [`crate::ExerciseRef`] is out of range.
    UnknownExercise {
        /// Requested exercise index.
        index: usize,
        /// Number of exercises in the document.
        exercise_count: usize,
    },
    /// `set_index` is not a set of that exercise in this parse.
    UnknownSet {
        /// Exercise that was addressed.
        exercise_index: usize,
        /// Requested set index.
        set_index: usize,
        /// Number of sets in that exercise.
        set_count: usize,
    },
    /// The set has no supported set-line form.
    InvalidSet {
        /// What is wrong with the set.
        reason: String,
    },
    /// The heading date, title, or exercise name is not writable.
    InvalidHeading {
        /// What is wrong with the heading.
        reason: String,
    },
    /// `FinishWorkout` on a document with no heading and no exercise.
    NotStarted,
    /// `StartWorkout` when a heading is already present. The heading is not rewritten.
    AlreadyStarted,
    /// A metadata `status` whose value is `finished`, compared case-insensitively.
    AlreadyFinished,
    /// The write was built, then the reparse was read-only, so the source was left unchanged.
    Rejected {
        /// Why the reparse was read-only.
        reason: String,
    },
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadOnly { diagnostics } => write!(
                f,
                "document is read-only ({} unpreserved construct(s))",
                diagnostics.len()
            ),
            Self::UnknownExercise {
                index,
                exercise_count,
            } => write!(
                f,
                "exercise index {index} out of range (document has {exercise_count} exercise(s))"
            ),
            Self::UnknownSet {
                exercise_index,
                set_index,
                set_count,
            } => write!(
                f,
                "set index {set_index} out of range for exercise {exercise_index} ({set_count} set(s))"
            ),
            Self::InvalidSet { reason } => write!(f, "invalid set: {reason}"),
            Self::InvalidHeading { reason } => write!(f, "invalid heading: {reason}"),
            Self::NotStarted => write!(f, "workout has not been started"),
            Self::AlreadyStarted => write!(f, "workout already has a heading"),
            Self::AlreadyFinished => write!(f, "workout is already finished"),
            Self::Rejected { reason } => write!(f, "edit rejected after reparse: {reason}"),
        }
    }
}

impl std::error::Error for EditError {}
