//! Vault paths and JSON output for routines.

use serde_json::{Value, json};

use crate::plan::Plan;

pub use syntax_workout_markdown::routine::*;

/// `{"muscle", "percent"}`.
pub fn target_json(target: &RoutineTarget) -> Value {
    json!({ "muscle": target.muscle, "percent": target.percent })
}

/// File stem of a routine path, e.g. `programs/push.md` → `push`.
pub fn file_slug(rel_path: &str) -> String {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    name.strip_suffix(".md").unwrap_or(name).to_string()
}

/// The plan's title, or `fallback_slug` when it has none.
pub fn routine_title(plan: &Plan, fallback_slug: &str) -> String {
    plan.title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| fallback_slug.to_string())
}
