//! `syntax`: query and plan a Syntax workout vault from the shell or an MCP
//! client.
//!
//! The binary is a thin wrapper over [`run`]. Each subcommand in [`commands`]
//! returns JSON plus a text rendering, so `--json` output and the MCP server
//! ([`mcp`]) share one implementation and one JSON shape. Workouts are read
//! with `syntax-workout-markdown`; plans and routines go through [`plan`] and
//! [`routine`].
//!
//! # Example
//!
//! ```
//! let mut stdout = Vec::new();
//! let mut stderr = Vec::new();
//! let code = syntax_cli::run(
//!     vec!["--version".into()],
//!     None,
//!     &mut std::io::empty(),
//!     &mut stdout,
//!     &mut stderr,
//! );
//! assert_eq!(code, 0);
//! assert_eq!(String::from_utf8(stdout).unwrap(), format!("syntax {}\n", syntax_cli::VERSION));
//! ```

pub mod args;
pub mod catalog;
pub mod commands;
pub mod date;
pub mod mcp;
pub mod plan;
pub mod routine;
pub mod validate;
pub mod vault;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use args::Args;
use commands::{
    CommandError, CommandResult, ExerciseAdd, GoalSet, NextSet, RoutineSet, ScheduleSet,
};
use vault::Vault;

/// Environment variable that names the vault root.
pub const VAULT_ENV: &str = "SYNTAX_VAULT";
/// Crate version, printed by `syntax --version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `syntax --help` text.
pub const USAGE: &str = "\
syntax — query and plan a Syntax workout vault

Usage:
  syntax summary   [--days N]
  syntax history   [--exercise NAME] [--limit N]
  syntax pr        [--exercise NAME]
  syntax exercises
  syntax exercises add --name NAME --type TYPE --primary M1,M2 [--secondary M3] [--equipment E1,E2] [--instructions STEP]... [--base-exercise NAME] [--update] [--force]
  syntax exercises rm  --name NAME
  syntax routine list
  syntax routine show <NAME_OR_SLUG>
  syntax routine set  --title T --exercise NAME... [--target MUSCLE:PCT...]
  syntax routine rm   <NAME_OR_SLUG>
  syntax goal list   [--status STATUS]
  syntax goal show   <ID_OR_SLUG>
  syntax goal set    --title T [--id ID] [--status STATUS] [--target-date YYYY-MM-DD] [--target STR] [--current STR] [--note N]
  syntax goal rm     <ID_OR_SLUG>
  syntax schedule list [--from YYYY-MM-DD] [--to YYYY-MM-DD] [--status STATUS]
  syntax schedule show <YYYY-MM-DD>
  syntax schedule set  --date YYYY-MM-DD --title T [--id ID] [--start HH:MM] [--duration MIN] [--routine R] [--goal G] [--status S] [--note N] [--exercise SPEC]...
  syntax schedule move --id ID --date YYYY-MM-DD
  syntax schedule rm   <YYYY-MM-DD>
  syntax validate  [PATH] [--strict]
  syntax next show
  syntax next set  --title T [--note N] [--scheduled YYYY-MM-DD] --exercise SPEC...
  syntax next clear
  syntax coach show
  syntax mcp

Global options:
  --vault PATH   vault root (default: $SYNTAX_VAULT, else .)
  --json         print JSON instead of text
  -h, --help     show this help
  -V, --version  show the version

Goals live in goals.md (status: active, completed, paused, archived); the
calendar lives in schedule.md (status: planned, completed, skipped). `goal set`
and `schedule set` update in place: omitted options keep their value, an empty
value (e.g. --note \"\") clears it, and --exercise replaces the whole list.
An exercise SPEC is `Name` or `Name | Target`, e.g. --exercise \"Back Squat | 5x5 @ 100kg\".
Volumes and e1RM (Epley, w × (1 + r/30)) are in kilograms; warmup sets are excluded.
";

/// Picks the vault: `--vault`, then `SYNTAX_VAULT`, then `.`.
pub fn resolve_vault(flag: Option<&str>, env: Option<String>) -> Vault {
    let root = flag
        .map(str::to_string)
        .or_else(|| env.filter(|value| !value.trim().is_empty()))
        .unwrap_or_else(|| ".".into());
    Vault::new(PathBuf::from(root))
}

/// Runs the CLI. Returns the process exit code.
pub fn run(
    argv: Vec<String>,
    env_vault: Option<String>,
    stdin: &mut dyn BufRead,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    let args = match Args::parse(argv) {
        Ok(args) => args,
        Err(message) => {
            let _ = writeln!(stderr, "syntax: {message}\n\n{USAGE}");
            return 2;
        }
    };
    if args.flag("version") {
        let _ = writeln!(stdout, "syntax {VERSION}");
        return 0;
    }
    if args.flag("help") || args.positionals.is_empty() {
        let _ = write!(stdout, "{USAGE}");
        return if args.flag("help") { 0 } else { 2 };
    }
    let json = args.flag("json");
    let vault = resolve_vault(args.value("vault"), env_vault);

    if args.positionals[0] == "mcp" {
        if let Err(message) = args
            .allow("mcp", &[], &[])
            .and_then(|()| no_extra(&args, 1))
        {
            let _ = writeln!(stderr, "syntax: {message}");
            return 2;
        }
        return match mcp::serve(&vault, stdin, stdout) {
            Ok(()) => 0,
            Err(err) => {
                let _ = writeln!(stderr, "syntax mcp: {err}");
                1
            }
        };
    }

    let result = dispatch(&vault, &args);
    emit(result, json, stdout, stderr)
}

fn emit(result: CommandResult, json: bool, stdout: &mut dyn Write, stderr: &mut dyn Write) -> i32 {
    match result {
        Ok(output) => {
            let written = if json {
                serde_json::to_string_pretty(&output.json)
                    .map_err(io::Error::other)
                    .and_then(|text| writeln!(stdout, "{text}"))
            } else {
                write!(stdout, "{}", output.text)
            };
            if written.is_err() {
                return 1;
            }
            output.code
        }
        Err(error) => {
            if json {
                let body = error.to_json();
                let _ = writeln!(stdout, "{body}");
            } else {
                let _ = writeln!(stderr, "syntax: {}", error.message);
                if error.code == 2 {
                    let _ = writeln!(stderr, "Run `syntax --help` for usage.");
                }
            }
            error.code
        }
    }
}

fn no_extra(args: &Args, expected: usize) -> Result<(), String> {
    match args.positionals.get(expected) {
        Some(extra) => Err(format!("unexpected argument `{extra}`")),
        None => Ok(()),
    }
}

fn dispatch(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    let command = args.positionals[0].as_str();
    match command {
        "summary" => {
            args.allow(command, &["days"], &[]).map_err(input)?;
            no_extra(args, 1).map_err(input)?;
            commands::summary(vault, args.number("days").map_err(input)?)
        }
        "history" => {
            args.allow(command, &["exercise", "limit"], &[])
                .map_err(input)?;
            no_extra(args, 1).map_err(input)?;
            commands::history(
                vault,
                args.value("exercise"),
                args.number("limit").map_err(input)?,
            )
        }
        "pr" => {
            args.allow(command, &["exercise"], &[]).map_err(input)?;
            no_extra(args, 1).map_err(input)?;
            commands::pr(vault, args.value("exercise"))
        }
        "exercises" => match args.positionals.get(1).map(String::as_str) {
            None => {
                args.allow("exercises", &[], &[]).map_err(input)?;
                commands::exercises(vault)
            }
            Some("add") => {
                args.allow(
                    "exercises add",
                    &[
                        "name",
                        "type",
                        "primary",
                        "secondary",
                        "equipment",
                        "instructions",
                        "base-exercise",
                    ],
                    &["update", "force"],
                )
                .map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                let name = args
                    .value("name")
                    .ok_or_else(|| CommandError::input("`exercises add` requires --name"))?;
                let exercise_type = args
                    .value("type")
                    .ok_or_else(|| CommandError::input("`exercises add` requires --type"))?;
                let primary_muscles = split_csv(&args.values("primary"));
                if primary_muscles.is_empty() {
                    return Err(CommandError::input("`exercises add` requires --primary"));
                }
                commands::exercises_add(
                    vault,
                    ExerciseAdd {
                        name: name.to_string(),
                        exercise_type: exercise_type.to_string(),
                        primary_muscles,
                        secondary_muscles: split_csv(&args.values("secondary")),
                        equipment: split_csv(&args.values("equipment")),
                        update: args.flag("update"),
                        force: args.flag("force"),
                        instructions: args.values("instructions"),
                        base_exercise: args.value("base-exercise").map(str::to_string),
                    },
                )
            }
            Some("rm") => {
                args.allow("exercises rm", &["name"], &[]).map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                let name = args
                    .value("name")
                    .ok_or_else(|| CommandError::input("`exercises rm` requires --name"))?;
                commands::exercises_rm(vault, name)
            }
            Some(other) => Err(input(format!(
                "unknown `exercises` subcommand `{other}` (add, rm)"
            ))),
        },
        "routine" => match args.positionals.get(1).map(String::as_str) {
            Some("list") => {
                args.allow("routine list", &[], &[]).map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                commands::routine_list(vault)
            }
            Some("show") => {
                args.allow("routine show", &[], &[]).map_err(input)?;
                no_extra(args, 3).map_err(input)?;
                let name = args.positionals.get(2).ok_or_else(|| {
                    CommandError::input("`routine show` requires a routine name or slug")
                })?;
                commands::routine_show(vault, name)
            }
            Some("set") => {
                args.allow("routine set", &["title", "exercise", "target"], &[])
                    .map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                let title = args
                    .value("title")
                    .ok_or_else(|| CommandError::input("`routine set` requires --title"))?;
                commands::routine_set(
                    vault,
                    RoutineSet {
                        title: title.to_string(),
                        exercises: args.values("exercise"),
                        targets: args.values("target"),
                    },
                )
            }
            Some("rm") => {
                args.allow("routine rm", &[], &[]).map_err(input)?;
                no_extra(args, 3).map_err(input)?;
                let name = args.positionals.get(2).ok_or_else(|| {
                    CommandError::input("`routine rm` requires a routine name or slug")
                })?;
                commands::routine_rm(vault, name)
            }
            Some(other) => Err(input(format!(
                "unknown `routine` subcommand `{other}` (list, show, set, rm)"
            ))),
            None => Err(CommandError::input(
                "`routine` needs a subcommand: list, show, set, rm",
            )),
        },
        "goal" => match args.positionals.get(1).map(String::as_str) {
            Some("list") => {
                args.allow("goal list", &["status"], &[]).map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                commands::goal_list(vault, args.value("status"))
            }
            Some("show") => {
                args.allow("goal show", &[], &[]).map_err(input)?;
                no_extra(args, 3).map_err(input)?;
                let id = args
                    .positionals
                    .get(2)
                    .ok_or_else(|| CommandError::input("`goal show` requires a goal id"))?;
                commands::goal_show(vault, id)
            }
            Some("set") => {
                args.allow(
                    "goal set",
                    &[
                        "title",
                        "id",
                        "status",
                        "target-date",
                        "target",
                        "current",
                        "note",
                    ],
                    &[],
                )
                .map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                let title = args
                    .value("title")
                    .ok_or_else(|| CommandError::input("`goal set` requires --title"))?;
                let owned = |name: &str| args.value(name).map(str::to_string);
                commands::goal_set(
                    vault,
                    GoalSet {
                        title: title.to_string(),
                        id: owned("id"),
                        status: owned("status"),
                        target_date: owned("target-date"),
                        target: owned("target"),
                        current: owned("current"),
                        note: owned("note"),
                    },
                )
            }
            Some("rm") => {
                args.allow("goal rm", &[], &[]).map_err(input)?;
                no_extra(args, 3).map_err(input)?;
                let id = args
                    .positionals
                    .get(2)
                    .ok_or_else(|| CommandError::input("`goal rm` requires a goal id"))?;
                commands::goal_rm(vault, id)
            }
            Some(other) => Err(input(format!(
                "unknown `goal` subcommand `{other}` (list, show, set, rm)"
            ))),
            None => Err(CommandError::input(
                "`goal` needs a subcommand: list, show, set, rm",
            )),
        },
        "schedule" => match args.positionals.get(1).map(String::as_str) {
            Some("list") => {
                args.allow("schedule list", &["from", "to", "status"], &[])
                    .map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                commands::schedule_list(
                    vault,
                    args.value("from"),
                    args.value("to"),
                    args.value("status"),
                )
            }
            Some("show") => {
                args.allow("schedule show", &[], &[]).map_err(input)?;
                no_extra(args, 3).map_err(input)?;
                let date = args.positionals.get(2).ok_or_else(|| {
                    CommandError::input("`schedule show` requires a YYYY-MM-DD date")
                })?;
                commands::schedule_show(vault, date)
            }
            Some("set") => {
                args.allow(
                    "schedule set",
                    &[
                        "date", "title", "id", "start", "duration", "routine", "goal", "status",
                        "note", "exercise",
                    ],
                    &[],
                )
                .map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                let date = args
                    .value("date")
                    .ok_or_else(|| CommandError::input("`schedule set` requires --date"))?;
                let title = args
                    .value("title")
                    .ok_or_else(|| CommandError::input("`schedule set` requires --title"))?;
                let owned = |name: &str| args.value(name).map(str::to_string);
                commands::schedule_set(
                    vault,
                    ScheduleSet {
                        date: date.to_string(),
                        title: Some(title.to_string()),
                        id: owned("id"),
                        generate_id: false,
                        start: owned("start"),
                        duration: args
                            .value("duration")
                            .map(|v| {
                                v.parse().map_err(|_| {
                                    CommandError::input("duration must be whole minutes")
                                })
                            })
                            .transpose()?,
                        routine: owned("routine"),
                        goal: owned("goal"),
                        status: owned("status"),
                        note: owned("note"),
                        exercises: args.values("exercise"),
                    },
                )
            }
            Some("move") => {
                args.allow("schedule move", &["id", "date"], &[])
                    .map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                let id = args
                    .value("id")
                    .ok_or_else(|| CommandError::input("`schedule move` requires --id"))?;
                let date = args
                    .value("date")
                    .ok_or_else(|| CommandError::input("`schedule move` requires --date"))?;
                commands::schedule_move(vault, id, date)
            }
            Some("rm") => {
                args.allow("schedule rm", &[], &[]).map_err(input)?;
                no_extra(args, 3).map_err(input)?;
                let date = args.positionals.get(2).ok_or_else(|| {
                    CommandError::input("`schedule rm` requires a YYYY-MM-DD date")
                })?;
                commands::schedule_rm(vault, date)
            }
            Some(other) => Err(input(format!(
                "unknown `schedule` subcommand `{other}` (list, show, set, move, rm)"
            ))),
            None => Err(CommandError::input(
                "`schedule` needs a subcommand: list, show, set, move, rm",
            )),
        },
        "validate" => {
            args.allow(command, &[], &["strict"]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            let path = args.positionals.get(1).map(PathBuf::from);
            commands::validate(vault, path.as_deref(), args.flag("strict"))
        }
        "next" => {
            let sub = args.positionals.get(1).map(String::as_str);
            match sub {
                Some("show") => {
                    args.allow("next show", &[], &[]).map_err(input)?;
                    no_extra(args, 2).map_err(input)?;
                    commands::next_show(vault)
                }
                Some("set") => {
                    args.allow("next set", &["title", "note", "scheduled", "exercise"], &[])
                        .map_err(input)?;
                    no_extra(args, 2).map_err(input)?;
                    let title = args
                        .value("title")
                        .ok_or_else(|| CommandError::input("`next set` requires --title"))?;
                    commands::next_set(
                        vault,
                        NextSet {
                            title: title.to_string(),
                            note: args.value("note").map(str::to_string),
                            scheduled: args.value("scheduled").map(str::to_string),
                            exercises: args.values("exercise"),
                        },
                    )
                }
                Some("clear") => {
                    args.allow("next clear", &[], &[]).map_err(input)?;
                    no_extra(args, 2).map_err(input)?;
                    commands::next_clear(vault)
                }
                Some(other) => Err(input(format!(
                    "unknown `next` subcommand `{other}` (show, set, clear)"
                ))),
                None => Err(CommandError::input(
                    "`next` needs a subcommand: show, set, clear",
                )),
            }
        }
        "coach" => match args.positionals.get(1).map(String::as_str) {
            Some("show") => {
                args.allow("coach show", &[], &[]).map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                commands::coach_show(vault)
            }
            Some(other) => Err(input(format!(
                "unknown `coach` subcommand `{other}` (show)"
            ))),
            None => Err(CommandError::input("`coach` needs a subcommand: show")),
        },
        other => Err(input(format!("unknown command `{other}`"))),
    }
}

fn split_csv(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}
