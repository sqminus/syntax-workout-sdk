//! Python binding for `syntax-workout-core`, built with PyO3 and maturin.
//!
//! Every function takes a workout as a JSON string; parse and validation
//! failures raise `ValueError`. Type stubs live in `syntax_workout_sdk.pyi`.

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use syntax_workout_core::stats::SetCounter;
use syntax_workout_core::{Visit, Workout, validate};

fn parse(json: &str) -> PyResult<Workout> {
    serde_json::from_str(json).map_err(|e| PyValueError::new_err(format!("parse error: {e}")))
}

/// Parse a workout JSON string, validate, and return as Python dict.
#[pyfunction]
fn parse_workout(py: Python<'_>, json: &str) -> PyResult<Py<PyAny>> {
    let workout = parse(json)?;

    let errors = validate(&workout.root);
    if !errors.is_empty() {
        let msgs: Vec<String> = errors.iter().map(ToString::to_string).collect();
        return Err(PyValueError::new_err(format!(
            "validation errors: {}",
            msgs.join("; ")
        )));
    }

    pythonize::pythonize(py, &workout)
        .map(Bound::unbind)
        .map_err(|e| PyRuntimeError::new_err(format!("pythonize error: {e}")))
}

/// Validate a workout JSON string. Returns list of error strings.
#[pyfunction]
fn validate_workout(json: &str) -> PyResult<Vec<String>> {
    let workout = parse(json)?;
    Ok(validate(&workout.root)
        .iter()
        .map(ToString::to_string)
        .collect())
}

/// Count sets in a workout tree.
#[pyfunction]
fn count_sets(json: &str) -> PyResult<u32> {
    let workout = parse(json)?;
    let mut counter = SetCounter(0);
    counter.visit_tree(&workout.root);
    Ok(counter.0)
}

/// Compute all stats for a workout tree in a single pass.
/// Returns a Python dict with total_sets, total_reps, total_volume_kg, and per-exercise stats.
#[pyfunction]
fn compute_tree_stats(py: Python<'_>, json: &str) -> PyResult<Py<PyAny>> {
    let workout = parse(json)?;
    let stats = syntax_workout_core::stats::compute_tree_stats(&workout.root);
    pythonize::pythonize(py, &stats)
        .map(Bound::unbind)
        .map_err(|e| PyRuntimeError::new_err(format!("pythonize error: {e}")))
}

/// Convert a workout JSON string to pretty-printed JSON (round-trip through Rust types).
#[pyfunction]
fn to_json(json: &str) -> PyResult<String> {
    let workout = parse(json)?;
    serde_json::to_string_pretty(&workout)
        .map_err(|e| PyRuntimeError::new_err(format!("serialize error: {e}")))
}

#[pymodule]
fn syntax_workout_sdk(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(parse_workout, m)?)?;
    m.add_function(wrap_pyfunction!(validate_workout, m)?)?;
    m.add_function(wrap_pyfunction!(count_sets, m)?)?;
    m.add_function(wrap_pyfunction!(compute_tree_stats, m)?)?;
    m.add_function(wrap_pyfunction!(to_json, m)?)?;
    Ok(())
}
