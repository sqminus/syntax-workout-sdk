//! Byte-level checks for StartWorkout, EditSet, DeleteSet, and FinishWorkout.
//!
//! Each success path is compared against the original bytes: the candidate
//! differs by the target line, or by one inserted line. Failures leave the
//! source untouched. The vendored 1.0.5 parser is run on the candidates.

#![expect(clippy::expect_used, reason = "integration test helpers")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use syntax_workout_markdown::{
    AddSet, EditError, Editability, ExerciseRef, MarkdownDocument, MassUnit, SetBody, SetDraft,
    Unpreserved,
};

fn fixture(dir: &str, name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(dir)
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

fn parse(source: &str) -> MarkdownDocument {
    let doc = MarkdownDocument::parse(source);
    assert!(doc.covers_source());
    doc
}

fn assert_unchanged(doc: &MarkdownDocument, original: &str) {
    assert_eq!(doc.format(), original);
    assert!(doc.covers_source());
}

fn assert_line_swap(original: &str, edited: &str, from: &str, to: &str) {
    assert_eq!(original.replacen(from, to, 1), edited);
    assert_eq!(edited.replacen(to, from, 1), original);
    assert_eq!(
        original.matches(from).count(),
        1,
        "source line is not unique"
    );
}

#[test]
fn start_workout_writes_one_heading_line() {
    let empty = parse("");
    let mut doc = empty;
    doc.start_workout(Some("Push".into()), Some("2026-02-19".into()))
        .unwrap();
    assert_eq!(doc.format(), "# 2026-02-19 Push\n");
    assert_eq!(doc.heading().unwrap().date.as_deref(), Some("2026-02-19"));
    assert_eq!(doc.heading().unwrap().title, "Push");
    assert!(doc.covers_source());

    let mut date_only = parse("");
    date_only
        .start_workout(None, Some(" 2026-06-06 ".into()))
        .unwrap();
    assert_eq!(date_only.format(), "# 2026-06-06\n");
    assert_eq!(date_only.heading().unwrap().title, "");

    let mut title_only = parse("");
    title_only
        .start_workout(Some(" Push Day ".into()), None)
        .unwrap();
    assert_eq!(title_only.format(), "# Push Day\n");
    assert_eq!(title_only.heading().unwrap().date, None);

    let unstarted = fixture("syn-n37", "unstarted-strength.workout.md");
    let mut doc = parse(&unstarted);
    doc.start_workout(Some("Strength".into()), Some("2026-06-06".into()))
        .unwrap();
    assert_eq!(doc.format(), format!("# 2026-06-06 Strength\n{unstarted}"));
    assert_eq!(doc.exercises()[1].sets[0].raw, "100kg × 3");

    let spaced = "\n";
    let mut doc = parse(spaced);
    doc.start_workout(Some("Push".into()), Some("2026-02-19".into()))
        .unwrap();
    assert_eq!(doc.format(), "# 2026-02-19 Push\n\n");

    let crlf = "## Bench Press\r\n- 80kg × 5\r\n";
    let mut doc = parse(crlf);
    doc.start_workout(Some("Push".into()), Some("2026-02-19".into()))
        .unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-02-19 Push\r\n## Bench Press\r\n- 80kg × 5\r\n"
    );
}

#[test]
fn start_workout_rejects_a_bad_heading_and_an_existing_one() {
    let push = fixture("syn-n05", "push-day.workout.md");
    let mut doc = parse(&push);
    let err = doc
        .start_workout(Some("Other".into()), Some("2026-01-01".into()))
        .unwrap_err();
    assert_eq!(err, EditError::AlreadyStarted);
    assert_unchanged(&doc, &push);

    for (title, date) in [
        (None, None),
        (Some("   ".into()), Some("  ".into())),
        (Some("Push".into()), Some("yesterday".into())),
        (Some("Push".into()), Some("2026-2-19".into())),
        (Some("line\nbreak".into()), Some("2026-02-19".into())),
    ] {
        let mut doc = parse("");
        let err = doc.start_workout(title, date).unwrap_err();
        assert!(matches!(err, EditError::InvalidHeading { .. }), "{err:?}");
        assert_eq!(doc.format(), "");
    }

    let drop_set = fixture("syn-n05", "drop-set.workout.md");
    let mut doc = parse(&drop_set);
    let err = doc
        .start_workout(Some("Push".into()), Some("2026-02-19".into()))
        .unwrap_err();
    assert!(matches!(err, EditError::ReadOnly { .. }));
    assert_unchanged(&doc, &drop_set);
}

#[test]
fn edit_set_replaces_one_strength_line() {
    let added = fixture(
        "syn-n03/syntax-app/fixtures/vault/workouts",
        "set-lifecycle-added.workout.md",
    );
    let edited = fixture(
        "syn-n03/syntax-app/fixtures/vault/workouts",
        "set-lifecycle-edited.workout.md",
    );
    let mut doc = parse(&added);
    doc.edit_set(ExerciseRef(0), 0, SetDraft::kg(60.0, 6).note("edited"))
        .unwrap();
    assert_eq!(doc.format(), edited);
    assert_line_swap(
        &added,
        doc.format(),
        "- 60kg × 5\n",
        "- 60kg × 6 \"edited\"\n",
    );
    assert!(doc.covers_source());

    let push = fixture("syn-n05", "push-day.workout.md");
    let mut doc = parse(&push);
    doc.edit_set(
        ExerciseRef(0),
        1,
        SetDraft::kg(82.5, 5).rpe(8.5).note("felt strong"),
    )
    .unwrap();
    assert_line_swap(
        &push,
        doc.format(),
        "- 80kg × 5 @RPE8 \"felt strong\"\n",
        "- 82.5kg × 5 @RPE8.5 \"felt strong\"\n",
    );
    assert_eq!(doc.exercises()[0].sets[0].raw, "40kg × 10 *warmup*");
    assert_eq!(doc.exercises()[1].sets[1].raw, "185lbs × 5");

    let units = fixture(
        "syn-n03/syntax-app/fixtures/vault/workouts",
        "units-kg-lbs-bodyweight.workout.md",
    );
    let mut doc = parse(&units);
    doc.edit_set(ExerciseRef(1), 0, SetDraft::bodyweight(10))
        .unwrap();
    assert_line_swap(&units, doc.format(), "- BW × 8\n", "- BW × 10\n");
    assert!(doc.format().contains("- 135lbs × 5\n"));

    let duplicates = fixture("syn-n05", "duplicate-name.workout.md");
    let mut doc = parse(&duplicates);
    doc.edit_set(ExerciseRef(1), 0, SetDraft::kg(60.0, 10))
        .unwrap();
    assert_line_swap(&duplicates, doc.format(), "- 60kg × 8\n", "- 60kg × 10\n");
    assert_eq!(doc.exercises()[0].sets[0].raw, "80kg × 5");
    assert_eq!(doc.exercises()[1].sets[0].raw, "60kg × 10");
}

#[test]
fn edit_set_keeps_indentation_and_crlf() {
    let source = "## Bench Press\n  - 80kg × 5\n\t- 70 × 3\n";
    let mut doc = parse(source);
    doc.edit_set(ExerciseRef(0), 0, SetDraft::kg(90.0, 3))
        .unwrap();
    assert_eq!(doc.format(), "## Bench Press\n  - 90kg × 3\n\t- 70 × 3\n");
    doc.edit_set(ExerciseRef(0), 1, SetDraft::kg(75.0, 4))
        .unwrap();
    assert_eq!(doc.format(), "## Bench Press\n  - 90kg × 3\n\t- 75kg × 4\n");

    let crlf = "# 2026-02-19 Push\r\n\r\n## Bench Press\r\n- 80kg × 5\r\n- 60kg × 5\r\n";
    let mut doc = parse(crlf);
    doc.edit_set(ExerciseRef(0), 1, SetDraft::kg(70.0, 4))
        .unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-02-19 Push\r\n\r\n## Bench Press\r\n- 80kg × 5\r\n- 70kg × 4\r\n"
    );
}

#[test]
fn edit_set_rewrites_a_loaded_distance_line() {
    let hybrid = fixture("syn-n29", "hybrid-half-sim.workout.md");
    let mut doc = parse(&hybrid);
    doc.edit_set(
        ExerciseRef(2),
        0,
        SetDraft::loaded_cardio("50m", "2:40", MassUnit::Kg, 160.0),
    )
    .unwrap();
    assert_line_swap(
        &hybrid,
        doc.format(),
        "- 50m × 2:40 @152kg\n",
        "- 50m × 2:40 @160kg\n",
    );
    assert_eq!(
        doc.exercises()[2].sets[1].raw,
        "50m × 2:40 @152kg @RPE8 *warmup* \"opener\""
    );
    match &doc.exercises()[2].sets[0].parsed.body {
        SetBody::Cardio {
            distance,
            duration,
            load: Some(load),
        } => {
            assert_eq!(distance, "50m");
            assert_eq!(duration, "2:40");
            assert_eq!(load.weight, 160.0);
            assert_eq!(load.unit, MassUnit::Kg);
        }
        other => panic!("{other:?}"),
    }

    doc.edit_set(
        ExerciseRef(4),
        0,
        SetDraft::loaded_cardio("200m", "1:55", MassUnit::Kg, 50.0).note("2×24kg"),
    )
    .unwrap();
    assert!(doc.format().contains("- 200m × 1:55 @50kg \"2×24kg\"\n"));
    assert!(doc.format().contains("type: hybrid\n"));
    assert_eq!(
        doc.exercises()[4].sets[0].parsed.note.as_deref(),
        Some("2×24kg")
    );

    let lbs = fixture("syn-n29", "sled-push-lbs.workout.md");
    let mut doc = parse(&lbs);
    doc.edit_set(
        ExerciseRef(0),
        1,
        SetDraft::loaded_cardio("25m", "0:45", MassUnit::Lbs, 300.0)
            .rpe(9.0)
            .warmup()
            .note("first push"),
    )
    .unwrap();
    assert_eq!(
        doc.format(),
        lbs,
        "rewriting the same draft keeps the bytes"
    );

    doc.edit_set(
        ExerciseRef(0),
        0,
        SetDraft::loaded_cardio("25m", "0:50", MassUnit::Lbs, 275.0),
    )
    .unwrap();
    assert_line_swap(
        &lbs,
        doc.format(),
        "- 25m × 0:45 @300lbs\n",
        "- 25m × 0:50 @275lbs\n",
    );
}

#[test]
fn edit_and_delete_reject_bad_indexes_without_writing() {
    let push = fixture("syn-n05", "push-day.workout.md");
    let mut doc = parse(&push);
    let err = doc
        .edit_set(ExerciseRef(9), 0, SetDraft::kg(80.0, 5))
        .unwrap_err();
    assert_eq!(
        err,
        EditError::UnknownExercise {
            index: 9,
            exercise_count: 5
        }
    );
    assert_unchanged(&doc, &push);

    let err = doc
        .edit_set(ExerciseRef(0), 3, SetDraft::kg(80.0, 5))
        .unwrap_err();
    assert_eq!(
        err,
        EditError::UnknownSet {
            exercise_index: 0,
            set_index: 3,
            set_count: 3
        }
    );
    assert_unchanged(&doc, &push);

    let err = doc
        .edit_set(ExerciseRef(3), 0, SetDraft::duration("60m"))
        .unwrap_err();
    assert!(matches!(err, EditError::InvalidSet { .. }));
    assert_unchanged(&doc, &push);

    let err = doc.delete_set(ExerciseRef(9), 0).unwrap_err();
    assert!(matches!(err, EditError::UnknownExercise { .. }));
    let err = doc.delete_set(ExerciseRef(2), 4).unwrap_err();
    assert_eq!(
        err,
        EditError::UnknownSet {
            exercise_index: 2,
            set_index: 4,
            set_count: 1
        }
    );
    assert_unchanged(&doc, &push);
}

#[test]
fn delete_set_removes_one_line() {
    let added = fixture(
        "syn-n03/syntax-app/fixtures/vault/workouts",
        "set-lifecycle-added.workout.md",
    );
    let mut doc = parse(&added);
    doc.delete_set(ExerciseRef(0), 0).unwrap();
    let expected = "# 2026-06-06 Lifecycle\n\n## Bench Press\n\n---\n*syntax*\n";
    assert_eq!(doc.format(), expected);
    assert_eq!(added.replacen("- 60kg × 5\n", "", 1), expected);
    assert_eq!(doc.exercises().len(), 1);
    assert!(doc.exercises()[0].sets.is_empty());
    assert_eq!(doc.exercises()[0].name, "Bench Press");

    let push = fixture("syn-n05", "push-day.workout.md");
    let mut doc = parse(&push);
    doc.delete_set(ExerciseRef(0), 1).unwrap();
    assert_eq!(
        push.replacen("- 80kg × 5 @RPE8 \"felt strong\"\n", "", 1),
        doc.format()
    );
    assert_eq!(doc.exercises()[0].sets.len(), 2);
    assert_eq!(doc.exercises()[0].sets[0].raw, "40kg × 10 *warmup*");
    assert_eq!(doc.exercises()[0].sets[1].raw, "80kg × 5");

    let hybrid = fixture("syn-n29", "hybrid-half-sim.workout.md");
    let mut doc = parse(&hybrid);
    doc.delete_set(ExerciseRef(2), 1).unwrap();
    assert_eq!(
        hybrid.replacen("- 50m × 2:40 @152kg @RPE8 *warmup* \"opener\"\n", "", 1),
        doc.format()
    );
    assert_eq!(doc.exercises()[2].sets.len(), 1);
    assert_eq!(doc.exercises()[2].sets[0].raw, "50m × 2:40 @152kg");
    assert_eq!(
        doc.exercises()[4].sets[0].raw,
        "200m × 1:55 @48kg \"2×24kg\""
    );

    let crlf = "# 2026-02-19 Push\r\n\r\n## Bench Press\r\n- 80kg × 5\r\n- 60kg × 5\r\n";
    let mut doc = parse(crlf);
    doc.delete_set(ExerciseRef(0), 0).unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-02-19 Push\r\n\r\n## Bench Press\r\n- 60kg × 5\r\n"
    );

    let bare = "# 2026-02-19 Push\n\n## Bench Press\n- 80kg × 5";
    let mut doc = parse(bare);
    doc.delete_set(ExerciseRef(0), 0).unwrap();
    assert_eq!(doc.format(), "# 2026-02-19 Push\n\n## Bench Press\n");
}

#[test]
fn finish_workout_inserts_status_and_rejects_a_second_finish() {
    let push = fixture("syn-n05", "push-day.workout.md");
    let mut doc = parse(&push);
    doc.finish_workout().unwrap();
    assert_eq!(doc.format().replacen("status: finished\n", "", 1), push);
    assert!(
        doc.format()
            .contains("heart_rate: 152avg / 171max\nstatus: finished\n")
    );
    assert_eq!(
        doc.metadata()
            .iter()
            .find(|entry| entry.key == "status")
            .unwrap()
            .value,
        "finished"
    );
    assert_eq!(doc.exercises()[0].sets.len(), 3);
    let err = doc.finish_workout().unwrap_err();
    assert_eq!(err, EditError::AlreadyFinished);
    assert!(doc.format().contains("status: finished\n"));

    doc.apply(AddSet {
        exercise: ExerciseRef(0),
        set: SetDraft::kg(90.0, 3),
    })
    .unwrap();
    assert!(doc.format().contains("- 90kg × 3\n"));
    assert!(doc.format().contains("status: finished\n"));

    let hybrid = fixture("syn-n29", "hybrid-half-sim.workout.md");
    let mut doc = parse(&hybrid);
    doc.finish_workout().unwrap();
    assert_eq!(doc.format().replacen("status: finished\n", "", 1), hybrid);
    assert!(doc.format().contains("location: box\nstatus: finished\n"));
    assert!(doc.format().contains("type: hybrid\n"));
    assert_eq!(doc.exercises()[2].sets[0].raw, "50m × 2:40 @152kg");

    let finished = fixture("syn-n37", "finished-strength.workout.md");
    let mut doc = parse(&finished);
    assert_eq!(
        doc.finish_workout().unwrap_err(),
        EditError::AlreadyFinished
    );
    assert_unchanged(&doc, &finished);

    let mut doc = parse("# 2026-02-19 Push\n\nStatus: Finished\n\n## Bench Press\n- 80kg × 5\n");
    let original = doc.format().to_string();
    assert_eq!(
        doc.finish_workout().unwrap_err(),
        EditError::AlreadyFinished
    );
    assert_unchanged(&doc, &original);

    let paused = "# 2026-02-19 Push\n\nstatus: in_progress\n\n## Bench Press\n- 80kg × 5\n";
    let mut doc = parse(paused);
    doc.finish_workout().unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-02-19 Push\n\nstatus: finished\n\n## Bench Press\n- 80kg × 5\n"
    );

    let indented = "# 2026-02-19 Push\n\n  status: paused\n\n## Bench Press\n- 80kg × 5\n";
    let mut doc = parse(indented);
    doc.finish_workout().unwrap();
    assert_line_swap(
        indented,
        doc.format(),
        "  status: paused\n",
        "status: finished\n",
    );

    let crlf = "# 2026-02-19 Push\r\n\r\n## Bench Press\r\n- 80kg × 5\r\n";
    let mut doc = parse(crlf);
    doc.finish_workout().unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-02-19 Push\r\nstatus: finished\r\n\r\n## Bench Press\r\n- 80kg × 5\r\n"
    );

    for source in ["", "\n", "status: paused\n"] {
        let mut doc = parse(source);
        assert_eq!(doc.finish_workout().unwrap_err(), EditError::NotStarted);
        assert_unchanged(&doc, source);
    }

    let heading_only = "# 2026-02-19 Push\n";
    let mut doc = parse(heading_only);
    doc.finish_workout().unwrap();
    assert_eq!(doc.format(), "# 2026-02-19 Push\nstatus: finished\n");
}

#[test]
fn read_only_files_reject_every_command() {
    for name in ["run-with-streams.workout.md", "drop-set.workout.md"] {
        let original = fixture("syn-n05", name);
        let mut doc = parse(&original);
        assert!(matches!(doc.editability(), Editability::ReadOnly { .. }));
        assert!(matches!(
            doc.start_workout(Some("Push".into()), Some("2026-02-19".into())),
            Err(EditError::ReadOnly { .. })
        ));
        assert!(matches!(
            doc.edit_set(ExerciseRef(0), 0, SetDraft::kg(80.0, 5)),
            Err(EditError::ReadOnly { .. })
        ));
        assert!(matches!(
            doc.delete_set(ExerciseRef(0), 0),
            Err(EditError::ReadOnly { .. })
        ));
        assert!(matches!(
            doc.finish_workout(),
            Err(EditError::ReadOnly { .. })
        ));
        assert_unchanged(&doc, &original);
        if name.ends_with("streams.workout.md") {
            assert!(
                doc.diagnostics()
                    .iter()
                    .any(|diagnostic| diagnostic.construct == Unpreserved::Streams)
            );
        }
    }

    let laps = fixture("syn-n29", "hybrid-with-laps.workout.md");
    let mut doc = parse(&laps);
    assert!(matches!(
        doc.edit_set(
            ExerciseRef(1),
            0,
            SetDraft::loaded_cardio("50m", "2:40", MassUnit::Kg, 160.0)
        ),
        Err(EditError::ReadOnly { .. })
    ));
    assert!(matches!(
        doc.finish_workout(),
        Err(EditError::ReadOnly { .. })
    ));
    assert_unchanged(&doc, &laps);
}

#[test]
fn oracle_reads_command_output() {
    let push = fixture("syn-n05", "push-day.workout.md");
    let mut finished_push = parse(&push);
    finished_push.finish_workout().unwrap();

    let mut edited_push = parse(&push);
    edited_push
        .edit_set(
            ExerciseRef(0),
            1,
            SetDraft::kg(82.5, 5).rpe(8.5).note("felt strong"),
        )
        .unwrap();

    let mut deleted_push = parse(&push);
    deleted_push.delete_set(ExerciseRef(0), 1).unwrap();

    let hybrid = fixture("syn-n29", "hybrid-half-sim.workout.md");
    let mut edited_hybrid = parse(&hybrid);
    edited_hybrid
        .edit_set(
            ExerciseRef(2),
            0,
            SetDraft::loaded_cardio("50m", "2:40", MassUnit::Kg, 160.0),
        )
        .unwrap();
    edited_hybrid
        .edit_set(
            ExerciseRef(4),
            0,
            SetDraft::loaded_cardio("200m", "1:55", MassUnit::Kg, 50.0).note("2×24kg"),
        )
        .unwrap();

    let mut finished_hybrid = parse(&hybrid);
    finished_hybrid.finish_workout().unwrap();

    let mut started = parse("");
    started
        .start_workout(Some("Push".into()), Some("2026-02-19".into()))
        .unwrap();

    let unstarted = fixture("syn-n37", "unstarted-strength.workout.md");
    let mut started_strength = parse(&unstarted);
    started_strength
        .start_workout(Some("Strength".into()), Some("2026-06-06".into()))
        .unwrap();

    let cases = [
        ("started-empty.workout.md", started.format()),
        ("started-strength.workout.md", started_strength.format()),
        ("edited-push.workout.md", edited_push.format()),
        ("deleted-push.workout.md", deleted_push.format()),
        ("finished-push.workout.md", finished_push.format()),
        ("edited-hybrid.workout.md", edited_hybrid.format()),
        ("finished-hybrid.workout.md", finished_hybrid.format()),
    ];
    let dir = std::env::temp_dir().join(format!("syn-n37-oracle-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (name, text) in cases {
        fs::write(dir.join(name), text).unwrap();
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let report = run_oracle(
        &root.join("tests/oracle/run-oracle.mjs"),
        &root.join("tests/oracle/src"),
        &dir,
    );
    fs::remove_dir_all(&dir).unwrap();

    let by_file = report
        .as_array()
        .unwrap()
        .iter()
        .map(|item| (item["file"].as_str().unwrap(), item))
        .collect::<std::collections::HashMap<_, _>>();

    for (name, item) in &by_file {
        assert_eq!(item["validation"]["valid"], true, "{name}");
        assert!(item["validation"]["errors"].as_array().unwrap().is_empty());
        assert_eq!(item["formatEqualsInput"], false, "{name}");
    }

    let started = by_file["started-empty.workout.md"];
    assert_eq!(started["parsed"]["date"], "2026-02-19");
    assert_eq!(started["parsed"]["title"], "Push");

    let started_strength = by_file["started-strength.workout.md"];
    assert_eq!(started_strength["parsed"]["date"], "2026-06-06");
    assert_eq!(started_strength["parsed"]["title"], "Strength");
    assert_eq!(started_strength["parsed"]["exercises"][1]["name"], "Squat");
    assert_eq!(
        started_strength["parsed"]["exercises"][1]["sets"][0]["weight"],
        100.0
    );

    let edited = by_file["edited-push.workout.md"];
    assert_eq!(edited["parsed"]["exercises"][0]["sets"][1]["weight"], 82.5);
    assert_eq!(edited["parsed"]["exercises"][0]["sets"][1]["reps"], 5);
    assert_eq!(edited["parsed"]["exercises"][0]["sets"][1]["rpe"], 8.5);
    assert_eq!(
        edited["parsed"]["exercises"][0]["sets"][1]["note"],
        "felt strong"
    );
    assert_eq!(
        edited["parsed"]["exercises"][0]["sets"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let deleted = by_file["deleted-push.workout.md"];
    assert_eq!(
        deleted["parsed"]["exercises"][0]["sets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(deleted["parsed"]["exercises"][0]["sets"][1]["reps"], 5);
    assert_eq!(deleted["parsed"]["notes"][0], "Session notes here.");

    let finished = by_file["finished-push.workout.md"];
    assert_eq!(finished["parsed"]["metadata"]["status"], "finished");
    assert_eq!(
        finished["parsed"]["metadata"]["heartRate"],
        "152avg / 171max"
    );
    assert_eq!(
        finished["parsed"]["exercises"][0]["sets"][0]["warmup"],
        true
    );
    assert_eq!(
        finished["parsed"]["exercises"][0]["sets"][1]["note"],
        "felt strong"
    );

    let edited_hybrid = by_file["edited-hybrid.workout.md"];
    let sled = &edited_hybrid["parsed"]["exercises"][2]["sets"][0];
    assert_eq!(sled["distance"], "50m");
    assert_eq!(sled["duration"], "2:40");
    assert!(sled.get("weight").is_none(), "1.0.5 drops @160kg: {sled}");
    let farmers = &edited_hybrid["parsed"]["exercises"][4]["sets"][0];
    assert_eq!(farmers["distance"], "200m");
    assert_eq!(farmers["duration"], "1:55");
    assert_eq!(farmers["note"], "2×24kg");
    assert!(
        farmers.get("weight").is_none(),
        "1.0.5 drops @50kg: {farmers}"
    );
    assert_eq!(
        edited_hybrid["parsed"]["exercises"][6]["sets"][0]["weight"],
        6.0
    );

    let finished_hybrid = by_file["finished-hybrid.workout.md"];
    assert_eq!(finished_hybrid["parsed"]["metadata"]["type"], "hybrid");
    assert_eq!(finished_hybrid["parsed"]["metadata"]["status"], "finished");
    assert_eq!(
        finished_hybrid["parsed"]["exercises"][2]["sets"][0]["distance"],
        "50m"
    );
    assert!(
        finished_hybrid["parsed"]["exercises"][2]["sets"][0]
            .get("weight")
            .is_none()
    );
}

fn run_oracle(script: &Path, src: &Path, workouts: &Path) -> Value {
    let output = Command::new("node")
        .env("NODE_NO_WARNINGS", "1")
        .arg(script)
        .arg(src)
        .arg(workouts)
        .output()
        .expect("node is required to run the TypeScript oracle");
    if !output.status.success() {
        panic!(
            "oracle runner failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    serde_json::from_slice(&output.stdout).unwrap_or_else(|err| {
        panic!(
            "oracle JSON: {err}\n{}",
            String::from_utf8_lossy(&output.stdout)
        )
    })
}
