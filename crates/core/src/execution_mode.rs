//! How the children of a block are performed.

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Ordering of the exercises inside a [`NodeKind::Block`](crate::NodeKind::Block).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts",
    derive(TS),
    ts(export, export_to = "../../../bindings/napi/generated/")
)]
#[serde(tag = "type", content = "value")]
#[non_exhaustive]
pub enum ExecutionMode {
    /// Finish every set of one exercise before the next (straight sets).
    Sequential,
    /// Alternate sets across exercises (supersets, giant sets).
    Parallel,
    /// Cycle through all exercises for a number of rounds.
    Circuit {
        /// Number of rounds.
        rounds: u32,
    },
    /// Application-defined mode, e.g. `"AMRAP"` or `"EMOM"`.
    Custom(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_round_trip() {
        let m = ExecutionMode::Sequential;
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(json, r#"{"type":"Sequential"}"#);
        let back: ExecutionMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn parallel_round_trip() {
        let m = ExecutionMode::Parallel;
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(json, r#"{"type":"Parallel"}"#);
        let back: ExecutionMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn circuit_round_trip() {
        let m = ExecutionMode::Circuit { rounds: 3 };
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains(r#""type":"Circuit""#));
        assert!(json.contains(r#""rounds":3"#));
        let back: ExecutionMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn custom_round_trip() {
        let m = ExecutionMode::Custom("AMRAP".into());
        let json = serde_json::to_string(&m).unwrap();
        let back: ExecutionMode = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }
}
