//! Source-preserving `.workout.md` prototype (SYN-N05).
//!
//! This crate does not depend on `syntax-workout-core`. The SDK workout tree
//! stays separate until a conversion is shown to be lossless. Nothing here
//! builds a `Workout` or a `Node`.
//!
//! [`MarkdownDocument::format`] returns the current source. Parsing a file
//! and formatting it without an edit is byte-identical. [`AddSet`] inserts
//! one canonical set line. [`MarkdownDocument::edit_set`] replaces one set
//! line, [`MarkdownDocument::delete_set`] removes one, [`MarkdownDocument::start_workout`]
//! inserts a heading, and [`MarkdownDocument::finish_workout`] writes
//! `status: finished`. A distance × time set may include one trailing
//! `@<number>kg` or `@<number>lbs`. A document that contains a construct
//! listed in [`UNPRESERVED`] is read-only: the command is rejected and the
//! text stays byte-identical.
//!
//! The human-readable list is `evidence/SYN-N05/unpreserved-constructs.md`.

pub mod date;
mod edit;
mod grammar;
mod model;
mod parse;
pub mod plan;
pub mod routine;

pub use edit::{AddSet, EditError, SetDraft};
pub use model::{
    CardioLoad, Diagnostic, Editability, ExerciseRef, ExerciseView, Heading, MarkdownDocument,
    MassUnit, MetaEntry, ParsedSet, SetBody, SetLabel, SetUnit, SetView, UNPRESERVED, Unpreserved,
    UnpreservedNote,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_manifest_does_not_depend_on_the_sdk_tree() {
        let manifest = include_str!("../Cargo.toml");
        assert!(!manifest.contains("syntax-workout-core"));
    }

    #[test]
    fn unpreserved_ids_are_unique() {
        let mut ids: Vec<_> = UNPRESERVED.iter().map(|note| note.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), UNPRESERVED.len());
        for required in [
            "fenced-streams",
            "fenced-laps",
            "unparsed-set",
            "parallel-circuit",
            "set-identity",
            "formatter-normalization",
        ] {
            assert!(ids.contains(&required), "missing {required}");
        }
    }
}
