//! `syntax`: read and plan a Syntax workout vault from the shell or an MCP
//! client.
//!
//! The library exposes the same commands the binary runs, so the CLI and the
//! MCP server share one implementation and one JSON shape.

pub mod args;
pub mod commands;
pub mod date;
pub mod mcp;
pub mod plan;
pub mod validate;
pub mod vault;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use args::Args;
use commands::{CommandError, CommandResult, NextSet};
use vault::Vault;

pub const VAULT_ENV: &str = "SYNTAX_VAULT";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const USAGE: &str = "\
syntax — query and plan a Syntax workout vault

Usage:
  syntax summary   [--days N]
  syntax history   [--exercise NAME] [--limit N]
  syntax pr        [--exercise NAME]
  syntax exercises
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
        if let Err(message) = args.allow("mcp", &[], &[]).and_then(|()| no_extra(&args, 1)) {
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
                let body = serde_json::json!({ "error": error.message });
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
            args.allow(command, &["exercise", "limit"], &[]).map_err(input)?;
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
        "exercises" => {
            args.allow(command, &[], &[]).map_err(input)?;
            no_extra(args, 1).map_err(input)?;
            commands::exercises(vault)
        }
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
                None => Err(CommandError::input("`next` needs a subcommand: show, set, clear")),
            }
        }
        "coach" => match args.positionals.get(1).map(String::as_str) {
            Some("show") => {
                args.allow("coach show", &[], &[]).map_err(input)?;
                no_extra(args, 2).map_err(input)?;
                commands::coach_show(vault)
            }
            Some(other) => Err(input(format!("unknown `coach` subcommand `{other}` (show)"))),
            None => Err(CommandError::input("`coach` needs a subcommand: show")),
        },
        other => Err(input(format!("unknown command `{other}`"))),
    }
}
