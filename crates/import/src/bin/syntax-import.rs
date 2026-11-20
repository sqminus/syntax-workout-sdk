use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use syntax_workout_import::{
    DistUnit, ImportOptions, VaultIndex, WeightUnit, detect, normalize, plan, project,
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
    Plan {
        file: PathBuf,
        #[arg(long)]
        tz: String,
        #[arg(long, value_enum)]
        weight_unit: Option<MassArg>,
        #[arg(long, value_enum)]
        distance_unit: Option<DistArg>,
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
            match plan(
                &bytes,
                &options(&tz, weight_unit, distance_unit),
                &VaultIndex::default(),
            ) {
                Ok(planned) => {
                    println!(
                        "workouts: {} new files: {}",
                        planned.report.workout_count,
                        planned.files.len()
                    );
                    for planned_file in &planned.files {
                        println!("{}", planned_file.relative_path);
                        if !dry_run {
                            let path = out.join(&planned_file.relative_path);
                            if let Some(parent) = path.parent()
                                && let Err(err) = fs::create_dir_all(parent)
                            {
                                eprintln!("{err}");
                                return ExitCode::from(1);
                            }
                            if let Err(err) = fs::write(&path, &planned_file.contents) {
                                eprintln!("{err}");
                                return ExitCode::from(1);
                            }
                        }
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

fn read(path: &PathBuf) -> Result<Vec<u8>, String> {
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
