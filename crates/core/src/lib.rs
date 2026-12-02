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
//! - `ts`: derives [`ts_rs::TS`](https://docs.rs/ts-rs) for every public type
//!   and exports TypeScript declarations to `bindings/napi/generated/` when the
//!   crate's tests run. Off by default.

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
mod ts_export_tests {
    use ts_rs::TS;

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
}
