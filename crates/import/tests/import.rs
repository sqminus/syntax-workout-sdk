//! Library tests: layout detection, normalization, planning, dedup, and projection.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use syntax_workout_import::{
    DistUnit, FileKind, ImportError, ImportOptions, Layout, NormRow, NormWorkout, RowRole, SetKind,
    TzWarning, VaultIndex, WeightUnit, detect, normalize, plan, preview, project,
};
use syntax_workout_markdown::{Editability, MarkdownDocument, SetBody};

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/strong")
        .join(name);
    fs::read(&path).unwrap_or_else(|err| panic!("read {}: {err}", path.display()))
}

fn london() -> ImportOptions {
    ImportOptions::new("Europe/London")
}

fn london_units() -> ImportOptions {
    london()
        .weight_unit(WeightUnit::Kg)
        .distance_unit(DistUnit::M)
}

fn options_for(name: &str) -> ImportOptions {
    if name.contains("semicolon") || name.contains("setcodes") {
        london()
    } else {
        london_units()
    }
}

fn git_blob_sha1(bytes: &[u8]) -> String {
    use sha1_via_command::sha1;
    sha1(bytes)
}

mod sha1_via_command {
    pub fn sha1(bytes: &[u8]) -> String {
        let mut header = format!("blob {}\0", bytes.len()).into_bytes();
        header.extend_from_slice(bytes);
        let digest = sha1_digest(&header);
        hex(&digest)
    }

    fn sha1_digest(bytes: &[u8]) -> [u8; 20] {
        // WHY: SHA-1 only checks pinned fixture bytes; the importer itself uses SHA-256.
        const H0: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
        fn rot(value: u32, bits: u32) -> u32 {
            value.rotate_left(bits)
        }
        let mut message = bytes.to_vec();
        let bit_len = (bytes.len() as u64) * 8;
        message.push(0x80);
        while (message.len() % 64) != 56 {
            message.push(0);
        }
        message.extend_from_slice(&bit_len.to_be_bytes());
        let mut state = H0;
        for chunk in message.chunks(64) {
            let mut words = [0u32; 80];
            for (index, word) in chunk.chunks(4).enumerate() {
                words[index] = u32::from_be_bytes(word.try_into().unwrap());
            }
            for index in 16..80 {
                words[index] = rot(
                    words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16],
                    1,
                );
            }
            let [mut a, mut b, mut c, mut d, mut e] = state;
            for (index, word) in words.iter().enumerate() {
                let (f, k) = match index {
                    0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                    20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                    40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                    _ => (b ^ c ^ d, 0xCA62C1D6),
                };
                let temp = rot(a, 5)
                    .wrapping_add(f)
                    .wrapping_add(e)
                    .wrapping_add(k)
                    .wrapping_add(*word);
                e = d;
                d = c;
                c = rot(b, 30);
                b = a;
                a = temp;
            }
            state[0] = state[0].wrapping_add(a);
            state[1] = state[1].wrapping_add(b);
            state[2] = state[2].wrapping_add(c);
            state[3] = state[3].wrapping_add(d);
            state[4] = state[4].wrapping_add(e);
        }
        let mut out = [0u8; 20];
        for (index, word) in state.iter().enumerate() {
            out[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn hex(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::new();
        for byte in bytes {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0xf) as usize] as char);
        }
        out
    }
}

#[test]
fn mit_fixtures_match_pinned_upstream_blobs() {
    let expected = [
        (
            "strong-sample.csv",
            "4a98b454237575318f9a2c1c241f938f9c165147",
        ),
        (
            "strong-sample-semicolon-metric.csv",
            "d9b8dfd5375e6fbc2a670301152cc884d528a1af",
        ),
        (
            "strong-sample-comma-10col.csv",
            "ab0ee277ca094c0329836c05bb5b9ee1f5163b2c",
        ),
    ];
    for (name, blob) in expected {
        assert_eq!(git_blob_sha1(&fixture(name)), blob, "{name}");
    }
}

#[test]
fn strong_fixtures_round_trip_field_by_field_and_match_goldens() {
    for name in [
        "strong-sample.csv",
        "strong-sample-semicolon-metric.csv",
        "strong-sample-comma-10col.csv",
        "strong-c-setcodes-synthetic.csv",
    ] {
        let csv = fixture(name);
        let opts = options_for(name);
        let detected = detect(&csv).unwrap();
        let norm = normalize(&csv, &opts).unwrap();
        let planned = plan(&csv, &opts, &VaultIndex::default()).unwrap();
        let mut without_source = planned.clone();
        without_source
            .files
            .retain(|file| file.kind != FileKind::Source);
        let projected = project(&without_source).unwrap();
        assert_eq!(norm, projected, "{name}");
        assert_eq!(
            planned.report.sidecar_only_rows,
            norm.iter()
                .map(NormWorkout::sidecar_only_rows)
                .sum::<usize>(),
            "{name}"
        );
        assert_eq!(
            planned.report.md_partial_rows,
            norm.iter().map(NormWorkout::md_partial_rows).sum::<usize>(),
            "{name}"
        );
        let source = planned
            .files
            .iter()
            .find(|file| file.kind == FileKind::Source)
            .unwrap();
        assert_eq!(source.contents, csv, "{name} source.csv");
        assert!(source.relative_path.ends_with("/source.csv"));
        for file in planned
            .files
            .iter()
            .filter(|file| file.kind == FileKind::Workout)
        {
            let text = std::str::from_utf8(&file.contents).unwrap();
            let workout = norm
                .iter()
                .find(|workout| {
                    file.relative_path
                        .contains(&file_stamp(&workout.raw_started_at))
                })
                .unwrap_or_else(|| panic!("{name} missing workout for {}", file.relative_path));
            assert_markdown_matches(text, workout);
        }
        check_golden(name, &planned);
        match name {
            "strong-sample.csv" => {
                assert_eq!(detected.layout, Layout::StrongB);
                assert_eq!(planned.report.sidecar_only_rows, 0);
                assert!(planned.report.warnings.is_empty());
            }
            "strong-sample-semicolon-metric.csv" => {
                assert_eq!(detected.layout, Layout::StrongC);
                assert_eq!(planned.report.sidecar_only_rows, 7);
                assert!(planned.report.warnings.iter().any(|warning| matches!(
                    warning,
                    syntax_workout_import::ImportWarning::AssistedWeightMeaningUnconfirmed { .. }
                )));
                let joined = norm_markdown(&planned);
                assert!(joined.contains("12.900000000000034kg"));
                assert!(joined.contains("15.799999999999997kg"));
                assert!(joined.contains("11.799999999999997kg"));
                let tuesday = norm
                    .iter()
                    .find(|workout| workout.raw_started_at == "2025-09-15 19:24:40")
                    .unwrap();
                assert_eq!(tuesday.started_at, "2025-09-15T19:24:40+01:00");
                assert_eq!(tuesday.utc, "2025-09-15T18:24:40Z");
            }
            "strong-sample-comma-10col.csv" => {
                assert_eq!(detected.layout, Layout::StrongD);
                assert_eq!(planned.report.sidecar_only_rows, 0);
            }
            "strong-c-setcodes-synthetic.csv" => {
                assert!(csv.windows(2).any(|pair| pair == b"\r\n"));
                assert_eq!(planned.report.sidecar_only_rows, 3);
                assert_eq!(planned.report.md_partial_rows, 0);
                let text = norm_markdown(&planned);
                assert!(text.contains("*warmup*"));
                assert!(text.contains("https://example.com/lifting/form-check"));
                assert!(text.contains('\u{00a0}'));
                assert!(!text.contains("Rest Timer"));
                assert!(
                    norm.iter()
                        .flat_map(|workout| workout.exercises.iter())
                        .flat_map(|exercise| exercise.rows.iter())
                        .any(|row| row.role() == RowRole::RestTimer)
                );
                assert!(
                    norm.iter()
                        .flat_map(|workout| workout.exercises.iter())
                        .flat_map(|exercise| exercise.rows.iter())
                        .any(|row| row.role() == RowRole::EmptySet)
                );
                assert!(
                    norm.iter()
                        .flat_map(|workout| workout.exercises.iter())
                        .flat_map(|exercise| exercise.rows.iter())
                        .any(|row| matches!(row, NormRow::Set(set) if set.kind == SetKind::Drop))
                );
                assert!(
                    norm.iter()
                        .flat_map(|workout| workout.exercises.iter())
                        .flat_map(|exercise| exercise.rows.iter())
                        .any(
                            |row| matches!(row, NormRow::Set(set) if set.kind == SetKind::Failure)
                        )
                );
                let goblet = norm
                    .iter()
                    .flat_map(|workout| workout.exercises.iter())
                    .filter(|exercise| exercise.name_view == "Goblet Squat")
                    .count();
                assert_eq!(goblet, 2, "set order returning to 1 opens a new block");
                let romanian = norm
                    .iter()
                    .flat_map(|workout| workout.exercises.iter())
                    .filter(|exercise| exercise.name_heading.starts_with("Romanian Deadlift"))
                    .count();
                assert_eq!(romanian, 2, "a warmup after working sets opens a new block");
            }
            _ => {}
        }
    }
}

fn file_stamp(wall: &str) -> String {
    format!("{}_{}", &wall[..10], wall[11..19].replace(':', ""))
}

fn norm_markdown(plan: &syntax_workout_import::ImportPlan) -> String {
    plan.files
        .iter()
        .filter(|file| file.kind == FileKind::Workout)
        .map(|file| String::from_utf8(file.contents.clone()).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

fn assert_markdown_matches(markdown: &str, workout: &NormWorkout) {
    let doc = MarkdownDocument::parse(markdown);
    assert!(doc.covers_source(), "{}", workout.import_id);
    assert_eq!(
        doc.editability(),
        &Editability::Editable,
        "{}",
        workout.import_id
    );
    let heading = doc.heading().unwrap();
    assert_eq!(heading.date.as_deref(), Some(workout.title_date.as_str()));
    assert_eq!(heading.title, workout.title);
    let meta: HashMap<_, _> = doc
        .metadata()
        .into_iter()
        .map(|entry| (entry.key, entry.value))
        .collect();
    let source = if workout.import_id.starts_with("hevy-") {
        "hevy"
    } else {
        "strong"
    };
    assert_eq!(meta.get("source").map(String::as_str), Some(source));
    assert_eq!(meta.get("import_id"), Some(&workout.import_id));
    assert_eq!(meta.get("started_at"), Some(&workout.started_at));
    assert_eq!(meta.get("timezone"), Some(&workout.timezone));
    assert_eq!(meta.get("status").map(String::as_str), Some("finished"));
    match &workout.duration_md {
        Some(duration) => assert_eq!(meta.get("duration"), Some(duration)),
        None => assert!(!meta.contains_key("duration")),
    }
    if workout.hybrid {
        assert_eq!(meta.get("type").map(String::as_str), Some("hybrid"));
    } else {
        assert!(!meta.contains_key("type"));
    }
    let parsed = doc.exercises();
    assert_eq!(parsed.len(), workout.exercises.len());
    for (exercise, norm) in parsed.iter().zip(&workout.exercises) {
        assert_eq!(exercise.raw_heading, norm.name_heading);
        assert_eq!(exercise.name, norm.name_view);
        let sets: Vec<_> = norm
            .rows
            .iter()
            .filter_map(|row| match row {
                NormRow::Set(set) => Some(set),
                _ => None,
            })
            .collect();
        assert_eq!(exercise.sets.len(), sets.len(), "{}", norm.name_heading);
        for (md_set, norm_set) in exercise.sets.iter().zip(sets) {
            assert_eq!(md_set.raw, norm_set.raw_line);
            assert_eq!(&md_set.parsed, &norm_set.parsed);
        }
    }
}

fn check_golden(name: &str, plan: &syntax_workout_import::ImportPlan) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name.trim_end_matches(".csv"));
    let update = std::env::var("UPDATE_GOLDEN").ok().as_deref() == Some("1");
    for file in plan
        .files
        .iter()
        .filter(|file| file.kind != FileKind::Source)
    {
        let path = if file.kind == FileKind::Manifest {
            root.join("manifest.sha256")
        } else {
            root.join(&file.relative_path)
        };
        let payload: Vec<u8> = if file.kind == FileKind::Manifest {
            format!("{}\n", sha256_hex(&file.contents)).into_bytes()
        } else {
            file.contents.clone()
        };
        if update {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, &payload).unwrap();
        } else {
            let expected = fs::read(&path).unwrap_or_else(|err| {
                panic!(
                    "missing golden {} ({err}). Re-run with UPDATE_GOLDEN=1",
                    path.display()
                )
            });
            assert_eq!(expected, payload, "golden {}", path.display());
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn unexpected_d_only(left: &HashMap<String, i32>, right: &HashMap<String, i32>) -> Vec<String> {
    let mut extras = Vec::new();
    for (sig, count) in right {
        let extra = count - left.get(sig).copied().unwrap_or(0);
        if extra > 0 {
            extras.push(sig.clone());
        }
    }
    extras
}

#[test]
fn d_only_extra_set_is_reported() {
    let c = HashMap::from([("empty".to_string(), 1)]);
    let d = HashMap::from([
        ("empty".to_string(), 1),
        (
            "working|reps=Some(5)|w=1|d=None|s=None|warm=false ".to_string(),
            1,
        ),
    ]);
    let extras = unexpected_d_only(&c, &d);
    assert_eq!(
        extras.len(),
        1,
        "loosening the D-only check would hide this set"
    );
    assert!(extras[0].starts_with("working"));
}

#[test]
fn strong_c_and_d_differ_only_by_the_allow_list() {
    let c = normalize(&fixture("strong-sample-semicolon-metric.csv"), &london()).unwrap();
    let d = normalize(&fixture("strong-sample-comma-10col.csv"), &london_units()).unwrap();
    let c_map: HashMap<_, _> = c
        .iter()
        .map(|workout| {
            (
                (workout.raw_started_at.clone(), workout.workout_name.clone()),
                workout,
            )
        })
        .collect();
    let d_map: HashMap<_, _> = d
        .iter()
        .map(|workout| {
            (
                (workout.raw_started_at.clone(), workout.workout_name.clone()),
                workout,
            )
        })
        .collect();
    let overlap: Vec<_> = c_map
        .keys()
        .filter(|key| d_map.contains_key(*key))
        .cloned()
        .collect();
    assert_eq!(overlap.len(), 10);
    assert_eq!(c.len(), 10);
    assert_eq!(d.len(), 15);
    let mut empty_only_c = 0usize;
    let mut assisted_only_c = 0usize;
    let mut assisted_only_d = 0usize;
    let mut order_differs = false;
    for key in &overlap {
        let left = c_map[key];
        let right = d_map[key];
        assert_eq!(left.import_id, right.import_id);
        assert_eq!(left.duration_minutes_floor, right.duration_minutes_floor);
        assert_eq!(left.exercises.len(), right.exercises.len(), "{}", key.0);
        if left.raw_started_at == "2025-09-15 19:24:40" {
            let c_seconds = left.raw_duration.parse::<u64>().unwrap();
            assert_eq!(c_seconds / 60, left.duration_minutes_floor.unwrap());
            assert_eq!(right.duration_md.as_deref(), Some("68min"));
        }
        for (c_ex, d_ex) in left.exercises.iter().zip(&right.exercises) {
            assert_eq!(c_ex.name_original, d_ex.name_original);
            let c_full = counter(c_ex, true);
            let d_full = counter(d_ex, true);
            let c_seq = sequence(c_ex, true);
            let d_seq = sequence(d_ex, true);
            if c_seq != d_seq && c_full == d_full {
                order_differs = true;
            }
            if c_ex.name_original == "Pull Up (Assisted)" {
                assert_eq!(counter(c_ex, false), counter(d_ex, false));
                assert_ne!(c_full, d_full);
                assisted_only_c += diff_count(&c_full, &d_full);
                assisted_only_d += diff_count(&d_full, &c_full);
            } else {
                for (sig, count) in c_full.iter() {
                    let extra = count - d_full.get(sig).copied().unwrap_or(0);
                    if extra > 0 {
                        assert!(sig.starts_with("empty"), "{sig} in {}", c_ex.name_original);
                        empty_only_c += extra as usize;
                    }
                }
                let extras = unexpected_d_only(&c_full, &d_full);
                assert!(
                    extras.is_empty(),
                    "unexpected D-only {extras:?} in {}",
                    d_ex.name_original
                );
            }
        }
    }
    assert!(
        order_differs,
        "at least one shared block is ordered differently"
    );
    assert_eq!(empty_only_c, 7);
    assert_eq!(assisted_only_c, 5);
    assert_eq!(assisted_only_d, 5);
}

fn sequence(exercise: &syntax_workout_import::NormExercise, with_weight: bool) -> Vec<String> {
    exercise
        .rows
        .iter()
        .map(|row| signature(row, with_weight))
        .collect()
}

fn counter(
    exercise: &syntax_workout_import::NormExercise,
    with_weight: bool,
) -> HashMap<String, i32> {
    let mut counts = HashMap::new();
    for row in &exercise.rows {
        *counts.entry(signature(row, with_weight)).or_insert(0) += 1;
    }
    counts
}

fn diff_count(left: &HashMap<String, i32>, right: &HashMap<String, i32>) -> usize {
    left.iter()
        .map(|(sig, count)| (count - right.get(sig).copied().unwrap_or(0)).max(0) as usize)
        .sum()
}

fn signature(row: &NormRow, with_weight: bool) -> String {
    match row {
        NormRow::EmptySet { .. } => "empty".to_string(),
        NormRow::RestTimer { .. } => "rest".to_string(),
        NormRow::ExerciseNote { .. } => "note".to_string(),
        NormRow::Unwritten { .. } => "unwritten".to_string(),
        NormRow::Set(set) => {
            let kind = match set.kind {
                SetKind::Working => "working",
                SetKind::Warmup => "warmup",
                SetKind::Drop => "drop",
                SetKind::Failure => "failure",
            };
            let (reps, weight, distance, seconds) = match &set.parsed.body {
                SetBody::Load { weight, reps, .. } => (Some(*reps), *weight, None, None),
                SetBody::Timed { duration } => (None, None, None, Some(duration.clone())),
                SetBody::Distance { distance } => (None, None, Some(distance.clone()), None),
                SetBody::Cardio {
                    distance,
                    duration,
                    load,
                } => (
                    None,
                    load.map(|load| load.weight),
                    Some(distance.clone()),
                    Some(duration.clone()),
                ),
                SetBody::Labeled { label, value } => {
                    return format!("labeled:{kind}:{label:?}:{value}");
                }
            };
            let weight = if with_weight {
                weight.map(f64::to_bits).unwrap_or(0)
            } else {
                0
            };
            format!(
                "{kind}|reps={reps:?}|w={weight}|d={distance:?}|s={seconds:?}|warm={} ",
                set.parsed.warmup
            )
        }
    }
}

#[test]
fn rejected_inputs_produce_no_files() {
    let header_b = "Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n";
    let good = format!("{header_b}2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,\n");
    assert!(plan(good.as_bytes(), &london_units(), &VaultIndex::default()).is_ok());

    let cases: Vec<(&str, Vec<u8>, ImportOptions)> = vec![
        (
            "strong-a-12",
            b"Date;Workout Name;Exercise Name;Set Order;Weight;Weight Unit;Reps;Distance;Distance Unit;Seconds;Notes;Workout Notes\n".to_vec(),
            london(),
        ),
        (
            "strong-a-14",
            b"Date;Workout Name;Exercise Name;Set Order;Weight;Weight Unit;Reps;RPE;Distance;Distance Unit;Seconds;Notes;Workout Notes;Workout Duration\n".to_vec(),
            london(),
        ),
        (
            "translated",
            b"Datum,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n".to_vec(),
            london_units(),
        ),
        (
            "extra-column",
            b"Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,RPE,Notes\n".to_vec(),
            london_units(),
        ),
        (
            "comma-decimal",
            format!("{header_b}2024-01-08 06:45:00,Morning,45m,Squat,1,\"12,5\",5,0,0,,,\n").into_bytes(),
            london_units(),
        ),
        (
            "bad-set-order",
            format!("{header_b}2024-01-08 06:45:00,Morning,45m,Squat,X,100,5,0,0,,,\n2024-01-08 06:45:00,Morning,45m,Squat,w,80,5,0,0,,,\n").into_bytes(),
            london_units(),
        ),
        (
            "t-date",
            format!("{header_b}2024-01-08T06:45:00,Morning,45m,Squat,1,100,5,0,0,,,\n").into_bytes(),
            london_units(),
        ),
        ("unclosed", b"Date,Workout Name\n\"abc,def\n".to_vec(), london()),
        ("not-utf8", vec![0xff, 0xfe, b',', b'\n'], london()),
    ];
    for (name, csv, opts) in cases {
        let err = plan(&csv, &opts, &VaultIndex::default()).expect_err(name);
        assert!(err.produces_no_files(), "{name}");
        match name {
            "strong-a-12" | "strong-a-14" => {
                assert!(matches!(
                    err,
                    ImportError::UnsupportedLayout {
                        layout: "strong-a",
                        ..
                    }
                ));
            }
            "translated" | "extra-column" => {
                assert!(matches!(err, ImportError::UnknownLayout { .. }));
            }
            "comma-decimal" | "bad-set-order" | "t-date" => match err {
                ImportError::InvalidFields { faults } => {
                    assert!(!faults.is_empty(), "{name}");
                    if name == "bad-set-order" {
                        let lines: HashSet<_> = faults.iter().map(|fault| fault.line).collect();
                        assert_eq!(lines, HashSet::from([2, 3]));
                    }
                }
                other => panic!("{name}: {other}"),
            },
            "unclosed" => assert!(matches!(
                err,
                ImportError::UnclosedQuote { .. } | ImportError::Csv { .. }
            )),
            "not-utf8" => assert!(matches!(err, ImportError::NotUtf8)),
            _ => {}
        }
    }

    let missing_tz = ImportOptions {
        timezone: String::new(),
        weight_unit: Some(WeightUnit::Kg),
        distance_unit: Some(DistUnit::M),
        keep_source_copy: true,
        import_cross_source: false,
    };
    assert!(matches!(
        plan(good.as_bytes(), &missing_tz, &VaultIndex::default()).unwrap_err(),
        ImportError::TimezoneRequired
    ));
    assert!(matches!(
        plan(good.as_bytes(), &london(), &VaultIndex::default()).unwrap_err(),
        ImportError::WeightUnitRequired {
            layout: Layout::StrongB
        }
    ));
    let c = fixture("strong-sample-semicolon-metric.csv");
    assert!(matches!(
        plan(&c, &london_units(), &VaultIndex::default()).unwrap_err(),
        ImportError::WeightUnitUnexpected {
            layout: Layout::StrongC
        }
    ));
    assert!(matches!(
        plan(
            good.as_bytes(),
            &ImportOptions::new("Not/AZone")
                .weight_unit(WeightUnit::Kg)
                .distance_unit(DistUnit::M),
            &VaultIndex::default()
        )
        .unwrap_err(),
        ImportError::InvalidTimezone { .. }
    ));
}

#[test]
fn dst_fold_uses_the_earlier_offset_and_gap_shifts_forward() {
    let cases = [
        (
            "Europe/London",
            "2025-10-26 01:30:00",
            "2025-10-26T01:30:00+01:00",
            TzWarning::RepeatedHour {
                offset: "+01:00".to_string(),
            },
            "2025-10-26_013000",
        ),
        (
            "Europe/London",
            "2025-03-30 01:30:00",
            "2025-03-30T02:30:00+01:00",
            TzWarning::SkippedHour {
                shifted_to: "2025-03-30T02:30:00+01:00".to_string(),
            },
            "2025-03-30_013000",
        ),
        (
            "America/New_York",
            "2025-11-02 01:30:00",
            "2025-11-02T01:30:00-04:00",
            TzWarning::RepeatedHour {
                offset: "-04:00".to_string(),
            },
            "2025-11-02_013000",
        ),
        (
            "America/New_York",
            "2025-03-09 02:30:00",
            "2025-03-09T03:30:00-04:00",
            TzWarning::SkippedHour {
                shifted_to: "2025-03-09T03:30:00-04:00".to_string(),
            },
            "2025-03-09_023000",
        ),
    ];
    for (zone, wall, started_at, warning, stamp) in cases {
        let csv = format!(
            "Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n{wall},Lift,45m,Squat,1,100,5,0,0,,,\n"
        );
        let opts = ImportOptions::new(zone)
            .weight_unit(WeightUnit::Kg)
            .distance_unit(DistUnit::M);
        let workouts = normalize(csv.as_bytes(), &opts).unwrap();
        assert_eq!(workouts[0].started_at, started_at);
        assert_eq!(workouts[0].tz_warning, Some(warning.clone()));
        assert_eq!(workouts[0].title_date, &wall[..10]);
        assert_eq!(workouts[0].raw_started_at, wall);
        let planned = plan(csv.as_bytes(), &opts, &VaultIndex::default()).unwrap();
        assert!(
            planned
                .files
                .iter()
                .any(|file| file.relative_path.contains(stamp))
        );
        let projected = project(&planned).unwrap();
        assert_eq!(workouts, projected);
    }
}

#[test]
fn preview_reports_first_and_last_instants_and_paths_do_not_collide() {
    let csv = fixture("strong-sample-semicolon-metric.csv");
    let view = preview(&csv, &london(), &VaultIndex::default()).unwrap();
    let first = view.first.unwrap();
    let last = view.last.unwrap();
    assert_eq!(first.wall_time, "2024-11-28 17:36:08");
    assert_eq!(last.wall_time, "2025-09-15 19:24:40");
    assert_eq!(last.local, "2025-09-15T19:24:40+01:00");
    assert_eq!(last.utc, "2025-09-15T18:24:40Z");
    assert_eq!(
        view.assisted_exercises,
        vec!["Pull Up (Assisted)".to_string()]
    );

    let tiny = "Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n\
        2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,\n";
    let mut index = VaultIndex::default();
    index
        .workout_paths
        .push("workouts/2024-01-08_064500.workout.md".into());
    index
        .import_ids
        .push(("strong-existing".into(), "abc".into()));
    let planned = plan(tiny.as_bytes(), &london_units(), &index).unwrap();
    assert_eq!(planned.report.supplied_import_ids, 1);
    assert!(
        planned
            .files
            .iter()
            .any(|file| file.relative_path == "workouts/2024-01-08_064500-2.workout.md")
    );
    let no_copy = ImportOptions {
        keep_source_copy: false,
        ..london_units()
    };
    let planned = plan(tiny.as_bytes(), &no_copy, &VaultIndex::default()).unwrap();
    assert!(
        planned
            .files
            .iter()
            .all(|file| file.kind != FileKind::Source)
    );
}

#[test]
fn fractional_seconds_use_a_duration_label_and_partial_rows_keep_raw_cells() {
    let csv = "\
Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE
2024-06-01 10:00:00,Extra,30m,Plank,1,0,0,0,12.5,,,
2024-06-01 10:00:00,Extra,30m,Carry,1,24,0,40,90,,,
";
    let workouts = normalize(csv.as_bytes(), &london_units()).unwrap();
    let plank = workouts[0]
        .exercises
        .iter()
        .find(|exercise| exercise.name_view == "Plank")
        .unwrap();
    match &plank.rows[0] {
        NormRow::Set(set) => {
            assert!(!set.md_partial);
            assert_eq!(set.raw_line, "Duration: 12.5s");
        }
        other => panic!("{other:?}"),
    }
    let carry = workouts[0]
        .exercises
        .iter()
        .find(|exercise| exercise.name_view == "Carry")
        .unwrap();
    match &carry.rows[0] {
        NormRow::Set(set) => {
            assert!(!set.md_partial);
            assert_eq!(set.raw_line, "40m × 1:30 @24kg");
        }
        other => panic!("{other:?}"),
    }
    let projected =
        project(&plan(csv.as_bytes(), &london_units(), &VaultIndex::default()).unwrap()).unwrap();
    assert_eq!(workouts, projected);
}

fn hevy_fixture(name: &str) -> Vec<u8> {
    fs::read(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/hevy")
            .join(name),
    )
    .unwrap()
}

#[test]
fn hevy_kg_samples_round_trip_and_keep_superset_zero() {
    for name in ["hevy-sample.csv", "hevy-sample-descriptions.csv"] {
        let csv = hevy_fixture(name);
        let opts = london();
        let detected = detect(&csv).unwrap();
        assert_eq!(
            detected.layout,
            Layout::Hevy {
                weight: WeightUnit::Kg,
                distance: DistUnit::Km,
            }
        );
        let norm = normalize(&csv, &opts).unwrap();
        let planned = plan(&csv, &opts, &VaultIndex::default()).unwrap();
        let mut without_source = planned.clone();
        without_source
            .files
            .retain(|file| file.kind != FileKind::Source);
        assert_eq!(norm, project(&without_source).unwrap(), "{name}");
        let source = planned
            .files
            .iter()
            .find(|file| file.kind == FileKind::Source)
            .unwrap();
        assert_eq!(source.contents, csv);
        for file in planned
            .files
            .iter()
            .filter(|file| file.kind == FileKind::Workout)
        {
            let text = std::str::from_utf8(&file.contents).unwrap();
            let workout = norm
                .iter()
                .find(|workout| {
                    file.relative_path
                        .contains(&file_stamp(&workout.local_wall))
                })
                .unwrap_or_else(|| panic!("{name} {}", file.relative_path));
            assert_markdown_matches(text, workout);
            assert_eq!(
                text.lines()
                    .find(|line| line.starts_with("source:"))
                    .unwrap(),
                "source: hevy"
            );
            assert!(text.lines().any(|line| line.starts_with("ended_at:")));
        }
        let manifest_bytes = &planned
            .files
            .iter()
            .find(|file| file.kind == FileKind::Manifest)
            .unwrap()
            .contents;
        let manifest: syntax_workout_import::Manifest =
            serde_json::from_slice(manifest_bytes).unwrap();
        assert!(
            manifest.workouts.iter().any(|workout| {
                workout
                    .exercises
                    .iter()
                    .any(|exercise| exercise.rows.iter().any(|row| row.superset_id == Some(0)))
            }),
            "{name} should record superset_id 0 as Some(0)"
        );
        check_golden(name, &planned);
    }
}

#[test]
fn hevy_block_may_start_at_set_index_one() {
    let csv = "\
title,start_time,end_time,description,exercise_title,superset_id,exercise_notes,set_index,set_type,weight_kg,reps,distance_km,duration_seconds,rpe
StartAtOne,\"1 Jan 2024, 08:00\",\"1 Jan 2024, 08:20\",,Squat,,note,1,normal,40,5,0,0,
StartAtOne,\"1 Jan 2024, 08:00\",\"1 Jan 2024, 08:20\",,Squat,,note,2,normal,40,5,0,0,
";
    let norm = normalize(csv.as_bytes(), &london()).unwrap();
    assert_eq!(norm[0].exercises.len(), 1);
    assert_eq!(norm[0].exercises[0].rows.len(), 2);
    let planned = plan(csv.as_bytes(), &london(), &VaultIndex::default()).unwrap();
    let manifest: syntax_workout_import::Manifest = serde_json::from_slice(
        &planned
            .files
            .iter()
            .find(|file| file.kind == FileKind::Manifest)
            .unwrap()
            .contents,
    )
    .unwrap();
    let indexes: Vec<_> = manifest.workouts[0].exercises[0]
        .rows
        .iter()
        .filter_map(|row| {
            row.cells
                .iter()
                .find(|cell| cell.column == "set_index")
                .map(|cell| cell.raw.as_str())
        })
        .collect();
    assert_eq!(indexes, vec!["1", "2"]);
    assert_eq!(norm, project(&planned).unwrap());
}

#[test]
fn hevy_lb_fixture_rejects_illegal_set_type_then_round_trips_when_legal() {
    let csv = hevy_fixture("hevy-sample-lbs-synthetic.csv");
    let detected = detect(&csv).unwrap();
    assert_eq!(
        detected.layout,
        Layout::Hevy {
            weight: WeightUnit::Lbs,
            distance: DistUnit::Mi,
        }
    );
    let err = plan(&csv, &london(), &VaultIndex::default()).unwrap_err();
    assert!(err.produces_no_files());
    match err {
        ImportError::InvalidFields { faults } => {
            assert!(faults.iter().any(|fault| fault.column == "set_type"));
            assert!(faults.len() >= 3);
        }
        other => panic!("{other}"),
    }
    let legal = String::from_utf8(csv)
        .unwrap()
        .replace("drop_set", "dropset")
        .replace("garbage", "normal");
    let norm = normalize(legal.as_bytes(), &london()).unwrap();
    let planned = plan(legal.as_bytes(), &london(), &VaultIndex::default()).unwrap();
    assert_eq!(norm, project(&planned).unwrap());
    let markdown = norm_markdown(&planned);
    assert!(markdown.contains("135lbs × 8"));
    assert!(markdown.contains("1mi × 9:00"));
    assert!(markdown.contains("*warmup*"));
    for file in planned
        .files
        .iter()
        .filter(|file| file.kind == FileKind::Workout)
    {
        let text = std::str::from_utf8(&file.contents).unwrap();
        let workout = norm
            .iter()
            .find(|workout| {
                file.relative_path
                    .contains(&file_stamp(&workout.local_wall))
            })
            .unwrap();
        assert_markdown_matches(text, workout);
    }
}

#[test]
fn hevy_rejects_non_english_months() {
    let header = "title,start_time,end_time,description,exercise_title,superset_id,exercise_notes,set_index,set_type,weight_kg,reps,distance_km,duration_seconds,rpe\n";
    for start in [
        "1 Sept 2024, 10:00",
        "1 septembre 2024, 10:00",
        "1 Janvier 2024, 10:00",
        "01 Jan 2024, 10:00",
    ] {
        let csv = format!("{header}\"Lift\",\"{start}\",\"{start}\",,Squat,,,0,normal,20,5,0,0,\n");
        let err = plan(csv.as_bytes(), &london(), &VaultIndex::default()).unwrap_err();
        assert!(
            matches!(err, ImportError::InvalidFields { .. }),
            "{start}: {err}"
        );
    }
}

#[test]
fn header_only_csv_is_rejected() {
    let strong = b"Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n";
    let err = plan(strong, &london_units(), &VaultIndex::default()).unwrap_err();
    assert!(matches!(err, ImportError::NoWorkoutRows), "{err}");
    let hevy = b"title,start_time,end_time,description,exercise_title,superset_id,exercise_notes,set_index,set_type,weight_kg,reps,distance_km,duration_seconds,rpe\n";
    let err = plan(hevy, &london(), &VaultIndex::default()).unwrap_err();
    assert!(matches!(err, ImportError::NoWorkoutRows), "{err}");
}

#[test]
fn hevy_header_identification_is_independent_of_unit_options() {
    let cases = [
        ("weight_kg", "distance_km", WeightUnit::Kg, DistUnit::Km),
        ("weight_kg", "distance_miles", WeightUnit::Kg, DistUnit::Mi),
        ("weight_lbs", "distance_km", WeightUnit::Lbs, DistUnit::Km),
        (
            "weight_lbs",
            "distance_miles",
            WeightUnit::Lbs,
            DistUnit::Mi,
        ),
    ];
    for (weight, distance, weight_unit, distance_unit) in cases {
        let header = format!(
            "title,start_time,end_time,description,exercise_title,superset_id,exercise_notes,set_index,set_type,{weight},reps,{distance},duration_seconds,rpe\n"
        );
        let detected = detect(header.as_bytes()).unwrap();
        assert_eq!(
            detected.layout,
            Layout::Hevy {
                weight: weight_unit,
                distance: distance_unit,
            }
        );
        let err = plan(
            header.as_bytes(),
            &london().weight_unit(WeightUnit::Kg),
            &VaultIndex::default(),
        )
        .unwrap_err();
        assert!(
            matches!(err, ImportError::WeightUnitUnexpected { .. }),
            "{weight}/{distance}: {err}"
        );
    }
}

#[test]
fn hevy_unknown_unit_column_is_rejected_by_identify() {
    let prefix = "title,start_time,end_time,description,exercise_title,superset_id,exercise_notes,set_index,set_type";
    let cases = [
        format!("{prefix},weight_stone,reps,distance_km,duration_seconds,rpe\n"),
        format!("{prefix},weight_kg,reps,distance_yards,duration_seconds,rpe\n"),
    ];
    for header in cases {
        let err = detect(header.as_bytes()).unwrap_err();
        assert!(
            matches!(err, ImportError::UnknownLayout { .. }),
            "{header}: {err}"
        );
    }
}

#[test]
fn hevy_header_prefix_is_not_skipped() {
    let tail = "start_time,end_time,description,exercise_title,superset_id,exercise_notes,set_index,set_type,weight_kg,reps,distance_km,duration_seconds,rpe";
    let extra_prefix = format!("bonus,title,{tail}\n");
    let wrong_prefix = format!("session,{tail}\n");
    for header in [extra_prefix, wrong_prefix] {
        let err = detect(header.as_bytes()).unwrap_err();
        assert!(
            matches!(err, ImportError::UnknownLayout { .. }),
            "{header}: {err}"
        );
    }
}

#[test]
fn a_repeated_workout_key_is_rehashed_with_its_occurrence() {
    let csv = b"Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n\
        2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,\n\
        2024-01-09 07:00:00,Evening,30m,Bench,1,80,5,0,0,,,\n\
        2024-01-08 06:45:00,Morning,45m,Deadlift,1,120,3,0,0,,,\n";
    let planned = plan(csv, &london_units(), &VaultIndex::default()).unwrap();
    let ids: Vec<_> = planned
        .report
        .warnings
        .iter()
        .filter_map(|warning| match warning {
            syntax_workout_import::ImportWarning::SplitWorkout {
                workout_name,
                occurrence,
                ..
            } => Some((workout_name.clone(), *occurrence)),
            _ => None,
        })
        .collect();
    assert_eq!(ids, vec![("Morning".to_string(), 2)]);
    let manifest: syntax_workout_import::Manifest = serde_json::from_slice(
        &planned
            .files
            .iter()
            .find(|file| file.kind == FileKind::Manifest)
            .unwrap()
            .contents,
    )
    .unwrap();
    let mornings: Vec<_> = manifest
        .workouts
        .iter()
        .filter(|workout| workout.md_path.contains("2024-01-08"))
        .collect();
    assert_eq!(mornings.len(), 2);
    assert_ne!(mornings[0].import_id, mornings[1].import_id);
    assert_eq!(mornings[1].occurrence, 2);
}

#[test]
fn reimport_is_idempotent_and_conflicts_do_not_overwrite() {
    let csv = b"Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n\
        2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,\n\
        2024-01-09 07:00:00,Evening,30m,Bench,1,80,5,0,0,,,\n";
    let opts = london_units();
    let first = plan(csv, &opts, &VaultIndex::default()).unwrap();
    assert_eq!(
        first
            .files
            .iter()
            .filter(|file| file.kind == FileKind::Workout)
            .count(),
        2
    );
    let manifest: syntax_workout_import::Manifest = serde_json::from_slice(
        &first
            .files
            .iter()
            .find(|file| file.kind == FileKind::Manifest)
            .unwrap()
            .contents,
    )
    .unwrap();
    let mut index = VaultIndex::default();
    for workout in &manifest.workouts {
        index
            .import_ids
            .push((workout.import_id.clone(), workout.md_sha256.clone()));
        index.workout_paths.push(workout.md_path.clone());
    }
    let second = plan(csv, &opts, &index).unwrap();
    assert!(
        second.files.is_empty(),
        "re-import wrote {:?}",
        second
            .files
            .iter()
            .map(|file| &file.relative_path)
            .collect::<Vec<_>>()
    );
    assert_eq!(second.report.already_imported.len(), 2);
    assert!(second.report.conflicts.is_empty());

    index.import_ids[0].1 = "0".repeat(64);
    let conflicted = plan(csv, &opts, &index).unwrap();
    assert_eq!(conflicted.report.conflicts.len(), 1);
    assert_eq!(conflicted.report.already_imported.len(), 1);
    let conflict_id = &conflicted.report.conflicts[0].import_id;
    assert!(
        conflicted
            .files
            .iter()
            .filter(|file| file.kind == FileKind::Workout)
            .all(|file| !manifest.workouts.iter().any(|workout| {
                workout.import_id == *conflict_id && workout.md_path == file.relative_path
            }))
    );
    assert!(
        !conflicted.files.iter().any(|file| {
            manifest.workouts.iter().any(|workout| {
                workout.import_id == *conflict_id && file.relative_path == workout.md_path
            })
        }),
        "a conflict must not emit the existing path"
    );
}

#[test]
fn cross_source_duplicate_is_skipped_unless_requested() {
    let csv = b"title,start_time,end_time,description,exercise_title,superset_id,exercise_notes,set_index,set_type,weight_kg,reps,distance_km,duration_seconds,rpe\n\
        Morning,\"8 Jan 2024, 06:45\",\"8 Jan 2024, 07:30\",,Squat,, ,0,normal,100,5,0,0,\n";
    let mut index = VaultIndex::default();
    index.workouts.push(syntax_workout_import::IndexedWorkout {
        import_id: "strong-aaaaaaaaaaaaaaaa".into(),
        md_sha256: "abc".into(),
        source: "strong".into(),
        name: "Morning".into(),
        local_wall: "2024-01-08 06:45:00".into(),
        md_path: String::new(),
    });
    let skipped = plan(csv, &london(), &index).unwrap();
    assert!(skipped.files.is_empty());
    assert_eq!(skipped.report.cross_source_skipped.len(), 1);
    let imported = plan(csv, &london().import_cross_source(true), &index).unwrap();
    assert!(
        imported
            .files
            .iter()
            .any(|file| file.kind == FileKind::Workout)
    );
    index.workouts[0].local_wall = "2024-01-08 06:47:00".into();
    let at_two_minutes = plan(csv, &london(), &index).unwrap();
    assert!(
        at_two_minutes
            .files
            .iter()
            .any(|file| file.kind == FileKind::Workout),
        "a start 120 seconds away is not a cross-source duplicate"
    );
}

#[test]
fn public_types_are_send_and_sync() {
    fn assert_send_sync<T: Send + Sync + 'static>() {}
    assert_send_sync::<ImportError>();
    assert_send_sync::<syntax_workout_import::ImportPlan>();
    assert_send_sync::<ImportOptions>();
}
