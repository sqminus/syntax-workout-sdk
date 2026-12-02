//! Ergonomic construction of workout trees.
//!
//! Free functions build measures ([`reps`], [`weight`], ...), intensities
//! ([`rpe`], [`rir`], ...), and nodes ([`set`], [`exercise`], [`block`],
//! [`session`]). Closures receive a `&mut` builder for the node's children.
//! [`WorkoutBuilder`] wraps the root in a [`Workout`]. Every node gets a fresh
//! [`NodeId`].
//!
//! ```
//! use syntax_workout_core::builder::*;
//! use syntax_workout_core::{ExecutionMode, Intensity, WeightUnit};
//!
//! let workout = WorkoutBuilder::new("circuit-1")
//!     .sport("strength")
//!     .root(session("Full Body", |s| {
//!         s.block(ExecutionMode::Circuit { rounds: 3 }, |b| {
//!             b.rest(60.0)
//!                 .exercise("Squat", |e| {
//!                     e.set(vec![weight(60.0, WeightUnit::Kg), reps(15)], None);
//!                 })
//!                 .exercise("Push-up", |e| {
//!                     e.set(vec![reps(20)], Some(Intensity::Bodyweight));
//!                 });
//!         });
//!     }))
//!     .try_build()?;
//!
//! assert_eq!(workout.root.children[0].children.len(), 2);
//! # Ok::<(), syntax_workout_core::BuilderError>(())
//! ```

use std::collections::BTreeMap;
use std::fmt;

use crate::execution_mode::ExecutionMode;
use crate::intensity::Intensity;
use crate::lap::Lap;
use crate::measure::{DistanceUnit, Measure, WeightUnit};
use crate::node::{Node, NodeId, NodeKind, NodePayload};
use crate::stream::Streams;
use crate::workout::Workout;

/// [`Measure::Reps`].
pub fn reps(n: u32) -> Measure {
    Measure::Reps(n)
}

/// [`Measure::Weight`].
pub fn weight(amount: f64, unit: WeightUnit) -> Measure {
    Measure::Weight { amount, unit }
}

/// [`Measure::Distance`].
pub fn distance(amount: f64, unit: DistanceUnit) -> Measure {
    Measure::Distance { amount, unit }
}

/// [`Measure::Duration`] in seconds.
pub fn duration(seconds: f64) -> Measure {
    Measure::Duration { seconds }
}

/// [`Measure::HeartRate`] in bpm.
pub fn heart_rate(bpm: u32) -> Measure {
    Measure::HeartRate { bpm }
}

/// [`Measure::Calories`] in kilocalories.
pub fn calories(n: u32) -> Measure {
    Measure::Calories(n)
}

/// [`Intensity::RPE`].
pub fn rpe(value: f64) -> Intensity {
    Intensity::RPE(value)
}

/// [`Intensity::PercentOfMax`], as a fraction (`0.8` for 80%).
pub fn percent_1rm(value: f64) -> Intensity {
    Intensity::PercentOfMax(value)
}

/// [`Intensity::RIR`].
pub fn rir(n: u32) -> Intensity {
    Intensity::RIR(n)
}

/// A [`NodeKind::Set`] leaf with the given measures.
pub fn set(measures: Vec<Measure>, intensity: Option<Intensity>) -> Node {
    Node {
        id: NodeId::new(),
        kind: NodeKind::Set,
        name: None,
        children: vec![],
        payload: NodePayload::Leaf {
            measures,
            intensity,
        },
        metadata: BTreeMap::new(),
    }
}

/// A [`NodeKind::Exercise`] node; `f` adds its sets and settings.
pub fn exercise(name: &str, f: impl FnOnce(&mut ExerciseBuilder)) -> Node {
    let mut b = ExerciseBuilder {
        name: name.to_string(),
        children: vec![],
        measures: vec![],
        intensity: None,
        rest_seconds: None,
        metadata: BTreeMap::new(),
    };
    f(&mut b);
    Node {
        id: NodeId::new(),
        kind: NodeKind::Exercise,
        name: Some(b.name),
        children: b.children,
        payload: NodePayload::Exercise {
            measures: b.measures,
            intensity: b.intensity,
            rest_seconds: b.rest_seconds,
        },
        metadata: b.metadata,
    }
}

/// Collects the sets and settings of one exercise. See [`exercise`].
pub struct ExerciseBuilder {
    name: String,
    children: Vec<Node>,
    measures: Vec<Measure>,
    intensity: Option<Intensity>,
    rest_seconds: Option<f64>,
    metadata: BTreeMap<String, serde_json::Value>,
}

impl ExerciseBuilder {
    /// Appends a set.
    pub fn set(&mut self, measures: Vec<Measure>, intensity: Option<Intensity>) -> &mut Self {
        self.children.push(set(measures, intensity));
        self
    }

    /// Sets the rest between sets, in seconds.
    pub fn rest(&mut self, seconds: f64) -> &mut Self {
        self.rest_seconds = Some(seconds);
        self
    }

    /// Sets the exercise-level target intensity.
    pub fn intensity(&mut self, i: Intensity) -> &mut Self {
        self.intensity = Some(i);
        self
    }

    /// Inserts a metadata entry, replacing any previous value for `key`.
    pub fn meta(&mut self, key: &str, value: serde_json::Value) -> &mut Self {
        self.metadata.insert(key.into(), value);
        self
    }
}

/// A [`NodeKind::Block`] node; `f` adds its exercises and settings.
pub fn block(mode: ExecutionMode, f: impl FnOnce(&mut BlockBuilder)) -> Node {
    let mut b = BlockBuilder {
        name: None,
        children: vec![],
        rest_seconds: None,
        metadata: BTreeMap::new(),
    };
    f(&mut b);
    Node {
        id: NodeId::new(),
        kind: NodeKind::Block,
        name: b.name,
        children: b.children,
        payload: NodePayload::Block {
            execution_mode: mode,
            rest_seconds: b.rest_seconds,
        },
        metadata: b.metadata,
    }
}

/// Collects the exercises and settings of one block. See [`block`].
pub struct BlockBuilder {
    name: Option<String>,
    children: Vec<Node>,
    rest_seconds: Option<f64>,
    metadata: BTreeMap<String, serde_json::Value>,
}

impl BlockBuilder {
    /// Sets the block's display name.
    pub fn name(&mut self, name: &str) -> &mut Self {
        self.name = Some(name.into());
        self
    }

    /// Appends an exercise built by `f`.
    pub fn exercise(&mut self, name: &str, f: impl FnOnce(&mut ExerciseBuilder)) -> &mut Self {
        self.children.push(exercise(name, f));
        self
    }

    /// Sets the block's rest, in seconds.
    pub fn rest(&mut self, seconds: f64) -> &mut Self {
        self.rest_seconds = Some(seconds);
        self
    }
}

/// A [`NodeKind::Session`] node; `f` adds its blocks.
pub fn session(name: &str, f: impl FnOnce(&mut SessionBuilder)) -> Node {
    let mut b = SessionBuilder {
        name: name.to_string(),
        children: vec![],
        metadata: BTreeMap::new(),
    };
    f(&mut b);
    Node {
        id: NodeId::new(),
        kind: NodeKind::Session,
        name: Some(b.name),
        children: b.children,
        payload: NodePayload::Temporal { rest_seconds: None },
        metadata: b.metadata,
    }
}

/// Collects the blocks of one session. See [`session`].
pub struct SessionBuilder {
    name: String,
    children: Vec<Node>,
    metadata: BTreeMap<String, serde_json::Value>,
}

impl SessionBuilder {
    /// Appends a block built by `f`.
    pub fn block(&mut self, mode: ExecutionMode, f: impl FnOnce(&mut BlockBuilder)) -> &mut Self {
        self.children.push(block(mode, f));
        self
    }

    /// Inserts a metadata entry, replacing any previous value for `key`.
    pub fn meta(&mut self, key: &str, value: serde_json::Value) -> &mut Self {
        self.metadata.insert(key.into(), value);
        self
    }
}

/// Error returned by [`WorkoutBuilder::try_build`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BuilderError {
    /// [`WorkoutBuilder::root`] was never called.
    MissingRoot,
}

impl fmt::Display for BuilderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingRoot => f.write_str("WorkoutBuilder requires a root node"),
        }
    }
}

impl std::error::Error for BuilderError {}

/// Builds a [`Workout`] at [`Workout::SCHEMA_VERSION`].
pub struct WorkoutBuilder {
    id: String,
    sport: Option<String>,
    date: Option<String>,
    root: Option<Node>,
    streams: Option<Streams>,
    laps: Vec<Lap>,
    metadata: BTreeMap<String, serde_json::Value>,
}

impl WorkoutBuilder {
    /// Starts a workout with the given id and no root.
    pub fn new(id: &str) -> Self {
        Self {
            id: id.into(),
            sport: None,
            date: None,
            root: None,
            streams: None,
            laps: vec![],
            metadata: BTreeMap::new(),
        }
    }

    /// Sets [`Workout::sport`].
    pub fn sport(mut self, sport: &str) -> Self {
        self.sport = Some(sport.into());
        self
    }

    /// Sets [`Workout::date`].
    pub fn date(mut self, date: &str) -> Self {
        self.date = Some(date.into());
        self
    }

    /// Sets the root node. Required.
    pub fn root(mut self, node: Node) -> Self {
        self.root = Some(node);
        self
    }

    /// Sets [`Workout::streams`].
    pub fn streams(mut self, streams: Streams) -> Self {
        self.streams = Some(streams);
        self
    }

    /// Replaces [`Workout::laps`].
    pub fn laps(mut self, laps: Vec<Lap>) -> Self {
        self.laps = laps;
        self
    }

    /// Inserts a workout metadata entry, replacing any previous value for `key`.
    pub fn meta(mut self, key: &str, value: serde_json::Value) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }

    /// Finishes the workout.
    ///
    /// # Errors
    ///
    /// Returns [`BuilderError::MissingRoot`] if [`WorkoutBuilder::root`] was
    /// not called.
    pub fn try_build(self) -> Result<Workout, BuilderError> {
        let root = self.root.ok_or(BuilderError::MissingRoot)?;
        Ok(Workout {
            id: self.id,
            version: Workout::SCHEMA_VERSION.into(),
            sport: self.sport,
            date: self.date,
            root,
            streams: self.streams,
            laps: self.laps,
            metadata: self.metadata,
        })
    }

    /// Finishes the workout.
    ///
    /// # Panics
    ///
    /// Panics if [`WorkoutBuilder::root`] was not called. Use
    /// [`WorkoutBuilder::try_build`] to handle that case.
    pub fn build(self) -> Workout {
        match self.try_build() {
            Ok(workout) => workout,
            Err(err) => panic!("{err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_creates_valid_superset_workout() {
        let w = WorkoutBuilder::new("test-1")
            .sport("strength")
            .date("2026-03-29")
            .root(session("Upper Hypertrophy", |s| {
                s.block(ExecutionMode::Parallel, |b| {
                    b.name("Superset A")
                        .rest(90.0)
                        .exercise("DB Row", |e| {
                            e.rest(0.0)
                                .set(vec![weight(30.0, WeightUnit::Kg), reps(10)], Some(rpe(8.0)))
                                .set(vec![weight(30.0, WeightUnit::Kg), reps(10)], Some(rpe(8.0)));
                        })
                        .exercise("Incline Press", |e| {
                            e.rest(0.0)
                                .set(vec![weight(25.0, WeightUnit::Kg), reps(12)], Some(rpe(7.0)))
                                .set(vec![weight(25.0, WeightUnit::Kg), reps(12)], Some(rpe(7.0)));
                        });
                });
            }))
            .build();

        assert_eq!(w.sport, Some("strength".into()));
        assert_eq!(w.root.children.len(), 1);
        let blk = &w.root.children[0];
        assert_eq!(blk.children.len(), 2);
        assert_eq!(blk.name, Some("Superset A".into()));

        if let NodePayload::Block {
            execution_mode,
            rest_seconds,
        } = &blk.payload
        {
            assert_eq!(*execution_mode, ExecutionMode::Parallel);
            assert_eq!(*rest_seconds, Some(90.0));
        } else {
            panic!("expected Block payload");
        }

        assert_eq!(blk.children[0].children.len(), 2);
        assert_eq!(blk.children[0].name, Some("DB Row".into()));

        let errors = crate::validate::validate(&w.root);
        assert!(errors.is_empty(), "errors: {:?}", errors);
    }

    /// Builder produces valid Workout with streams/laps defaults.
    #[test]
    fn builder_defaults_streams_and_laps() {
        let w = WorkoutBuilder::new("test-defaults")
            .sport("running")
            .root(session("Easy Run", |s| {
                s.block(ExecutionMode::Sequential, |b| {
                    b.exercise("run", |e| {
                        e.set(vec![distance(5.0, DistanceUnit::Kilometers)], None);
                    });
                });
            }))
            .build();

        assert!(w.streams.is_none());
        assert!(w.laps.is_empty());
        assert_eq!(w.version, "1.1.0");
    }

    #[test]
    fn builder_creates_circuit() {
        let w = WorkoutBuilder::new("circuit-1")
            .sport("strength")
            .root(session("Full Body Circuit", |s| {
                s.block(ExecutionMode::Circuit { rounds: 3 }, |b| {
                    b.rest(60.0)
                        .exercise("Squat", |e| {
                            e.set(vec![weight(60.0, WeightUnit::Kg), reps(15)], None);
                        })
                        .exercise("Push-up", |e| {
                            e.set(vec![reps(20)], Some(Intensity::Bodyweight));
                        })
                        .exercise("Plank", |e| {
                            e.set(vec![duration(60.0)], None);
                        });
                });
            }))
            .build();

        let blk = &w.root.children[0];
        if let NodePayload::Block { execution_mode, .. } = &blk.payload {
            assert_eq!(*execution_mode, ExecutionMode::Circuit { rounds: 3 });
        } else {
            panic!("expected Block payload");
        }
        assert_eq!(blk.children.len(), 3);
    }

    #[test]
    fn try_build_without_root_is_an_error() {
        let err = WorkoutBuilder::new("no-root").try_build().unwrap_err();
        assert_eq!(err, BuilderError::MissingRoot);
        assert_eq!(err.to_string(), "WorkoutBuilder requires a root node");
    }

    #[test]
    #[should_panic(expected = "WorkoutBuilder requires a root node")]
    fn build_without_root_panics() {
        let _ = WorkoutBuilder::new("no-root").build();
    }
}
