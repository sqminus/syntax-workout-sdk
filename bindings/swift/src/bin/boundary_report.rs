//! Prints the canonical JSONL comparison report for the corpus under `<repo-root>`.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(root) = std::env::args().nth(1) else {
        eprintln!("usage: boundary-report <repo-root>");
        return ExitCode::from(2);
    };
    match syntax_workout_uniffi::comparison_report(Path::new(&root)) {
        Ok(report) => {
            print!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::from(1)
        }
    }
}
