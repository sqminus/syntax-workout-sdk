//! Quantities recorded on a set or prescribed for an exercise.

use serde::{Deserialize, Serialize};
#[cfg(feature = "ts")]
use ts_rs::TS;

/// Unit of a [`Measure::Weight`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts",
    derive(TS),
    ts(export, export_to = "../../../bindings/napi/generated/")
)]
#[non_exhaustive]
pub enum WeightUnit {
    /// Kilograms.
    Kg,
    /// Pounds.
    Lbs,
}

/// Unit of a [`Measure::Distance`] or [`Measure::Pace`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "ts",
    derive(TS),
    ts(export, export_to = "../../../bindings/napi/generated/")
)]
#[non_exhaustive]
pub enum DistanceUnit {
    /// Meters.
    Meters,
    /// Kilometers.
    Kilometers,
    /// Statute miles.
    Miles,
}

/// One quantity of a set, e.g. `80 kg` or `5 reps`.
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
pub enum Measure {
    /// Repetitions.
    Reps(u32),
    /// External load.
    Weight {
        /// Load in `unit`.
        amount: f64,
        /// Unit of `amount`.
        unit: WeightUnit,
    },
    /// Distance covered.
    Distance {
        /// Distance in `unit`.
        amount: f64,
        /// Unit of `amount`.
        unit: DistanceUnit,
    },
    /// Elapsed time.
    Duration {
        /// Duration in seconds.
        seconds: f64,
    },
    /// Time per unit distance.
    Pace {
        /// Distance unit the pace is expressed per.
        per: DistanceUnit,
        /// Seconds per one `per`.
        seconds: f64,
    },
    /// Heart rate.
    HeartRate {
        /// Beats per minute.
        bpm: u32,
    },
    /// Energy expenditure in kilocalories.
    Calories(u32),
    /// Application-defined quantity.
    Custom {
        /// Name of the quantity, e.g. `"elevation"`.
        name: String,
        /// Arbitrary JSON value.
        value: serde_json::Value,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reps_round_trip() {
        let m = Measure::Reps(10);
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(json, r#"{"type":"Reps","value":10}"#);
        let back: Measure = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn weight_round_trip() {
        let m = Measure::Weight {
            amount: 80.0,
            unit: WeightUnit::Kg,
        };
        let json = serde_json::to_string(&m).unwrap();
        let back: Measure = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
        assert!(json.contains(r#""type":"Weight""#));
        assert!(json.contains(r#""unit":"Kg""#));
    }

    #[test]
    fn distance_round_trip() {
        let m = Measure::Distance {
            amount: 5.0,
            unit: DistanceUnit::Kilometers,
        };
        let json = serde_json::to_string(&m).unwrap();
        let back: Measure = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn duration_round_trip() {
        let m = Measure::Duration { seconds: 180.0 };
        let json = serde_json::to_string(&m).unwrap();
        let back: Measure = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn pace_round_trip() {
        let m = Measure::Pace {
            per: DistanceUnit::Kilometers,
            seconds: 330.0,
        };
        let json = serde_json::to_string(&m).unwrap();
        let back: Measure = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn custom_measure_round_trip() {
        let m = Measure::Custom {
            name: "elevation".into(),
            value: serde_json::json!(150),
        };
        let json = serde_json::to_string(&m).unwrap();
        let back: Measure = serde_json::from_str(&json).unwrap();
        assert_eq!(back, m);
    }
}
