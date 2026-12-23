//! Source-preserving parser and editor for Syntax `.workout.md` files.
//!
//! [`MarkdownDocument::parse`] never fails and never rewrites: without an
//! edit, [`MarkdownDocument::format`] returns the input byte for byte. Edit
//! commands change only the target line or insert one line:
//!
//! - [`MarkdownDocument::apply`] with [`AddSet`] appends one canonical set line;
//! - [`MarkdownDocument::edit_set`] and [`MarkdownDocument::delete_set`]
//!   replace or remove one set line;
//! - [`MarkdownDocument::start_workout`] inserts the `#` heading;
//! - [`MarkdownDocument::finish_workout`] writes `status: finished`.
//!
//! A document containing a construct listed in [`UNPRESERVED`] is
//! [`Editability::ReadOnly`]: every command is rejected and the text stays
//! byte-identical. [`plan`] and [`routine`]
//! read and render `next.md` and `programs/*.md`; [`goals`] and [`schedule`]
//! read, render, and query `goals.md` and `schedule.md`.
//!
//! This crate does not depend on `syntax-workout-core`. The SDK workout tree
//! stays separate until a conversion is shown to be lossless.
//!
//! # Example
//!
//! ```
//! use syntax_workout_markdown::{AddSet, Editability, ExerciseRef, MarkdownDocument, SetDraft};
//!
//! let source = "# 2026-03-29 Push\n\n## Bench Press\n- 80kg × 5\n";
//! let mut doc = MarkdownDocument::parse(source);
//! assert_eq!(doc.format(), source);
//! assert_eq!(doc.editability(), &Editability::Editable);
//!
//! doc.apply(AddSet {
//!     exercise: ExerciseRef(0),
//!     set: SetDraft::kg(80.0, 5).rpe(8.0),
//! })
//! .unwrap();
//!
//! let bench = &doc.exercises()[0];
//! assert_eq!(bench.name, "Bench Press");
//! assert_eq!(bench.sets.len(), 2);
//! assert!(doc.format().starts_with(source));
//! ```

pub mod date;
mod edit;
mod error;
pub mod goals;
mod grammar;
mod model;
mod parse;
pub mod plan;
pub mod routine;
pub mod schedule;

pub use edit::{AddSet, SetDraft, SetDraftKind};
pub use error::EditError;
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

    #[test]
    fn public_types_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync + 'static>() {}
        assert_send_sync::<MarkdownDocument>();
        assert_send_sync::<EditError>();
        assert_send_sync::<SetDraft>();
        assert_send_sync::<AddSet>();
        assert_send_sync::<Diagnostic>();
    }
}
