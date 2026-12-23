//! End-to-end tests for the `syntax-import` binary.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_syntax-import"))
}

fn fixture(rel: &str) -> String {
    format!("{}/tests/fixtures/{rel}", env!("CARGO_MANIFEST_DIR"))
}

fn roundtrip(rel: &str, extra: &[&str]) -> std::process::Output {
    let mut command = bin();
    command
        .arg("roundtrip")
        .arg(fixture(rel))
        .arg("--tz")
        .arg("Europe/London");
    command.args(extra);
    command.output().unwrap()
}

#[test]
fn roundtrip_accepts_the_six_valid_fixtures_and_rejects_the_lb_synthetic() {
    let strong_units = ["--weight-unit", "kg", "--distance-unit", "m"];
    let cases = [
        ("strong/strong-sample.csv", strong_units.as_slice(), true),
        ("strong/strong-sample-semicolon-metric.csv", &[], true),
        (
            "strong/strong-sample-comma-10col.csv",
            strong_units.as_slice(),
            true,
        ),
        ("strong/strong-c-setcodes-synthetic.csv", &[], true),
        ("hevy/hevy-sample.csv", &[], true),
        ("hevy/hevy-sample-descriptions.csv", &[], true),
        ("hevy/hevy-sample-lbs-synthetic.csv", &[], false),
    ];
    for (path, extra, ok) in cases {
        let output = roundtrip(path, extra);
        let status = output.status.code();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        if ok {
            assert_eq!(status, Some(0), "{path}\n{stderr}");
            assert!(stdout.contains("roundtrip ok"), "{path}: {stdout}");
        } else {
            assert_eq!(status, Some(1), "{path}");
            assert!(
                stderr.contains("set_type"),
                "expected the rejection reason, got {stderr}"
            );
        }
    }
}

const TINY_CSV: &str = "\
Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE
2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,
2024-01-09 07:00:00,Evening,30m,Bench,1,80,5,0,0,,,
";

fn scratch() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("syntax-import-{nanos}-{n}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn plan_into(csv: &Path, out: &Path) -> std::process::Output {
    bin()
        .arg("plan")
        .arg(csv)
        .arg("--tz")
        .arg("Europe/London")
        .arg("--weight-unit")
        .arg("kg")
        .arg("--distance-unit")
        .arg("m")
        .arg("--out")
        .arg(out)
        .output()
        .unwrap()
}

fn write_csv(dir: &Path, csv: &str) -> PathBuf {
    let path = dir.join("input.csv");
    fs::write(&path, csv).unwrap();
    path
}

fn tree(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files = Vec::new();
    fn walk(root: &Path, dir: &Path, files: &mut Vec<(String, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let rel = path
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let kind = entry.file_type().unwrap();
            if kind.is_symlink() {
                files.push((rel, b"symlink".to_vec()));
            } else if kind.is_dir() {
                walk(root, &path, files);
            } else {
                files.push((rel, fs::read(&path).unwrap()));
            }
        }
    }
    if dir.exists() {
        walk(dir, dir, &mut files);
    }
    files
}

#[test]
fn second_import_into_the_same_directory_writes_nothing() {
    let root = scratch();
    let out = root.join("vault");
    fs::create_dir(&out).unwrap();
    let csv = write_csv(&root, TINY_CSV);
    let first = plan_into(&csv, &out);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let stdout = String::from_utf8_lossy(&first.stdout);
    assert!(stdout.contains("new files: 4"), "{stdout}");
    let snapshot = tree(&out);
    assert_eq!(
        snapshot
            .iter()
            .filter(|(path, _)| path.ends_with(".workout.md"))
            .count(),
        2
    );

    let second = plan_into(&csv, &out);
    let stdout = String::from_utf8_lossy(&second.stdout);
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert_eq!(second.status.code(), Some(0), "{stderr}\n{stdout}");
    assert!(stdout.contains("new files: 0"), "{stdout}");
    assert_eq!(tree(&out), snapshot);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_edited_workout_is_a_conflict_and_is_not_overwritten() {
    let root = scratch();
    let out = root.join("vault");
    fs::create_dir(&out).unwrap();
    let csv = write_csv(&root, TINY_CSV);
    let first = plan_into(&csv, &out);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let workout = tree(&out)
        .into_iter()
        .find(|(path, _)| path.ends_with(".workout.md"))
        .unwrap()
        .0;
    let path = out.join(&workout);
    let mut edited = fs::read(&path).unwrap();
    edited.extend_from_slice(b"\nedited: yes\n");
    fs::write(&path, &edited).unwrap();

    let second = plan_into(&csv, &out);
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert_ne!(second.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("conflict"), "{stderr}");
    assert_eq!(fs::read(&path).unwrap(), edited);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_symlink_at_the_target_path_is_refused() {
    let root = scratch();
    let csv = write_csv(
        &root,
        "\
Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE
2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,
",
    );
    let outside = root.join("outside.md");
    fs::write(&outside, b"leave-this-file-alone").unwrap();

    let out = root.join("vault");
    fs::create_dir_all(out.join("workouts")).unwrap();
    let link = out.join("workouts/2024-01-08_064500.workout.md");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    let output = plan_into(&csv, &out);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("symlink"), "{stderr}");
    assert_eq!(fs::read(&outside).unwrap(), b"leave-this-file-alone");
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let out_parent = root.join("vault-parent");
    let real = root.join("real-workouts");
    fs::create_dir_all(&out_parent).unwrap();
    fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, out_parent.join("workouts")).unwrap();
    let output = plan_into(&csv, &out_parent);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("symlink"), "{stderr}");
    assert!(
        fs::read_dir(&real).unwrap().next().is_none(),
        "a symlinked workouts directory was written through"
    );
    let _ = fs::remove_dir_all(&root);
}

fn mtime(path: &Path) -> SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

fn sidecar_paths(out: &Path) -> Vec<PathBuf> {
    tree(out)
        .into_iter()
        .map(|(path, _)| path)
        .filter(|path| path.ends_with("manifest.json") || path.ends_with("source.csv"))
        .map(|path| out.join(path))
        .collect()
}

#[test]
fn restoring_a_deleted_workout_rewrites_only_that_file() {
    let root = scratch();
    let out = root.join("vault");
    fs::create_dir(&out).unwrap();
    let csv = write_csv(&root, TINY_CSV);
    let first = plan_into(&csv, &out);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let workouts: Vec<_> = tree(&out)
        .into_iter()
        .map(|(path, _)| path)
        .filter(|path| path.ends_with(".workout.md"))
        .collect();
    assert_eq!(workouts.len(), 2);
    let removed = out.join(&workouts[0]);
    let removed_rel = workouts[0].clone();
    fs::remove_file(&removed).unwrap();
    let sidecars: Vec<_> = sidecar_paths(&out)
        .into_iter()
        .map(|path| (path.clone(), fs::read(&path).unwrap(), mtime(&path)))
        .collect();
    let before = tree(&out);

    let second = plan_into(&csv, &out);
    let stdout = String::from_utf8_lossy(&second.stdout);
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert_eq!(second.status.code(), Some(0), "{stderr}\n{stdout}");
    assert!(stdout.contains("new files: 1"), "{stdout}");
    assert!(out.join(&removed_rel).is_file());
    for (path, bytes, stamp) in &sidecars {
        assert_eq!(fs::read(path).unwrap(), *bytes);
        assert_eq!(mtime(path), *stamp);
    }
    let mut after = tree(&out);
    after.retain(|(path, _)| path != &removed_rel);
    assert_eq!(after, before);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn an_edited_sidecar_is_a_conflict_and_writes_nothing() {
    let root = scratch();
    let out = root.join("vault");
    fs::create_dir(&out).unwrap();
    let csv = write_csv(&root, TINY_CSV);
    let first = plan_into(&csv, &out);
    assert_eq!(
        first.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let workout = tree(&out)
        .into_iter()
        .find(|(path, _)| path.ends_with(".workout.md"))
        .unwrap()
        .0;
    fs::remove_file(out.join(&workout)).unwrap();
    let manifest = sidecar_paths(&out)
        .into_iter()
        .find(|path| path.ends_with("manifest.json"))
        .unwrap();
    let mut edited = fs::read(&manifest).unwrap();
    edited.extend_from_slice(b"\n");
    fs::write(&manifest, &edited).unwrap();
    let source = sidecar_paths(&out)
        .into_iter()
        .find(|path| path.ends_with("source.csv"))
        .unwrap();
    let source_bytes = fs::read(&source).unwrap();
    let source_stamp = mtime(&source);

    let second = plan_into(&csv, &out);
    let stderr = String::from_utf8_lossy(&second.stderr);
    assert_ne!(second.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("conflict"), "{stderr}");
    assert!(
        !out.join(&workout).exists(),
        "a file before the conflict was written"
    );
    assert_eq!(fs::read(&manifest).unwrap(), edited);
    assert_eq!(fs::read(&source).unwrap(), source_bytes);
    assert_eq!(mtime(&source), source_stamp);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn a_symlinked_out_directory_is_refused() {
    let root = scratch();
    let real = root.join("real");
    fs::create_dir(&real).unwrap();
    let out = root.join("vault");
    std::os::unix::fs::symlink(&real, &out).unwrap();
    let csv = write_csv(&root, TINY_CSV);
    let output = plan_into(&csv, &out);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(output.status.code(), Some(0), "{stderr}");
    assert!(stderr.contains("symlink"), "{stderr}");
    assert!(
        fs::read_dir(&real).unwrap().next().is_none(),
        "writes followed a symlink at --out"
    );
    let _ = fs::remove_dir_all(&root);
}
