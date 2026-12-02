//! `syntax-import`: detect, plan, and write a Strong or Hevy CSV import into a vault.
//!
//! The library plans; this binary does the file I/O and refuses to follow symlinks.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use sha2::{Digest, Sha256};
use syntax_workout_import::{
    DistUnit, ImportOptions, ImportPlan, IndexedFile, IndexedWorkout, VaultIndex, WeightUnit,
    detect, normalize, plan, project,
};
use syntax_workout_markdown::{Editability, MarkdownDocument};

#[derive(Parser)]
#[command(name = "syntax-import")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print the detected CSV layout.
    Detect { file: PathBuf },
    /// Plan the files an import would write.
    ///
    /// `--out` must be a real directory. The command refuses to follow a symlink
    /// at `--out` itself or at any path inside it.
    Plan {
        file: PathBuf,
        #[arg(long)]
        tz: String,
        #[arg(long, value_enum)]
        weight_unit: Option<MassArg>,
        #[arg(long, value_enum)]
        distance_unit: Option<DistArg>,
        /// Directory that receives the files. Must not itself be a symlink.
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Compare normalize(csv) with project(plan(csv)). Exit 1 on rejection or mismatch.
    Roundtrip {
        file: PathBuf,
        #[arg(long)]
        tz: String,
        #[arg(long, value_enum)]
        weight_unit: Option<MassArg>,
        #[arg(long, value_enum)]
        distance_unit: Option<DistArg>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum MassArg {
    Kg,
    Lbs,
}

#[derive(Clone, Copy, ValueEnum)]
enum DistArg {
    Km,
    Mi,
    M,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Detect { file } => {
            match read(&file).and_then(|bytes| detect(&bytes).map_err(|err| err.to_string())) {
                Ok(detected) => {
                    println!("layout: {}", detected.layout.as_str());
                    println!("delimiter: {}", detected.delimiter as char);
                    println!("bom: {}", detected.bom);
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
        Command::Plan {
            file,
            tz,
            weight_unit,
            distance_unit,
            out,
            dry_run,
        } => {
            let bytes = match read(&file) {
                Ok(bytes) => bytes,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            if let Err(err) = refuse_symlink_out(&out) {
                eprintln!("{err}");
                return ExitCode::from(1);
            }
            let index = match index_vault(&out) {
                Ok(index) => index,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            match plan(&bytes, &options(&tz, weight_unit, distance_unit), &index) {
                Ok(planned) => {
                    println!(
                        "workouts: {} new files: {}",
                        planned.report.workout_count,
                        planned.files.len()
                    );
                    println!(
                        "already imported: {}",
                        planned.report.already_imported.len()
                    );
                    println!("conflicts: {}", planned.report.conflicts.len());
                    for conflict in &planned.report.conflicts {
                        eprintln!(
                            "conflict {}: existing sha {} new sha {}",
                            conflict.import_id, conflict.existing_sha256, conflict.new_sha256
                        );
                    }
                    for planned_file in &planned.files {
                        println!("{}", planned_file.relative_path);
                    }
                    if dry_run {
                        return if planned.report.conflicts.is_empty() {
                            ExitCode::SUCCESS
                        } else {
                            ExitCode::from(1)
                        };
                    }
                    if let Err(err) = commit_plan(&out, &planned) {
                        eprintln!("{err}");
                        return ExitCode::from(1);
                    }
                    ExitCode::SUCCESS
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
        Command::Roundtrip {
            file,
            tz,
            weight_unit,
            distance_unit,
        } => {
            let bytes = match read(&file) {
                Ok(bytes) => bytes,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            let opts = options(&tz, weight_unit, distance_unit);
            let normalized = match normalize(&bytes, &opts) {
                Ok(workouts) => workouts,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            // Roundtrip compares a fresh plan with normalize. It does not write a vault.
            let planned = match plan(&bytes, &opts, &VaultIndex::default()) {
                Ok(planned) => planned,
                Err(err) => {
                    eprintln!("{err}");
                    return ExitCode::from(1);
                }
            };
            for planned_file in planned
                .files
                .iter()
                .filter(|file| file.kind == syntax_workout_import::FileKind::Workout)
            {
                let text = match std::str::from_utf8(&planned_file.contents) {
                    Ok(text) => text,
                    Err(err) => {
                        eprintln!("{} is not utf-8: {err}", planned_file.relative_path);
                        return ExitCode::from(1);
                    }
                };
                let doc = MarkdownDocument::parse(text);
                if !doc.covers_source() || doc.editability() != &Editability::Editable {
                    eprintln!("{} is not editable", planned_file.relative_path);
                    return ExitCode::from(1);
                }
            }
            match project(&planned) {
                Ok(projected) if projected == normalized => {
                    println!("roundtrip ok: {} workouts", normalized.len());
                    ExitCode::SUCCESS
                }
                Ok(projected) => {
                    eprintln!(
                        "roundtrip mismatch: normalize produced {} workouts, project produced {}",
                        normalized.len(),
                        projected.len()
                    );
                    for (index, (left, right)) in normalized.iter().zip(&projected).enumerate() {
                        if left != right {
                            eprintln!("first mismatch at workout {index} {}", left.import_id);
                            eprintln!("normalize title: {} {}", left.title_date, left.title);
                            eprintln!("project title: {} {}", right.title_date, right.title);
                            break;
                        }
                    }
                    ExitCode::from(1)
                }
                Err(err) => {
                    eprintln!("{err}");
                    ExitCode::from(1)
                }
            }
        }
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|err| format!("{}: {err}", path.display()))
}

fn options(tz: &str, weight: Option<MassArg>, distance: Option<DistArg>) -> ImportOptions {
    let mut opts = ImportOptions::new(tz);
    if let Some(weight) = weight {
        opts = opts.weight_unit(match weight {
            MassArg::Kg => WeightUnit::Kg,
            MassArg::Lbs => WeightUnit::Lbs,
        });
    }
    if let Some(distance) = distance {
        opts = opts.distance_unit(match distance {
            DistArg::Km => DistUnit::Km,
            DistArg::Mi => DistUnit::Mi,
            DistArg::M => DistUnit::M,
        });
    }
    opts
}

/// Read workouts and sidecars without following symlinks.
fn index_vault(out: &Path) -> Result<VaultIndex, String> {
    let mut index = VaultIndex::default();
    index_workouts(out, &mut index)?;
    index_sidecars(out, &mut index)?;
    Ok(index)
}

fn index_workouts(out: &Path, index: &mut VaultIndex) -> Result<(), String> {
    let workouts = out.join("workouts");
    match fs::symlink_metadata(&workouts) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => return Ok(()),
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(format!("{}: {err}", workouts.display())),
    }
    let mut entries = fs::read_dir(&workouts)
        .map_err(|err| format!("{}: {err}", workouts.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("{}: {err}", workouts.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry
            .file_type()
            .map_err(|err| format!("{}: {err}", entry.path().display()))?;
        if file_type.is_symlink() || !file_type.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.ends_with(".workout.md") {
            continue;
        }
        let relative = format!("workouts/{name}");
        index.workout_paths.push(relative.clone());
        let bytes =
            fs::read(entry.path()).map_err(|err| format!("{}: {err}", entry.path().display()))?;
        if let Some(workout) = index_workout(&bytes, &relative) {
            index
                .import_ids
                .push((workout.import_id.clone(), workout.md_sha256.clone()));
            index.workouts.push(workout);
        }
    }
    Ok(())
}

fn index_sidecars(out: &Path, index: &mut VaultIndex) -> Result<(), String> {
    let root = out.join(".syntax");
    match fs::symlink_metadata(&root) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => return Ok(()),
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(format!("{}: {err}", root.display())),
    }
    index_tree(out, &root, index)
}

fn index_tree(vault: &Path, dir: &Path, index: &mut VaultIndex) -> Result<(), String> {
    let mut entries = fs::read_dir(dir)
        .map_err(|err| format!("{}: {err}", dir.display()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("{}: {err}", dir.display()))?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry
            .file_type()
            .map_err(|err| format!("{}: {err}", entry.path().display()))?;
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            index_tree(vault, &entry.path(), index)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let relative = path
            .strip_prefix(vault)
            .map_err(|_| format!("{} is outside {}", path.display(), vault.display()))?
            .to_string_lossy()
            .replace('\\', "/");
        if !(relative.ends_with("/manifest.json") || relative.ends_with("/source.csv")) {
            continue;
        }
        let contents = fs::read(&path).map_err(|err| format!("{}: {err}", path.display()))?;
        index.existing_files.push(IndexedFile {
            relative_path: relative,
            contents,
        });
    }
    Ok(())
}

fn index_workout(bytes: &[u8], relative: &str) -> Option<IndexedWorkout> {
    let text = std::str::from_utf8(bytes).ok()?;
    let doc = MarkdownDocument::parse(text);
    let mut import_id = None;
    let mut source = None;
    for entry in doc.metadata() {
        if entry.key == "import_id" {
            import_id = Some(entry.value);
        } else if entry.key == "source" {
            source = Some(entry.value);
        }
    }
    let file_name = Path::new(relative).file_name()?.to_str()?;
    Some(IndexedWorkout {
        import_id: import_id?,
        md_sha256: sha256_hex(bytes),
        source: source.unwrap_or_default(),
        name: doc
            .heading()
            .map(|heading| heading.title)
            .unwrap_or_default(),
        local_wall: local_wall_from_name(file_name).unwrap_or_default(),
        md_path: relative.to_string(),
    })
}

fn local_wall_from_name(file_name: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".workout.md")?;
    let stamp = match stem.rsplit_once('-') {
        Some((head, tail)) if tail.chars().all(|ch| ch.is_ascii_digit()) && head.len() == 17 => {
            head
        }
        _ => stem,
    };
    if stamp.len() != 17 || stamp.as_bytes().get(10) != Some(&b'_') {
        return None;
    }
    let hms = &stamp[11..];
    if !hms.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some(format!(
        "{} {}:{}:{}",
        &stamp[..10],
        &hms[..2],
        &hms[2..4],
        &hms[4..]
    ))
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn refuse_symlink_out(out: &Path) -> Result<(), String> {
    match fs::symlink_metadata(out) {
        Ok(meta) if meta.file_type().is_symlink() => Err(format!(
            "refusing to write through symlink {}",
            out.display()
        )),
        _ => Ok(()),
    }
}

/// Write every planned file, or nothing.
///
/// Conflicts are decided before the first `create_new`. An existing target is
/// also rejected before any byte is written.
fn commit_plan(out: &Path, planned: &ImportPlan) -> Result<(), String> {
    if !planned.report.conflicts.is_empty() {
        return Err("refusing to write because the plan has a conflict".into());
    }
    refuse_symlink_out(out)?;
    match fs::symlink_metadata(out) {
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => return Err(format!("{} is not a directory", out.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(out).map_err(|err| format!("{}: {err}", out.display()))?;
        }
        Err(err) => return Err(format!("{}: {err}", out.display())),
    }
    for planned_file in &planned.files {
        reject_symlinks(out, &planned_file.relative_path)?;
        let path = out.join(&planned_file.relative_path);
        match fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(format!("{} already exists", path.display()));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("{}: {err}", path.display())),
        }
    }
    for planned_file in &planned.files {
        write_new(out, &planned_file.relative_path, &planned_file.contents)?;
    }
    Ok(())
}

fn reject_symlinks(out: &Path, relative: &str) -> Result<(), String> {
    let mut cursor = out.to_path_buf();
    for component in Path::new(relative).components() {
        cursor.push(component);
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "refusing to write through symlink {}",
                    cursor.display()
                ));
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(format!("{}: {err}", cursor.display())),
        }
    }
    Ok(())
}

fn write_new(out: &Path, relative: &str, bytes: &[u8]) -> Result<(), String> {
    reject_symlinks(out, relative)?;
    let path = out.join(relative);
    if let Some(parent) = path.parent() {
        create_real_dirs(out, parent)?;
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|err| format!("{}: {err}", path.display()))?;
    file.write_all(bytes)
        .map_err(|err| format!("{}: {err}", path.display()))
}

fn create_real_dirs(out: &Path, dir: &Path) -> Result<(), String> {
    let relative = dir
        .strip_prefix(out)
        .map_err(|_| format!("{} is outside {}", dir.display(), out.display()))?;
    let mut cursor = out.to_path_buf();
    for component in relative.components() {
        cursor.push(component);
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(format!(
                    "refusing to write through symlink {}",
                    cursor.display()
                ));
            }
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(format!("{} is not a directory", cursor.display())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&cursor).map_err(|err| format!("{}: {err}", cursor.display()))?;
            }
            Err(err) => return Err(format!("{}: {err}", cursor.display())),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{commit_plan, write_new};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    use syntax_workout_import::{
        FileKind, ImportConflict, ImportPlan, ImportReport, Layout, PlannedFile,
    };

    fn scratch() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("syntax-import-write-{nanos}-{n}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn report(conflicts: Vec<ImportConflict>) -> ImportReport {
        ImportReport {
            layout: Layout::StrongB,
            delimiter: b',',
            bom: false,
            source_sha256: String::new(),
            batch_id: String::new(),
            workout_count: 0,
            sidecar_only_rows: 0,
            md_partial_rows: 0,
            warnings: Vec::new(),
            supplied_import_ids: 0,
            already_imported: Vec::new(),
            conflicts,
            cross_source_skipped: Vec::new(),
        }
    }

    #[test]
    fn exclusive_write_leaves_an_existing_target_unchanged() {
        let out = scratch();
        fs::create_dir_all(out.join("workouts")).unwrap();
        let path = out.join("workouts/already.workout.md");
        fs::write(&path, b"keep-me").unwrap();
        let err = write_new(&out, "workouts/already.workout.md", b"overwrite").unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(fs::read(&path).unwrap(), b"keep-me");
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_conflict_is_refused_before_any_planned_file_is_written() {
        let out = scratch();
        let plan = ImportPlan {
            files: vec![
                PlannedFile {
                    relative_path: "workouts/first.workout.md".into(),
                    contents: b"new workout".to_vec(),
                    kind: FileKind::Workout,
                },
                PlannedFile {
                    relative_path: ".syntax/imports/batch/manifest.json".into(),
                    contents: b"{}\n".to_vec(),
                    kind: FileKind::Manifest,
                },
            ],
            report: report(vec![ImportConflict {
                import_id: ".syntax/imports/batch/manifest.json".into(),
                existing_sha256: "old".into(),
                new_sha256: "new".into(),
            }]),
        };
        let err = commit_plan(&out, &plan).unwrap_err();
        assert!(err.contains("conflict"), "{err}");
        assert!(!out.join("workouts/first.workout.md").exists());
        assert!(!out.join(".syntax").exists());
        let _ = fs::remove_dir_all(&out);
    }
}
