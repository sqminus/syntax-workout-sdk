//! Parse, format, and `AddSet` behavior on the `syn-n05` fixtures.

use std::fs;
use std::path::PathBuf;

use syntax_workout_markdown::{
    AddSet, EditError, Editability, ExerciseRef, MarkdownDocument, SetBody, SetDraft, SetLabel,
    SetUnit, UNPRESERVED, Unpreserved,
};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/syn-n05")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

#[test]
fn fixture_files_match_the_bytes_the_tests_read() {
    for name in [
        "push-day.workout.md",
        "duplicate-name.workout.md",
        "run-with-streams.workout.md",
        "drop-set.workout.md",
    ] {
        let from_disk = fixture(name);
        let embedded = match name {
            "push-day.workout.md" => include_str!("fixtures/syn-n05/push-day.workout.md"),
            "duplicate-name.workout.md" => {
                include_str!("fixtures/syn-n05/duplicate-name.workout.md")
            }
            "run-with-streams.workout.md" => {
                include_str!("fixtures/syn-n05/run-with-streams.workout.md")
            }
            "drop-set.workout.md" => include_str!("fixtures/syn-n05/drop-set.workout.md"),
            _ => unreachable!(),
        };
        assert_eq!(from_disk, embedded, "{name} changed on disk");
    }
}

#[test]
fn parse_and_format_push_day_are_byte_identical() {
    let original = fixture("push-day.workout.md");
    let doc = MarkdownDocument::parse(&original);
    assert!(doc.covers_source());
    assert_eq!(doc.format(), original);
    assert_eq!(
        doc.editability(),
        &Editability::Editable,
        "{:?}",
        doc.diagnostics()
    );

    let heading = doc.heading().unwrap();
    assert_eq!(heading.date.as_deref(), Some("2026-02-19"));
    assert_eq!(heading.title, "Push Day A");
    let keys: Vec<_> = doc.metadata().into_iter().map(|entry| entry.key).collect();
    assert_eq!(keys, ["bodyweight", "location", "heart_rate"]);

    let exercises = doc.exercises();
    assert_eq!(exercises.len(), 5);
    assert_eq!(exercises[0].raw_heading, "1. Bench Press");
    assert_eq!(exercises[0].name, "Bench Press");
    assert_eq!(exercises[0].sets.len(), 3);
    assert!(exercises[0].sets[0].parsed.warmup);
    assert_eq!(exercises[0].sets[1].parsed.rpe, Some(8.0));
    assert_eq!(
        exercises[0].sets[1].parsed.note.as_deref(),
        Some("felt strong")
    );
    match &exercises[1].sets[1].parsed.body {
        SetBody::Load {
            weight,
            unit,
            reps,
            unit_explicit,
        } => {
            assert_eq!(*weight, Some(185.0));
            assert_eq!(*unit, SetUnit::Lbs);
            assert!(unit_explicit);
            assert_eq!(*reps, 5);
        }
        other => panic!("{other:?}"),
    }
    match &exercises[2].sets[0].parsed.body {
        SetBody::Load {
            unit: SetUnit::Bodyweight,
            weight: None,
            reps: 12,
            ..
        } => {}
        other => panic!("{other:?}"),
    }
    match &exercises[3].sets[0].parsed.body {
        SetBody::Timed { duration } => assert_eq!(duration, "60s"),
        other => panic!("{other:?}"),
    }
    match &exercises[4].sets[0].parsed.body {
        SetBody::Cardio {
            distance,
            duration,
            load: None,
        } => {
            assert_eq!(distance, "5km");
            assert_eq!(duration, "25:00");
        }
        other => panic!("{other:?}"),
    }
    match &exercises[4].sets[3].parsed.body {
        SetBody::Labeled {
            label: SetLabel::Pace,
            value,
        } => assert_eq!(value, "5:30/km"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn add_set_inserts_one_canonical_line_and_leaves_the_rest() {
    let original = fixture("push-day.workout.md");
    let mut doc = MarkdownDocument::parse(&original);
    doc.apply(AddSet {
        exercise: ExerciseRef(1),
        set: SetDraft::kg(100.0, 3).rpe(9.0).warmup().note("last set"),
    })
    .unwrap();
    let formatted = doc.format();
    let inserted = "- 100kg × 3 @RPE9 *warmup* \"last set\"\n";
    assert_eq!(formatted.replacen(inserted, "", 1), original);
    assert_eq!(doc.exercises()[1].sets.len(), 3);
    assert_eq!(doc.exercises()[0].sets.len(), 3);
    assert!(doc.covers_source());
    assert!(!formatted.contains("\nsource: syntax\n"));
}

#[test]
fn add_set_uses_the_exercise_index_when_names_repeat() {
    let original = fixture("duplicate-name.workout.md");
    let mut doc = MarkdownDocument::parse(&original);
    assert_eq!(doc.exercises()[0].name, doc.exercises()[1].name);
    doc.apply(AddSet {
        exercise: ExerciseRef(1),
        set: SetDraft::lbs(100.0, 3),
    })
    .unwrap();
    assert_eq!(doc.format().replacen("- 100lbs × 3\n", "", 1), original);
    assert_eq!(doc.exercises()[0].sets.len(), 1);
    assert_eq!(doc.exercises()[0].sets[0].raw, "80kg × 5");
    assert_eq!(doc.exercises()[1].sets.len(), 2);
    match &doc.exercises()[1].sets[1].parsed.body {
        SetBody::Load {
            unit: SetUnit::Lbs,
            weight: Some(weight),
            reps: 3,
            ..
        } => assert_eq!(*weight, 100.0),
        other => panic!("{other:?}"),
    }
}

#[test]
fn streams_and_laps_stay_read_only_and_byte_identical() {
    let original = fixture("run-with-streams.workout.md");
    let mut doc = MarkdownDocument::parse(&original);
    assert!(doc.covers_source());
    assert_eq!(doc.format(), original);
    assert_eq!(
        doc.diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.construct)
            .collect::<Vec<_>>(),
        vec![
            Unpreserved::Streams,
            Unpreserved::Streams,
            Unpreserved::Laps
        ]
    );
    let err = doc
        .apply(AddSet {
            exercise: ExerciseRef(0),
            set: SetDraft::kg(80.0, 5),
        })
        .unwrap_err();
    assert!(matches!(err, EditError::ReadOnly { .. }));
    assert_eq!(doc.format(), original);
}

#[test]
fn drop_set_line_stays_read_only() {
    let original = fixture("drop-set.workout.md");
    let mut doc = MarkdownDocument::parse(&original);
    assert_eq!(doc.format(), original);
    assert_eq!(doc.diagnostics()[0].construct, Unpreserved::UnparsedSet);
    assert!(doc.exercises()[0].sets.is_empty());
    let err = doc
        .apply(AddSet {
            exercise: ExerciseRef(0),
            set: SetDraft::kg(80.0, 5),
        })
        .unwrap_err();
    assert!(matches!(err, EditError::ReadOnly { .. }));
    assert_eq!(doc.format(), original);
}

#[test]
fn unrecognized_lines_and_a_second_title_stay_read_only() {
    for source in [
        "# 2026-02-19 Push\n\n## Bench Press\n- 80kg × 8-12\n",
        "# 2026-02-19 Push\n\n## Bench Press\n- 80kg × 5 @RIR2\n",
        "# 2026-02-19 Push\n\n## Bench Press\n- 80% × 5\n",
        "# 2026-02-19 Push\n\n## Bench Press\n- [x] 80kg × 5\n",
        "# 2026-02-19 Push\n\n## Bench Press\n- 52min\n",
        "# Title\n# Second\n\n## Bench Press\n- 80kg × 5\n",
        "---\nnot a workout\n",
        "# 2026-02-19 Run\n\n```gpx\n<trk></trk>\n```\n",
    ] {
        let doc = MarkdownDocument::parse(source);
        assert_eq!(doc.format(), source);
        assert!(
            matches!(doc.editability(), Editability::ReadOnly { .. }),
            "{source}"
        );
    }
}

#[test]
fn format_does_not_inject_the_typescript_watermark() {
    let source = "# 2026-02-19 Push\n\nheart rate: 152bpm\n\n## Bench Press\n- 80kg × 5\n";
    let doc = MarkdownDocument::parse(source);
    assert_eq!(doc.format(), source);
    assert_eq!(doc.metadata()[0].key, "heart rate");
    assert!(!doc.format().contains("*syntax*"));
    assert!(!doc.format().contains("source:"));
}

#[test]
fn add_set_keeps_crlf_and_a_missing_final_newline() {
    let source = "# 2026-02-19 Push\r\n\r\n## Bench Press\r\n- 80kg × 5\r\n";
    let mut doc = MarkdownDocument::parse(source);
    doc.apply(AddSet {
        exercise: ExerciseRef(0),
        set: SetDraft::bodyweight(12),
    })
    .unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-02-19 Push\r\n\r\n## Bench Press\r\n- 80kg × 5\r\n- BW × 12\r\n"
    );

    let bare = "# 2026-02-19 Push\n\n## Bench Press\n- 80kg × 5";
    let mut doc = MarkdownDocument::parse(bare);
    doc.apply(AddSet {
        exercise: ExerciseRef(0),
        set: SetDraft::duration("60s"),
    })
    .unwrap();
    assert_eq!(doc.format(), format!("{bare}\n- 60s\n"));
}

#[test]
fn add_set_rejects_a_quote_in_the_note_without_writing() {
    let source = "# 2026-02-19 Push\n\n## Bench Press\n- 80kg × 5\n";
    let mut doc = MarkdownDocument::parse(source);
    let err = doc
        .apply(AddSet {
            exercise: ExerciseRef(0),
            set: SetDraft::kg(90.0, 3).note("say \"hi\""),
        })
        .unwrap_err();
    assert!(matches!(err, EditError::InvalidSet { .. }));
    assert_eq!(doc.format(), source);
    let err = doc
        .apply(AddSet {
            exercise: ExerciseRef(4),
            set: SetDraft::kg(90.0, 3),
        })
        .unwrap_err();
    assert!(matches!(
        err,
        EditError::UnknownExercise {
            index: 4,
            exercise_count: 1
        }
    ));
    assert_eq!(doc.format(), source);
}

#[test]
fn add_set_can_write_distance() {
    let source = "# 2026-02-19 Run\n\n## Running\n- 5km\n";
    let mut doc = MarkdownDocument::parse(source);
    doc.apply(AddSet {
        exercise: ExerciseRef(0),
        set: SetDraft::cardio("5 km", "25:00"),
    })
    .unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-02-19 Run\n\n## Running\n- 5km\n- 5km × 25:00\n"
    );
    assert_eq!(doc.exercises()[0].sets[1].parsed.rpe, None);
}

#[test]
fn unpreserved_catalog() {
    println!("constructs this prototype does not preserve:");
    for note in UNPRESERVED {
        println!("- {}: {}", note.id, note.reason);
    }
    assert!(UNPRESERVED.len() >= 10);
}
