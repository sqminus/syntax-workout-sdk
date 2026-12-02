use pyo3::prelude::*;

/// Parse a workout JSON string, validate, and return as Python dict.
#[pyfunction]
fn parse_workout(py: Python, json: &str) -> PyResult<PyObject> {
    let workout: syntax_workout_core::Workout = serde_json::from_str(json).map_err(|e| {
        PyErr::new::<pyo3::exceptions::PyValueError, _>(format!("parse error: {e}"))
    })?;

    let errors = syntax_workout_core::validate(&workout.root);
    if !errors.is_empty() {
        let msgs: Vec<String> = errors
            .iter()
            .map(|e| format!("{}: {}", e.node_id, e.message))
            .collect();
        return Err(PyErr::new::<pyo3::exceptions::PyValueError, _>(format!(
            "validation errors: {}",
            msgs.join("; ")
        )));
    }

    pythonize::pythonize(py, &workout)
        .map(|obj| obj.unbind())
        .map_err(|e| {
            PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(format!("pythonize error: {e}"))
        })
}

/// Validate a workout JSON string. Returns list of error strings.
#[pyfunction]
fn validate_workout(json: &str) -> PyResult<Vec<String>> {
    let workout: syntax_workout_core::Workout = serde_json::from_str(json).map_err(|e| {
        PyErr::new::<pyo3::exceptions::PyValueError, _>(format!("parse error: {e}"))
    })?;

    let errors = syntax_workout_core::validate(&workout.root);
    Ok(errors
        .iter()
        .map(|e| format!("{}: {}", e.node_id, e.message))
        .collect())
}

/// Count sets in a workout tree.
#[pyfunction]
fn count_sets(json: &str) -> PyResult<u32> {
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

    let workout: syntax_workout_core::Workout = serde_json::from_str(json).map_err(|e| {
        PyErr::new::<pyo3::exceptions::PyValueError, _>(format!("parse error: {e}"))
    })?;

    let mut counter = SetCounter(0);
    counter.visit_tree(&workout.root);
    Ok(counter.0)
}

/// Convert a workout JSON string to pretty-printed JSON (round-trip through Rust types).
#[pyfunction]
fn to_json(json: &str) -> PyResult<String> {
    let workout: syntax_workout_core::Workout = serde_json::from_str(json).map_err(|e| {
        PyErr::new::<pyo3::exceptions::PyValueError, _>(format!("parse error: {e}"))
    })?;

    serde_json::to_string_pretty(&workout).map_err(|e| {
        PyErr::new::<pyo3::exceptions::PyRuntimeError, _>(format!("serialize error: {e}"))
    })
}

#[pymodule]
fn syntax_workout_sdk(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(parse_workout, m)?)?;
    m.add_function(wrap_pyfunction!(validate_workout, m)?)?;
    m.add_function(wrap_pyfunction!(count_sets, m)?)?;
    m.add_function(wrap_pyfunction!(to_json, m)?)?;
    Ok(())
}
