//! Effort prescriptions and recordings.

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// How hard a set is, or should be.
///
/// Serialized as `{"type": "<Variant>", "value": ...}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts",
    derive(TS),
    ts(export, export_to = "../../../bindings/napi/generated/")
)]
#[serde(tag = "type", content = "value")]
#[non_exhaustive]
pub enum Intensity {
    /// Fraction of a one-rep max, from `0.0` to `1.0`.
    PercentOfMax(f64),
    /// Rating of perceived exertion, `1`–`10`.
    RPE(f64),
    /// Reps in reserve.
    RIR(u32),
    /// Bodyweight only; no external load.
    Bodyweight,
    /// Application-defined intensity, e.g. a heart-rate zone.
    Custom {
        /// Name of the scale, e.g. `"zone"`.
        name: String,
        /// Arbitrary JSON value.
        value: serde_json::Value,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rpe_round_trip() {
        let i = Intensity::RPE(8.5);
        let json = serde_json::to_string(&i).unwrap();
        assert_eq!(json, r#"{"type":"RPE","value":8.5}"#);
        let back: Intensity = serde_json::from_str(&json).unwrap();
        assert_eq!(back, i);
    }

    #[test]
    fn percent_of_max_round_trip() {
        let i = Intensity::PercentOfMax(0.80);
        let json = serde_json::to_string(&i).unwrap();
        let back: Intensity = serde_json::from_str(&json).unwrap();
        assert_eq!(back, i);
    }

    #[test]
    fn bodyweight_round_trip() {
        let i = Intensity::Bodyweight;
        let json = serde_json::to_string(&i).unwrap();
        assert_eq!(json, r#"{"type":"Bodyweight"}"#);
        let back: Intensity = serde_json::from_str(&json).unwrap();
        assert_eq!(back, i);
    }

    #[test]
    fn rir_round_trip() {
        let i = Intensity::RIR(2);
        let json = serde_json::to_string(&i).unwrap();
        let back: Intensity = serde_json::from_str(&json).unwrap();
        assert_eq!(back, i);
    }
}
