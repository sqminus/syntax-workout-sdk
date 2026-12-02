//! Distance × time sets with a trailing `@<number>kg|lbs` load (`syn-n29` fixtures).

use std::fs;
use std::path::PathBuf;

use syntax_workout_markdown::{
    AddSet, CardioLoad, EditError, Editability, ExerciseRef, ExerciseView, MarkdownDocument,
    MassUnit, SetBody, SetDraft, SetUnit, SetView, Unpreserved,
};

fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/syn-n29")
        .join(name);
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

fn nth<'a>(exercises: &'a [ExerciseView], name: &str, index: usize) -> &'a ExerciseView {
    exercises
        .iter()
        .filter(|exercise| exercise.name == name)
        .nth(index)
        .unwrap_or_else(|| panic!("missing {name} #{index}"))
}

fn assert_cardio(set: &SetView, distance: &str, duration: &str, load: Option<(f64, MassUnit)>) {
    assert_eq!(
        set.parsed.body,
        SetBody::Cardio {
            distance: distance.to_string(),
            duration: duration.to_string(),
            load: load.map(|(weight, unit)| CardioLoad { weight, unit }),
        }
    );
}

fn assert_hybrid(doc: &MarkdownDocument) {
    let matches: Vec<_> = doc
        .metadata()
        .into_iter()
        .filter(|entry| entry.key == "type")
        .map(|entry| entry.value)
        .collect();
    assert_eq!(matches, vec!["hybrid".to_string()]);
}

#[test]
fn hybrid_half_sim_is_editable_and_keeps_each_run() {
    let original = fixture("hybrid-half-sim.workout.md");
    let doc = MarkdownDocument::parse(&original);
    assert!(doc.covers_source());
    assert_eq!(doc.format(), original);
    assert_eq!(
        doc.editability(),
        &Editability::Editable,
        "{:?}",
        doc.diagnostics()
    );
    assert_hybrid(&doc);
    assert_eq!(doc.heading().unwrap().title, "Hybrid Half Sim");

    let exercises = doc.exercises();
    assert_eq!(exercises.len(), 8);

    let ski = nth(&exercises, "SkiErg", 0);
    assert!(ski.sets[0].parsed.warmup);
    assert!(!ski.sets[1].parsed.warmup);
    assert_eq!(ski.sets[1].parsed.rpe, Some(6.0));
    assert!(matches!(
        ski.sets[1].parsed.body,
        SetBody::Timed { ref duration } if duration == "1:30"
    ));

    let runs: Vec<_> = exercises
        .iter()
        .filter(|exercise| exercise.name == "Run")
        .collect();
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[0].sets.len(), 1);
    assert_cardio(runs[0].sets.first().unwrap(), "400m", "1:45", None);
    assert_eq!(runs[0].sets[0].parsed.rpe, None);
    assert_eq!(runs[1].sets.len(), 1);
    assert_cardio(runs[1].sets.first().unwrap(), "400m", "1:50", None);
    assert_eq!(runs[1].sets[0].parsed.rpe, Some(7.0));
    assert!(!runs[1].sets[0].parsed.warmup);
    assert_eq!(runs[2].sets.len(), 1);
    assert!(matches!(
        runs[2].sets[0].parsed.body,
        SetBody::Distance { ref distance } if distance == "200m"
    ));

    let sled = nth(&exercises, "Sled Push", 0);
    assert_eq!(sled.sets.len(), 2);
    assert_eq!(sled.sets[0].raw, "50m × 2:40 @152kg");
    assert_cardio(&sled.sets[0], "50m", "2:40", Some((152.0, MassUnit::Kg)));
    assert!(sled.sets[0].parsed.note.is_none());
    assert_eq!(sled.sets[0].parsed.rpe, None);
    assert!(!sled.sets[0].parsed.warmup);
    assert_cardio(&sled.sets[1], "50m", "2:40", Some((152.0, MassUnit::Kg)));
    assert_eq!(sled.sets[1].parsed.rpe, Some(8.0));
    assert!(sled.sets[1].parsed.warmup);
    assert_eq!(sled.sets[1].parsed.note.as_deref(), Some("opener"));

    let carry = nth(&exercises, "Farmers Carry", 0);
    assert_eq!(carry.sets.len(), 1);
    assert_eq!(carry.sets[0].raw, r#"200m × 1:55 @48kg "2×24kg""#);
    assert_cardio(&carry.sets[0], "200m", "1:55", Some((48.0, MassUnit::Kg)));
    assert_eq!(carry.sets[0].parsed.note.as_deref(), Some("2×24kg"));
    assert_eq!(carry.sets[0].parsed.rpe, None);
    assert!(!carry.sets[0].parsed.warmup);

    let wall = nth(&exercises, "Wall Balls", 0);
    assert_eq!(wall.sets.len(), 2);
    match &wall.sets[0].parsed.body {
        SetBody::Load {
            weight: Some(weight),
            unit: SetUnit::Kg,
            unit_explicit: true,
            reps: 100,
        } => assert_eq!(*weight, 6.0),
        other => panic!("{other:?}"),
    }
    assert_eq!(wall.sets[1].parsed.rpe, Some(9.0));
    assert_eq!(wall.sets[1].parsed.note.as_deref(), Some("unbroken"));
    assert!(!wall.sets[1].parsed.warmup);

    let bench = nth(&exercises, "Bench Press", 0);
    assert_eq!(bench.sets.len(), 1);
    assert!(matches!(
        bench.sets[0].parsed.body,
        SetBody::Load { reps: 5, .. }
    ));
}

#[test]
fn lbs_distance_set_is_editable() {
    let original = fixture("sled-push-lbs.workout.md");
    let doc = MarkdownDocument::parse(&original);
    assert!(doc.covers_source());
    assert_eq!(doc.format(), original);
    assert_eq!(
        doc.editability(),
        &Editability::Editable,
        "{:?}",
        doc.diagnostics()
    );
    assert_hybrid(&doc);

    let exercises = doc.exercises();
    let sled = nth(&exercises, "Sled Push", 0);
    assert_eq!(sled.sets[0].raw, "25m × 0:45 @300lbs");
    assert_cardio(&sled.sets[0], "25m", "0:45", Some((300.0, MassUnit::Lbs)));
    assert!(sled.sets[0].parsed.note.is_none());
    assert_eq!(sled.sets[0].parsed.rpe, None);
    assert!(!sled.sets[0].parsed.warmup);
    assert_cardio(&sled.sets[1], "25m", "0:45", Some((300.0, MassUnit::Lbs)));
    assert_eq!(sled.sets[1].parsed.rpe, Some(9.0));
    assert!(sled.sets[1].parsed.warmup);
    assert_eq!(sled.sets[1].parsed.note.as_deref(), Some("first push"));

    let run = nth(&exercises, "Run", 0);
    assert_eq!(run.sets.len(), 1);
    assert_cardio(&run.sets[0], "100m", "0:20", None);
    assert_ne!(run.index, sled.index);
}

#[test]
fn laps_hybrid_stays_read_only_and_byte_identical() {
    let original = fixture("hybrid-with-laps.workout.md");
    assert!(original.contains("| 2 | Roxzone | 80m | 0:25 | 148 | manual |"));
    let mut doc = MarkdownDocument::parse(&original);
    assert!(doc.covers_source());
    assert_eq!(doc.format(), original);
    assert_hybrid(&doc);
    assert_eq!(
        doc.diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.construct)
            .collect::<Vec<_>>(),
        vec![Unpreserved::Laps]
    );
    assert!(matches!(doc.editability(), Editability::ReadOnly { .. }));

    let exercises = doc.exercises();
    assert_cardio(&nth(&exercises, "Run", 0).sets[0], "400m", "1:40", None);
    assert_eq!(nth(&exercises, "Run", 0).sets[0].parsed.rpe, Some(6.0));
    let sled = &nth(&exercises, "Sled Push", 0).sets[0];
    assert_cardio(sled, "50m", "2:40", Some((152.0, MassUnit::Kg)));
    assert_eq!(sled.parsed.note.as_deref(), Some("race"));
    match &nth(&exercises, "Wall Balls", 0).sets[0].parsed.body {
        SetBody::Load { reps: 100, .. } => {}
        other => panic!("{other:?}"),
    }

    let err = doc
        .apply(AddSet {
            exercise: ExerciseRef(1),
            set: SetDraft::loaded_cardio("50m", "2:40", MassUnit::Kg, 152.0),
        })
        .unwrap_err();
    assert!(matches!(err, EditError::ReadOnly { .. }));
    assert_eq!(doc.format(), original);
}

#[test]
fn add_set_writes_one_loaded_distance_line() {
    let original = fixture("hybrid-half-sim.workout.md");
    let mut doc = MarkdownDocument::parse(&original);
    doc.apply(AddSet {
        exercise: ExerciseRef(2),
        set: SetDraft::loaded_cardio("75 m", "3:10", MassUnit::Kg, 160.0)
            .rpe(9.0)
            .warmup()
            .note("added"),
    })
    .unwrap();
    let inserted = "- 75m × 3:10 @160kg @RPE9 *warmup* \"added\"\n";
    assert_eq!(doc.format().replacen(inserted, "", 1), original);
    assert_eq!(doc.format().matches(inserted).count(), 1);
    assert!(doc.covers_source());
    assert_eq!(doc.editability(), &Editability::Editable);
    assert_hybrid(&doc);
    assert_eq!(doc.format().matches("type: hybrid").count(), 1);

    let exercises = doc.exercises();
    assert_eq!(nth(&exercises, "Sled Push", 0).sets.len(), 3);
    assert_eq!(
        nth(&exercises, "Sled Push", 0).sets[0].raw,
        "50m × 2:40 @152kg"
    );
    let added = &nth(&exercises, "Sled Push", 0).sets[2];
    assert_cardio(added, "75m", "3:10", Some((160.0, MassUnit::Kg)));
    assert_eq!(added.parsed.rpe, Some(9.0));
    assert!(added.parsed.warmup);
    assert_eq!(added.parsed.note.as_deref(), Some("added"));
    assert_eq!(nth(&exercises, "Run", 0).sets.len(), 1);
    assert_eq!(nth(&exercises, "Run", 1).sets.len(), 1);
    assert_eq!(nth(&exercises, "Run", 2).sets.len(), 1);
    assert_eq!(nth(&exercises, "Farmers Carry", 0).sets.len(), 1);
    assert_eq!(nth(&exercises, "Wall Balls", 0).sets.len(), 2);

    let lbs_original = fixture("sled-push-lbs.workout.md");
    let mut lbs = MarkdownDocument::parse(&lbs_original);
    lbs.apply(AddSet {
        exercise: ExerciseRef(0),
        set: SetDraft::loaded_cardio("30m", "1:00", MassUnit::Lbs, 275.0),
    })
    .unwrap();
    let inserted = "- 30m × 1:00 @275lbs\n";
    assert_eq!(lbs.format().replacen(inserted, "", 1), lbs_original);
    let exercises = lbs.exercises();
    assert_cardio(
        &nth(&exercises, "Sled Push", 0).sets[2],
        "30m",
        "1:00",
        Some((275.0, MassUnit::Lbs)),
    );
    assert_eq!(nth(&exercises, "Run", 0).sets[0].raw, "100m × 0:20");
}

#[test]
fn add_set_without_load_keeps_the_old_distance_line() {
    let original = fixture("hybrid-half-sim.workout.md");
    let mut doc = MarkdownDocument::parse(&original);
    doc.apply(AddSet {
        exercise: ExerciseRef(5),
        set: SetDraft::cardio("400m", "1:40"),
    })
    .unwrap();
    let inserted = "- 400m × 1:40\n";
    assert_eq!(doc.format().replacen(inserted, "", 1), original);
    assert!(!doc.format().contains("@400"));
    let exercises = doc.exercises();
    let added = &exercises
        .iter()
        .filter(|exercise| exercise.name == "Run")
        .nth(2)
        .unwrap()
        .sets[1];
    assert_cardio(added, "400m", "1:40", None);
}

#[test]
fn add_set_does_not_invent_type_hybrid() {
    let source = "# 2026-11-19 Run\n\n## Run\n- 200m\n";
    let mut doc = MarkdownDocument::parse(source);
    doc.apply(AddSet {
        exercise: ExerciseRef(0),
        set: SetDraft::loaded_cardio("50m", "2:40", MassUnit::Kg, 152.0),
    })
    .unwrap();
    assert_eq!(
        doc.format(),
        "# 2026-11-19 Run\n\n## Run\n- 200m\n- 50m × 2:40 @152kg\n"
    );
    assert!(doc.metadata().is_empty());
    assert_cardio(
        &doc.exercises()[0].sets[1],
        "50m",
        "2:40",
        Some((152.0, MassUnit::Kg)),
    );
}

#[test]
fn weight_times_distance_stays_unparsed() {
    for line in [
        "152kg × 50m",
        "50m × 2:40 @152",
        "50m × 2:40 @152kg extra",
        "80kg × 5 @152kg",
        "@152kg 50m × 2:40",
    ] {
        let source = format!("# 2026-11-19 Trap\n\n## Sled Push\n- {line}\n");
        let doc = MarkdownDocument::parse(&source);
        assert_eq!(doc.format(), source, "{line}");
        assert!(doc.exercises()[0].sets.is_empty(), "{line}");
        assert_eq!(
            doc.diagnostics()[0].construct,
            Unpreserved::UnparsedSet,
            "{line}"
        );
        assert!(
            matches!(doc.editability(), Editability::ReadOnly { .. }),
            "{line}"
        );
    }
}
