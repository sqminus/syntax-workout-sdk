use proptest::prelude::*;
use syntax_workout_markdown::{Editability, MarkdownDocument};

use crate::model::{ImportOptions, SetKind, VaultIndex, WeightUnit};
use crate::{ImportError, detect, plan, project};

#[derive(Clone, Debug)]
struct GenSet {
    kind: SetKind,
    weight: f64,
    reps: u32,
}

fn kind_strategy() -> impl Strategy<Value = SetKind> {
    prop_oneof![
        Just(SetKind::Working),
        Just(SetKind::Warmup),
        Just(SetKind::Drop),
        Just(SetKind::Failure),
    ]
}

fn weight_strategy() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(12.900000000000034f64),
        Just(61.23492),
        (1u32..400).prop_map(|value| f64::from(value) / 2.0),
    ]
}

fn name_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[A-Za-z][A-Za-z0-9 ]{0,16}".prop_map(|text| text.trim().to_string()),
        Just("Squat (Barbell)".to_string()),
        Just("Hot day ☀️".to_string()),
        Just("quote \"name\"".to_string()),
    ]
    .prop_filter("blank", |name| !name.is_empty())
}

fn note_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        Just("felt strong".to_string()),
        Just("line one\nline two".to_string()),
        Just("café \u{00a0} brace".to_string()),
        Just("emoji 🏋️".to_string()),
    ]
}

fn sets_strategy() -> impl Strategy<Value = Vec<GenSet>> {
    prop::collection::vec(
        (kind_strategy(), weight_strategy(), 1u32..20).prop_map(|(kind, weight, reps)| GenSet {
            kind,
            weight,
            reps,
        }),
        1..4,
    )
}

fn write_strong_c(name: &str, exercise: &str, note: &str, sets: &[GenSet]) -> Vec<u8> {
    let mut rows = vec![vec![
        "Workout #".into(),
        "Date".into(),
        "Workout Name".into(),
        "Duration (sec)".into(),
        "Exercise Name".into(),
        "Set Order".into(),
        "Weight (kg)".into(),
        "Reps".into(),
        "RPE".into(),
        "Distance (meters)".into(),
        "Seconds".into(),
        "Notes".into(),
        "Workout Notes".into(),
    ]];
    let mut number = 1u32;
    for set in sets {
        let order = match set.kind {
            SetKind::Working => {
                let value = number.to_string();
                number += 1;
                value
            }
            SetKind::Warmup => "W".into(),
            SetKind::Drop => "D".into(),
            SetKind::Failure => "F".into(),
        };
        rows.push(vec![
            "1".into(),
            "2024-06-01 10:00:00".into(),
            name.into(),
            "3600".into(),
            exercise.into(),
            order,
            set.weight.to_string(),
            set.reps.to_string(),
            String::new(),
            String::new(),
            String::new(),
            note.into(),
            String::new(),
        ]);
    }
    csv_bytes(&rows, b';')
}

fn write_hevy(name: &str, exercise: &str, note: &str, sets: &[GenSet]) -> Vec<u8> {
    let mut rows = vec![vec![
        "title".into(),
        "start_time".into(),
        "end_time".into(),
        "description".into(),
        "exercise_title".into(),
        "superset_id".into(),
        "exercise_notes".into(),
        "set_index".into(),
        "set_type".into(),
        "weight_kg".into(),
        "reps".into(),
        "distance_km".into(),
        "duration_seconds".into(),
        "rpe".into(),
    ]];
    for (index, set) in sets.iter().enumerate() {
        let set_type = match set.kind {
            SetKind::Working => "normal",
            SetKind::Warmup => "warmup",
            SetKind::Drop => "dropset",
            SetKind::Failure => "failure",
        };
        rows.push(vec![
            name.into(),
            "1 Jun 2024, 10:00".into(),
            "1 Jun 2024, 11:00".into(),
            String::new(),
            exercise.into(),
            "0".into(),
            note.into(),
            index.to_string(),
            set_type.into(),
            set.weight.to_string(),
            set.reps.to_string(),
            String::new(),
            String::new(),
            String::new(),
        ]);
    }
    csv_bytes(&rows, b',')
}

fn csv_bytes(rows: &[Vec<String>], delimiter: u8) -> Vec<u8> {
    let mut writer = csv::WriterBuilder::new()
        .delimiter(delimiter)
        .from_writer(Vec::new());
    for row in rows {
        writer.write_record(row).unwrap();
    }
    writer.into_inner().unwrap()
}

fn opts_for(_hevy: bool) -> ImportOptions {
    ImportOptions::new("UTC")
}

proptest! {
    #[test]
    fn generated_csv_round_trips_field_by_field(
        name in name_strategy(),
        exercise in name_strategy(),
        note in note_strategy(),
        sets in sets_strategy(),
        hevy in any::<bool>(),
    ) {
        let csv = if hevy {
            write_hevy(&name, &exercise, &note, &sets)
        } else {
            write_strong_c(&name, &exercise, &note, &sets)
        };
        let opts = opts_for(hevy);
        let planned = plan(&csv, &opts, &VaultIndex::default()).unwrap();
        let projected = project(&planned).unwrap();
        let normalized = crate::normalize(&csv, &opts).unwrap();
        prop_assert_eq!(projected.len(), 1);
        prop_assert_eq!(&normalized, &projected);
        let workout = &projected[0];
        prop_assert_eq!(&workout.workout_name, &name);
        prop_assert!(workout.exercises.iter().all(|item| item.name_original == exercise));
        let expected_notes: Vec<String> = note
            .split('\n')
            .map(|line| line.trim().to_string())
            .filter(|line| !line.is_empty())
            .collect();
        prop_assert!(workout
            .exercises
            .iter()
            .all(|item| item.notes_md == expected_notes));
        let imported: Vec<_> = workout.exercises.iter().flat_map(|item| item.rows.iter()).filter_map(|row| {
            match row {
                crate::NormRow::Set(set) => Some(set),
                _ => None,
            }
        }).collect();
        prop_assert_eq!(imported.len(), sets.len());
        for (got, want) in imported.iter().zip(&sets) {
            prop_assert_eq!(got.kind, want.kind);
            prop_assert_eq!(got.parsed.warmup, matches!(want.kind, SetKind::Warmup));
            match &got.parsed.body {
                syntax_workout_markdown::SetBody::Load { weight: Some(weight), reps, .. } => {
                    prop_assert_eq!(*weight, want.weight);
                    prop_assert_eq!(*reps, want.reps);
                }
                other => prop_assert!(false, "expected a loaded set, got {other:?}"),
            }
        }
        if hevy {
            let manifest = planned.files.iter().find(|file| file.kind == crate::FileKind::Manifest).unwrap();
            let parsed: crate::Manifest = serde_json::from_slice(&manifest.contents).unwrap();
            prop_assert!(parsed.workouts.iter().flat_map(|item| item.exercises.iter()).flat_map(|item| item.rows.iter()).all(|row| row.superset_id == Some(0)));
        }
    }

    #[test]
    fn arbitrary_bytes_do_not_panic(bytes in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = detect(&bytes);
        let _ = plan(&bytes, &ImportOptions::new("UTC"), &VaultIndex::default());
        let _ = plan(
            &bytes,
            &ImportOptions::new("UTC").weight_unit(WeightUnit::Kg).distance_unit(crate::DistUnit::M),
            &VaultIndex::default(),
        );
    }

    #[test]
    fn supported_input_stays_editable(
        name in name_strategy(),
        exercise in name_strategy(),
        sets in sets_strategy(),
        hevy in any::<bool>(),
    ) {
        let csv = if hevy {
            write_hevy(&name, &exercise, "", &sets)
        } else {
            write_strong_c(&name, &exercise, "", &sets)
        };
        let planned = plan(&csv, &opts_for(hevy), &VaultIndex::default()).unwrap();
        for file in planned.files.iter().filter(|file| file.kind == crate::FileKind::Workout) {
            let text = std::str::from_utf8(&file.contents).unwrap();
            let doc = MarkdownDocument::parse(text);
            prop_assert!(doc.covers_source());
            prop_assert_eq!(doc.editability(), &Editability::Editable);
        }
    }

    #[test]
    fn second_plan_with_the_index_writes_nothing(
        name in name_strategy(),
        exercise in name_strategy(),
        sets in sets_strategy(),
    ) {
        let csv = write_strong_c(&name, &exercise, "", &sets);
        let opts = opts_for(false);
        let first = plan(&csv, &opts, &VaultIndex::default()).unwrap();
        let manifest: crate::Manifest = serde_json::from_slice(
            &first.files.iter().find(|file| file.kind == crate::FileKind::Manifest).unwrap().contents,
        ).unwrap();
        let mut index = VaultIndex::default();
        for workout in manifest.workouts {
            index.import_ids.push((workout.import_id, workout.md_sha256));
            index.workout_paths.push(workout.md_path);
        }
        let second = plan(&csv, &opts, &index).unwrap();
        prop_assert!(second.files.is_empty());
    }

    #[test]
    fn an_extra_column_or_changed_header_is_unknown(
        name in name_strategy(),
        exercise in name_strategy(),
        sets in sets_strategy(),
        flip in any::<bool>(),
    ) {
        let mut csv = write_strong_c(&name, &exercise, "", &sets);
        let text = String::from_utf8(csv.clone()).unwrap();
        let mutated = if flip {
            text.replacen("Workout #", "Xorkout #", 1)
        } else {
            text.replacen("Workout Notes", "Workout Notes;Extra", 1)
        };
        csv = mutated.into_bytes();
        let err = detect(&csv).unwrap_err();
        prop_assert!(matches!(err, ImportError::UnknownLayout { .. }), "{err}");
    }
}
