//! `syntax` binary entry point; see [`syntax_cli::run`].

use std::io::{self, Write};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let env_vault = std::env::var(syntax_cli::VAULT_ENV).ok();
    let stdin = io::stdin();
    let mut stdin = stdin.lock();
    let stdout = io::stdout();
    let mut stdout = stdout.lock();
    let mut stderr = io::stderr();
    let code = syntax_cli::run(argv, env_vault, &mut stdin, &mut stdout, &mut stderr);
    let _ = stdout.flush();
    std::process::exit(code);
}
