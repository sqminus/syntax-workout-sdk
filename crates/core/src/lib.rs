//! Workout tree algebra: represent any physical workout as a recursive tree.
//!
//! A [`Workout`] wraps one root [`Node`]. Each node has a [`NodeKind`]
//! (set, exercise, block, session, day, week, phase, program, or custom), a
//! matching [`NodePayload`], child nodes, and open-ended metadata. Leaf sets
//! carry [`Measure`]s and an optional [`Intensity`]; blocks carry an
//! [`ExecutionMode`] (straight sets, supersets, circuits). Endurance data can
//! attach index-aligned sensor [`Streams`] and [`Lap`] summaries.
//!
//! - [`builder`] builds trees ergonomically.
//! - [`Visit`] and [`Fold`] walk and transform trees.
//! - [`validate()`] checks kind/payload and structural rules.
//! - [`stats`] computes sets, reps, volume, and estimated 1RM in one pass.
//!
//! All types serialize with `serde`; the JSON shape is the cross-language
//! contract used by the Node.js and Python bindings.
//!
//! # Example
//!
//! ```
//! use syntax_workout_core::builder::{WorkoutBuilder, reps, rpe, session, weight};
//! use syntax_workout_core::stats::compute_tree_stats;
//! use syntax_workout_core::{ExecutionMode, WeightUnit, validate};
//!
//! let workout = WorkoutBuilder::new("w1")
//!     .sport("strength")
//!     .root(session("Push", |s| {
//!         s.block(ExecutionMode::Sequential, |b| {
//!             b.exercise("Bench Press", |e| {
//!                 e.set(vec![weight(80.0, WeightUnit::Kg), reps(5)], Some(rpe(8.0)))
//!                     .set(vec![weight(80.0, WeightUnit::Kg), reps(5)], None);
//!             });
//!         });
//!     }))
//!     .try_build()
//!     .expect("root is set");
//!
//! assert!(validate(&workout.root).is_empty());
//!
//! let stats = compute_tree_stats(&workout.root);
//! assert_eq!(stats.total_sets, 2);
//! assert_eq!(stats.total_volume_kg, 800.0);
//!
//! let json = serde_json::to_string(&workout).unwrap();
//! let back: syntax_workout_core::Workout = serde_json::from_str(&json).unwrap();
//! assert_eq!(back, workout);
//! ```
//!
//! # Features
//!
//! - `ts`: derives [`ts_rs::TS`](https://docs.rs/ts-rs) for every public type.
//!   The crate tests verify that `bindings/napi/generated/` matches the
//!   generated declarations (`UPDATE_TS_BINDINGS=1` regenerates them). Off by
//!   default.

pub mod builder;
pub mod execution_mode;
pub mod fold;
pub mod intensity;
pub mod lap;
pub mod measure;
pub mod node;
pub mod stats;
pub mod stream;
pub mod validate;
pub mod visit;
pub mod workout;

pub use builder::BuilderError;
pub use execution_mode::ExecutionMode;
pub use fold::Fold;
pub use intensity::Intensity;
pub use lap::{Lap, LapTrigger};
pub use measure::{DistanceUnit, Measure, WeightUnit};
pub use node::{Node, NodeId, NodeKind, NodePayload};
pub use stream::{Position, Stream, StreamData, StreamMetric, StreamValidationError, Streams};
pub use validate::{ValidationError, validate};
pub use visit::{Visit, walk_node};
pub use workout::Workout;

#[cfg(all(test, feature = "ts"))]
#[expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test-only TS export verification"
)]
mod ts_export_tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use ts_rs::TS;

    const REGENERATE_CMD: &str = "UPDATE_TS_BINDINGS=1 cargo test -p syntax-workout-core --features ts generated_ts_bindings_are_up_to_date";

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let dir =
                std::env::temp_dir().join(format!("syntax-workout-core-ts-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("create temp dir for ts-rs check");
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn export_all(out_dir: &Path) {
        let cfg = ts_rs::Config::default().with_out_dir(out_dir);
        super::Node::export_all(&cfg).unwrap();
        super::NodeId::export_all(&cfg).unwrap();
        super::NodeKind::export_all(&cfg).unwrap();
        super::NodePayload::export_all(&cfg).unwrap();
        super::Measure::export_all(&cfg).unwrap();
        super::WeightUnit::export_all(&cfg).unwrap();
        super::DistanceUnit::export_all(&cfg).unwrap();
        super::Intensity::export_all(&cfg).unwrap();
        super::ExecutionMode::export_all(&cfg).unwrap();
        super::Workout::export_all(&cfg).unwrap();
        super::ValidationError::export_all(&cfg).unwrap();
        super::Stream::export_all(&cfg).unwrap();
        super::StreamData::export_all(&cfg).unwrap();
        super::StreamMetric::export_all(&cfg).unwrap();
        super::Streams::export_all(&cfg).unwrap();
        super::Position::export_all(&cfg).unwrap();
        super::Lap::export_all(&cfg).unwrap();
        super::LapTrigger::export_all(&cfg).unwrap();
    }

    fn collect_files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.is_file() {
                    let rel = path.strip_prefix(root).unwrap().to_path_buf();
                    out.insert(rel, fs::read(&path).unwrap());
                }
            }
        }

        let mut files = BTreeMap::new();
        walk(root, root, &mut files);
        files
    }

    /// Every public type implements `TS` and produces a non-empty declaration.
    #[test]
    fn all_public_types_export() {
        let cfg = ts_rs::Config::default();
        assert!(!super::Node::decl(&cfg).is_empty());
        assert!(!super::NodeId::decl(&cfg).is_empty());
        assert!(!super::NodeKind::decl(&cfg).is_empty());
        assert!(!super::NodePayload::decl(&cfg).is_empty());
        assert!(!super::Measure::decl(&cfg).is_empty());
        assert!(!super::WeightUnit::decl(&cfg).is_empty());
        assert!(!super::DistanceUnit::decl(&cfg).is_empty());
        assert!(!super::Intensity::decl(&cfg).is_empty());
        assert!(!super::ExecutionMode::decl(&cfg).is_empty());
        assert!(!super::Workout::decl(&cfg).is_empty());
        assert!(!super::ValidationError::decl(&cfg).is_empty());
        assert!(!super::Stream::decl(&cfg).is_empty());
        assert!(!super::StreamData::decl(&cfg).is_empty());
        assert!(!super::StreamMetric::decl(&cfg).is_empty());
        assert!(!super::Streams::decl(&cfg).is_empty());
        assert!(!super::Position::decl(&cfg).is_empty());
        assert!(!super::Lap::decl(&cfg).is_empty());
        assert!(!super::LapTrigger::decl(&cfg).is_empty());
    }

    /// Checked-in TypeScript declarations in `bindings/napi/generated/` must
    /// match fresh `ts-rs` output byte-for-byte with no leaked `crates/core/bindings/`.
    #[test]
    fn generated_ts_bindings_are_up_to_date() {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let generated_dir = manifest_dir.join("../../bindings/napi/generated");
        let leaked_dir = manifest_dir.join("bindings");

        let staging = TempDir::new();
        export_all(&staging.0);
        let expected = collect_files(&staging.0);

        if std::env::var_os("UPDATE_TS_BINDINGS").is_some() {
            if generated_dir.exists() {
                fs::remove_dir_all(&generated_dir).unwrap();
            }
            for (rel, bytes) in &expected {
                let dst = generated_dir.join(rel);
                if let Some(parent) = dst.parent() {
                    fs::create_dir_all(parent).unwrap();
                }
                fs::write(dst, bytes).unwrap();
            }
            if leaked_dir.exists() {
                fs::remove_dir_all(&leaked_dir).unwrap();
            }
            return;
        }

        assert!(
            !leaked_dir.exists(),
            "Leaked default ts-rs output directory found at {}. Run `{REGENERATE_CMD}` to remove it and keep all generated TS under bindings/napi/generated/.",
            leaked_dir.display()
        );

        let actual = collect_files(&generated_dir);
        let mut diffs = Vec::new();
        for (rel, expected_bytes) in &expected {
            match actual.get(rel) {
                None => diffs.push(format!("missing: {}", rel.display())),
                Some(actual_bytes) if actual_bytes != expected_bytes => {
                    diffs.push(format!("changed: {}", rel.display()));
                }
                Some(_) => {}
            }
        }
        for rel in actual.keys() {
            if !expected.contains_key(rel) {
                diffs.push(format!("stale:   {}", rel.display()));
            }
        }

        assert!(
            diffs.is_empty(),
            "TypeScript declarations in bindings/napi/generated/ drifted from syntax-workout-core:\n  {}\nRun `{REGENERATE_CMD}` and commit the result.",
            diffs.join("\n  ")
        );
    }
}

#[cfg(test)]
mod send_sync_tests {
    use super::*;

    #[test]
    fn public_types_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync + 'static>() {}
        assert_send_sync::<Workout>();
        assert_send_sync::<Node>();
        assert_send_sync::<Measure>();
        assert_send_sync::<Intensity>();
        assert_send_sync::<ExecutionMode>();
        assert_send_sync::<BuilderError>();
        assert_send_sync::<ValidationError>();
        assert_send_sync::<StreamValidationError>();
    }
}
