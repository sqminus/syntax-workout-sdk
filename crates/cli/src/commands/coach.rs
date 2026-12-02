//! `coach show`: the athlete profile files.

use std::fmt::Write as _;
use std::fs;
use std::io;

use serde_json::{Value, json};

use crate::vault::Vault;

use super::{CommandError, CommandResult, Output};

/// Profile files read by `coach show`, relative to the vault root.
pub const COACH_FILES: [&str; 3] = ["coach.md", "preferences.md", "body.md"];

/// Prints each [`COACH_FILES`] entry that exists.
pub fn coach_show(vault: &Vault) -> CommandResult {
    let mut json = serde_json::Map::new();
    let mut text = String::new();
    for name in COACH_FILES {
        let key = name.trim_end_matches(".md");
        match fs::read_to_string(vault.path(name)) {
            Ok(content) => {
                if !text.is_empty() {
                    text.push('\n');
                }
                let _ = writeln!(text, "==> {name} <==");
                text.push_str(&content);
                if !content.ends_with('\n') {
                    text.push('\n');
                }
                json.insert(key.into(), json!({ "path": name, "content": content }));
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                json.insert(key.into(), Value::Null);
            }
            Err(err) => return Err(CommandError::runtime(format!("{name}: {err}"))),
        }
    }
    json.insert("exists".into(), json!(!json["coach"].is_null()));
    if json["coach"].is_null() {
        text = format!("No coach.md in this vault.\n{text}");
    }
    Ok(Output::ok(Value::Object(json), text))
}
