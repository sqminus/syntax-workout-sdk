//! JSON output for plan documents and validation issues.

use serde_json::{Value, json};

pub use syntax_workout_markdown::plan::*;

/// `{"line", "message"}`.
pub fn issue_json(issue: &Issue) -> Value {
    json!({ "line": issue.line, "message": issue.message })
}

/// `{"title", "note", "scheduled", "exercises"}`.
pub fn plan_json(plan: &Plan) -> Value {
    json!({
        "title": plan.title,
        "note": plan.note,
        "scheduled": plan.scheduled,
        "exercises": plan.exercises.iter()
            .map(|exercise| json!({ "name": exercise.name, "target": exercise.target }))
            .collect::<Vec<_>>(),
    })
}
