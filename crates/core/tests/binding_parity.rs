//! Enforces public function parity across `crates/core`, `bindings/napi`, and `bindings/python`.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Core free functions (outside `builder.rs`) that map to the cross-language
/// binding surface as `(core_fn_name, binding_fn_name)`.
const CORE_TO_BINDING: &[(&str, &str)] = &[
    ("validate", "validate_workout"),
    ("compute_tree_stats", "compute_tree_stats"),
];

/// Core free functions (outside `builder.rs`) that are intentionally Rust-only
/// (scalar helpers or Rust trait traversal functions).
const RUST_ONLY_CORE_FNS: &[&str] = &[
    "estimate_1rm",
    "fold_node",
    "kg_to_lbs",
    "lbs_to_kg",
    "walk_node",
];

/// Functions intentionally exported only by Python (Python's `parse_workout`
/// returns a `dict`, while Node's `parse_workout` already returns pretty JSON).
const PYTHON_ONLY_FNS: &[&str] = &["to_json"];

/// Functions intentionally exported only by Node.
const NODE_ONLY_FNS: &[&str] = &[];

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn read_file(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

fn extract_ident(rest: &str) -> Option<String> {
    let ident: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!ident.is_empty()).then_some(ident)
}

/// Top-level `pub fn` items in `crates/core/src/*.rs` (excluding `builder.rs`
/// and `#[cfg(test)]` modules).
fn core_public_free_functions(root: &Path) -> BTreeSet<String> {
    let src_dir = root.join("crates/core/src");
    let mut fns = BTreeSet::new();
    for entry in fs::read_dir(&src_dir).expect("read crates/core/src") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        if path.file_name().and_then(|n| n.to_str()) == Some("builder.rs") {
            continue;
        }
        let content = read_file(&path);
        for line in content.lines() {
            if line.starts_with("#[cfg(test)]") || line.starts_with("#[cfg(all(test") {
                break;
            }
            if let Some(rest) = line.strip_prefix("pub fn ")
                && let Some(name) = extract_ident(rest)
            {
                fns.insert(name);
            }
        }
    }
    fns
}

/// Functions annotated with `#[napi]` in `bindings/napi/src/lib.rs`.
fn napi_exported_functions(root: &Path) -> BTreeSet<String> {
    let content = read_file(&root.join("bindings/napi/src/lib.rs"));
    let mut fns = BTreeSet::new();
    let mut saw_napi = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "#[napi]" {
            saw_napi = true;
            continue;
        }
        if saw_napi {
            if trimmed.starts_with("#[") || trimmed.starts_with("//") || trimmed.is_empty() {
                continue;
            }
            if let Some(rest) = trimmed
                .strip_prefix("pub fn ")
                .or_else(|| trimmed.strip_prefix("fn "))
                && let Some(name) = extract_ident(rest)
            {
                fns.insert(name);
            }
            saw_napi = false;
        }
    }
    fns
}

/// Functions annotated with `#[pyfunction]` and registered via `wrap_pyfunction!`
/// in `bindings/python/src/lib.rs`.
fn python_binding_functions(root: &Path) -> (BTreeSet<String>, BTreeSet<String>) {
    let content = read_file(&root.join("bindings/python/src/lib.rs"));
    let mut defined = BTreeSet::new();
    let mut registered = BTreeSet::new();
    let mut saw_pyfn = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "#[pyfunction]" {
            saw_pyfn = true;
            continue;
        }
        if saw_pyfn {
            if trimmed.starts_with("#[") || trimmed.starts_with("//") || trimmed.is_empty() {
                continue;
            }
            if let Some(rest) = trimmed
                .strip_prefix("pub fn ")
                .or_else(|| trimmed.strip_prefix("fn "))
                && let Some(name) = extract_ident(rest)
            {
                defined.insert(name);
            }
            saw_pyfn = false;
        }
        if let Some(idx) = trimmed.find("wrap_pyfunction!(") {
            let after = &trimmed[idx + "wrap_pyfunction!(".len()..];
            if let Some(name) = extract_ident(after) {
                registered.insert(name);
            }
        }
    }
    (defined, registered)
}

/// Top-level `def <name>(` declarations in `bindings/python/syntax_workout_sdk.pyi`.
fn python_stub_functions(root: &Path) -> BTreeSet<String> {
    let content = read_file(&root.join("bindings/python/syntax_workout_sdk.pyi"));
    let mut fns = BTreeSet::new();
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("def ")
            && let Some(name) = extract_ident(rest)
        {
            fns.insert(name);
        }
    }
    fns
}

#[test]
fn core_node_and_python_bindings_have_function_parity() {
    let root = workspace_root();

    let core_fns = core_public_free_functions(&root);
    let napi_fns = napi_exported_functions(&root);
    let (py_defined, py_registered) = python_binding_functions(&root);
    let py_stubs = python_stub_functions(&root);

    assert!(
        !core_fns.is_empty(),
        "failed to enumerate core public functions in crates/core/src"
    );
    assert!(
        !napi_fns.is_empty(),
        "failed to enumerate #[napi] functions in bindings/napi/src/lib.rs"
    );
    assert!(
        !py_defined.is_empty(),
        "failed to enumerate #[pyfunction] items in bindings/python/src/lib.rs"
    );

    assert_eq!(
        py_defined, py_registered,
        "bindings/python/src/lib.rs has #[pyfunction] items not registered with wrap_pyfunction! (or vice versa)"
    );
    assert_eq!(
        py_registered, py_stubs,
        "bindings/python/syntax_workout_sdk.pyi does not match registered #[pyfunction] exports in bindings/python/src/lib.rs"
    );

    // Every non-builder core free function must either map to the cross-language
    // binding surface or be explicitly listed in RUST_ONLY_CORE_FNS.
    let mapped_core: BTreeSet<&str> = CORE_TO_BINDING.iter().map(|(c, _)| *c).collect();
    let rust_only: BTreeSet<&str> = RUST_ONLY_CORE_FNS.iter().copied().collect();
    for func in &core_fns {
        assert!(
            mapped_core.contains(func.as_str()) || rust_only.contains(func.as_str()),
            "unclassified public core function `crates/core::*::{func}`: expose it in bindings/napi and bindings/python (and add to CORE_TO_BINDING), or add it to RUST_ONLY_CORE_FNS in crates/core/tests/binding_parity.rs"
        );
    }

    // Every core function mapped to bindings must exist in both Node and Python.
    for &(core_name, binding_name) in CORE_TO_BINDING {
        assert!(
            core_fns.contains(core_name),
            "CORE_TO_BINDING references missing core function `{core_name}`"
        );
        assert!(
            napi_fns.contains(binding_name),
            "Node binding (bindings/napi/src/lib.rs) is missing `{binding_name}` for core function `{core_name}`"
        );
        assert!(
            py_registered.contains(binding_name),
            "Python binding (bindings/python/src/lib.rs) is missing `{binding_name}` for core function `{core_name}`"
        );
    }

    // Node and Python must expose the same binding surface (modulo explicit allowlists).
    let node_only: BTreeSet<&str> = NODE_ONLY_FNS.iter().copied().collect();
    let python_only: BTreeSet<&str> = PYTHON_ONLY_FNS.iter().copied().collect();

    let missing_in_python: Vec<&String> = napi_fns
        .iter()
        .filter(|name| !node_only.contains(name.as_str()) && !py_registered.contains(*name))
        .collect();
    assert!(
        missing_in_python.is_empty(),
        "Python binding is missing function(s) exported by Node (bindings/napi/src/lib.rs): {missing_in_python:?}. Add them to bindings/python/src/lib.rs and bindings/python/syntax_workout_sdk.pyi."
    );

    let missing_in_node: Vec<&String> = py_registered
        .iter()
        .filter(|name| !python_only.contains(name.as_str()) && !napi_fns.contains(*name))
        .collect();
    assert!(
        missing_in_node.is_empty(),
        "Node binding is missing function(s) exported by Python (bindings/python/src/lib.rs): {missing_in_node:?}. Add them to bindings/napi/src/lib.rs."
    );
}
