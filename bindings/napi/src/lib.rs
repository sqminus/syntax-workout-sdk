//! Node.js binding for `syntax-workout-core`, built with napi-rs.
//!
//! Every function takes a workout as a JSON string; errors become JavaScript
//! exceptions. `index.d.ts` is generated from these signatures and doc comments.

use napi::bindgen_prelude::*;
use napi_derive::napi;
use syntax_workout_core::stats::SetCounter;
use syntax_workout_core::{Visit, Workout, validate};

fn parse(json: &str) -> Result<Workout> {
    serde_json::from_str(json).map_err(|e| Error::from_reason(format!("parse error: {e}")))
}

/// Parse a JSON string into a Workout and validate it.
/// Returns the parsed JSON (round-tripped through Rust types).
#[napi]
pub fn parse_workout(json: String) -> Result<String> {
    let workout = parse(&json)?;

    let errors = validate(&workout.root);
    if !errors.is_empty() {
        let msgs: Vec<String> = errors.iter().map(ToString::to_string).collect();
        return Err(Error::from_reason(format!(
            "validation errors: {}",
            msgs.join("; ")
        )));
    }

    serde_json::to_string_pretty(&workout)
        .map_err(|e| Error::from_reason(format!("serialize error: {e}")))
}

/// Validate a workout JSON string. Returns array of error messages.
#[napi]
pub fn validate_workout(json: String) -> Result<Vec<String>> {
    let workout = parse(&json)?;
    Ok(validate(&workout.root)
        .iter()
        .map(ToString::to_string)
        .collect())
}

/// Count sets in a workout tree.
#[napi]
pub fn count_sets(json: String) -> Result<u32> {
    let workout = parse(&json)?;
    let mut counter = SetCounter(0);
    counter.visit_tree(&workout.root);
    Ok(counter.0)
}

/// Compute all stats for a workout tree in a single pass.
/// Returns a JSON string with total_sets, total_reps, total_volume_kg, and per-exercise stats.
#[napi]
pub fn compute_tree_stats(json: String) -> Result<String> {
    let workout = parse(&json)?;
    let stats = syntax_workout_core::stats::compute_tree_stats(&workout.root);
    serde_json::to_string(&stats).map_err(|e| Error::from_reason(format!("serialize error: {e}")))
}
