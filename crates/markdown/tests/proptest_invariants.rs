//! Property-based invariants for `syntax-workout-markdown` parsers and editors.

use proptest::prelude::*;
use syntax_workout_markdown::{
    AddSet, Editability, ExerciseRef, MarkdownDocument, SetDraft, goals, plan, schedule,
};

proptest! {
    #[test]
    fn parse_never_panics_and_preserves_bytes_for_arbitrary_utf8(input in "\\PC{0,256}") {
        let doc = MarkdownDocument::parse(&input);
        prop_assert_eq!(doc.format(), input.as_str());
        let reparsed = MarkdownDocument::parse(doc.format());
        prop_assert_eq!(reparsed.editability(), doc.editability());
        prop_assert_eq!(reparsed.diagnostics(), doc.diagnostics());
    }

    #[test]
    fn planning_parsers_never_panic_on_arbitrary_utf8(input in "\\PC{0,256}") {
        let _ = plan::Plan::parse(&input);
        let _ = goals::Goals::parse(&input);
        let _ = schedule::Schedule::parse(&input);
        let _ = syntax_workout_markdown::routine::parse_targets(&input);
    }

    #[test]
    fn add_set_keeps_valid_document_editable_and_preserves_prefix(
        weight in 1.0f64..500.0f64,
        reps in 1u32..50u32,
        rpe in 5.0f64..10.0f64,
    ) {
        let weight = (weight * 2.0).round() / 2.0;
        let rpe = (rpe * 2.0).round() / 2.0;
        let source = "# 2026-04-01 Strength\n\n## Squat\n- 100kg × 5\n";
        let mut doc = MarkdownDocument::parse(source);
        prop_assert_eq!(doc.editability(), &Editability::Editable);

        doc.apply(AddSet {
            exercise: ExerciseRef(0),
            set: SetDraft::kg(weight, reps).rpe(rpe),
        })?;

        prop_assert_eq!(doc.editability(), &Editability::Editable);
        prop_assert!(doc.format().starts_with(source));
        prop_assert_eq!(doc.exercises()[0].sets.len(), 2);
    }
}
