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
mod dispatch;
pub mod mcp;
mod mcp_schema;
mod mcp_tools;
pub mod plan;
pub mod routine;
pub mod validate;
pub mod vault;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use args::Args;
use commands::CommandResult;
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
            .and_then(|()| dispatch::no_extra(&args, 1))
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

    let result = dispatch::dispatch(&vault, &args);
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
