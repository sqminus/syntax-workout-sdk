//! `validate`: check vault files against the grammar.

use std::path::Path;

use crate::validate::{self, ValidateOptions};
use crate::vault::Vault;

use super::{CommandError, CommandResult, Output};

/// Validates `path`, or the whole vault when `None`. With `strict`,
/// warnings also fail (exit code 1).
pub fn validate(vault: &Vault, path: Option<&Path>, strict: bool) -> CommandResult {
    let target = path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| vault.root.clone());
    if !target.exists() {
        return Err(CommandError::runtime(format!(
            "{}: no such file or directory",
            target.display()
        )));
    }
    let report = validate::validate_path_with_catalog(
        &target,
        &ValidateOptions { strict },
        &vault.exercises_path(),
    );
    let json = report.to_json();
    let text = report.render();
    Ok(Output {
        code: if report.ok() { 0 } else { 1 },
        json,
        text,
    })
}
