pub mod node;
pub mod measure;
pub mod intensity;
pub mod execution_mode;
pub mod workout;
pub mod stream;
pub mod lap;
pub mod visit;
pub mod fold;
pub mod validate;
pub mod builder;
pub mod stats;

pub use node::{Node, NodeId, NodeKind, NodePayload};
pub use measure::{Measure, WeightUnit, DistanceUnit};
pub use intensity::Intensity;
pub use execution_mode::ExecutionMode;
pub use workout::Workout;
pub use stream::{Stream, StreamData, StreamMetric, Streams, Position};
pub use lap::{Lap, LapTrigger};
pub use visit::{Visit, walk_node};
pub use fold::Fold;
pub use validate::validate;

#[cfg(test)]
mod ts_export_tests {
    use ts_rs::TS;

    /// Verify all public types implement TS and produce valid TypeScript declarations.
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
        assert!(!super::validate::ValidationError::decl(&cfg).is_empty());
        // v1.1.0: stream and lap types
        assert!(!super::Stream::decl(&cfg).is_empty());
        assert!(!super::StreamData::decl(&cfg).is_empty());
        assert!(!super::StreamMetric::decl(&cfg).is_empty());
        assert!(!super::Streams::decl(&cfg).is_empty());
        assert!(!super::Position::decl(&cfg).is_empty());
        assert!(!super::Lap::decl(&cfg).is_empty());
        assert!(!super::LapTrigger::decl(&cfg).is_empty());
    }
}
