use napi::bindgen_prelude::*;
use napi_derive::napi;

/// Parse a JSON string into a Workout and validate it.
/// Returns the parsed JSON (round-tripped through Rust types).
#[napi]
pub fn parse_workout(json: String) -> Result<String> {
    let workout: syntax_workout_core::Workout =
        serde_json::from_str(&json).map_err(|e| Error::from_reason(format!("parse error: {e}")))?;

    let errors = syntax_workout_core::validate(&workout.root);
    if !errors.is_empty() {
        let msgs: Vec<String> = errors
            .iter()
            .map(|e| format!("{}: {}", e.node_id, e.message))
            .collect();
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
    let workout: syntax_workout_core::Workout =
        serde_json::from_str(&json).map_err(|e| Error::from_reason(format!("parse error: {e}")))?;

    let errors = syntax_workout_core::validate(&workout.root);
    Ok(errors
        .iter()
        .map(|e| format!("{}: {}", e.node_id, e.message))
        .collect())
}

/// Count sets in a workout tree.
#[napi]
pub fn count_sets(json: String) -> Result<u32> {
    use syntax_workout_core::{Intensity, Measure, Visit};

    struct SetCounter(u32);
    impl Visit for SetCounter {
        fn visit_leaf(
            &mut self,
            _: &[Measure],
            _: Option<&Intensity>,
            _: &[&syntax_workout_core::Node],
        ) {
            self.0 += 1;
        }
    }

    let workout: syntax_workout_core::Workout =
        serde_json::from_str(&json).map_err(|e| Error::from_reason(format!("parse error: {e}")))?;

    let mut counter = SetCounter(0);
    counter.visit_tree(&workout.root);
    Ok(counter.0)
}

/// Compute all stats for a workout tree in a single pass.
/// Returns a JSON string with total_sets, total_reps, total_volume_kg, and per-exercise stats.
#[napi]
pub fn compute_tree_stats(json: String) -> Result<String> {
    let workout: syntax_workout_core::Workout =
        serde_json::from_str(&json).map_err(|e| Error::from_reason(format!("parse error: {e}")))?;

    let stats = syntax_workout_core::stats::compute_tree_stats(&workout.root);
    serde_json::to_string(&stats).map_err(|e| Error::from_reason(format!("serialize error: {e}")))
}
