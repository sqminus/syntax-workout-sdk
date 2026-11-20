use serde::{Deserialize, Serialize};
use syntax_workout_markdown::ParsedSet;

/// Mass unit chosen by the caller for Strong B and D, or named by a Hevy column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeightUnit {
    Kg,
    Lbs,
}

/// Distance unit chosen by the caller for Strong B and D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DistUnit {
    Km,
    Mi,
    M,
}

impl WeightUnit {
    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Self::Kg => "kg",
            Self::Lbs => "lbs",
        }
    }
}

impl DistUnit {
    pub(crate) fn suffix(self) -> &'static str {
        match self {
            Self::Km => "km",
            Self::Mi => "mi",
            Self::M => "m",
        }
    }
}

/// CSV layout recognized from the header row and the delimiter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    StrongB,
    StrongC,
    StrongD,
    Hevy {
        weight: WeightUnit,
        distance: DistUnit,
    },
}

impl Layout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StrongB => "strong-b",
            Self::StrongC => "strong-c",
            Self::StrongD => "strong-d",
            Self::Hevy {
                weight: WeightUnit::Kg,
                distance: DistUnit::Km,
            } => "hevy-kg-km",
            Self::Hevy {
                weight: WeightUnit::Kg,
                distance: DistUnit::Mi,
            } => "hevy-kg-mi",
            Self::Hevy {
                weight: WeightUnit::Lbs,
                distance: DistUnit::Km,
            } => "hevy-lbs-km",
            Self::Hevy {
                weight: WeightUnit::Lbs,
                distance: DistUnit::Mi,
            } => "hevy-lbs-mi",
            Self::Hevy { .. } => "hevy",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "strong-b" => Self::StrongB,
            "strong-c" => Self::StrongC,
            "strong-d" => Self::StrongD,
            "hevy-kg-km" => Self::Hevy {
                weight: WeightUnit::Kg,
                distance: DistUnit::Km,
            },
            "hevy-kg-mi" => Self::Hevy {
                weight: WeightUnit::Kg,
                distance: DistUnit::Mi,
            },
            "hevy-lbs-km" => Self::Hevy {
                weight: WeightUnit::Lbs,
                distance: DistUnit::Km,
            },
            "hevy-lbs-mi" => Self::Hevy {
                weight: WeightUnit::Lbs,
                distance: DistUnit::Mi,
            },
            _ => return None,
        })
    }
}

impl std::fmt::Display for Layout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Header-only classification. Body faults are reported by [`crate::normalize`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub layout: Layout,
    pub delimiter: u8,
    pub bom: bool,
    pub header: Vec<String>,
}

/// Caller options. `timezone` is required; there is no default zone.
///
/// `weight_unit` and `distance_unit` are required for Strong B and D and must
/// be omitted for Strong C, whose header already names kilograms and meters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    pub timezone: String,
    pub weight_unit: Option<WeightUnit>,
    pub distance_unit: Option<DistUnit>,
    /// When true (the caller's usual choice), [`crate::plan`] includes a
    /// byte-exact `source.csv` next to the manifest.
    pub keep_source_copy: bool,
    /// When false (the default), a workout that matches another source's
    /// name and start time within two minutes is skipped. Set true to import it.
    pub import_cross_source: bool,
}

impl ImportOptions {
    pub fn new(timezone: impl Into<String>) -> Self {
        Self {
            timezone: timezone.into(),
            weight_unit: None,
            distance_unit: None,
            keep_source_copy: true,
            import_cross_source: false,
        }
    }

    pub fn weight_unit(mut self, unit: WeightUnit) -> Self {
        self.weight_unit = Some(unit);
        self
    }

    pub fn distance_unit(mut self, unit: DistUnit) -> Self {
        self.distance_unit = Some(unit);
        self
    }

    pub fn import_cross_source(mut self, yes: bool) -> Self {
        self.import_cross_source = yes;
        self
    }
}

/// Paths and import ids the app already has.
///
/// `workout_paths` keeps a planned file from reusing an existing path.
/// `import_ids` is `(import_id, sha256 of that workout's markdown)`. A match
/// with the same sha256 is skipped. A match with a different sha256 is a
/// conflict and is not overwritten.
///
/// `workouts` carries the name, source, local start, and markdown path used to
/// notice a cross-source duplicate and to rebuild an identical sidecar.
/// When it is empty, only `import_ids` is consulted.
///
/// `existing_files` holds sidecar bytes (`manifest.json`, `source.csv`) keyed
/// by vault-relative path. A planned sidecar with the same bytes is not a new
/// file. Different bytes are a conflict.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VaultIndex {
    pub import_ids: Vec<(String, String)>,
    pub workout_paths: Vec<String>,
    pub workouts: Vec<IndexedWorkout>,
    pub existing_files: Vec<IndexedFile>,
}

/// One workout already in the vault, used for cross-source duplicate checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedWorkout {
    pub import_id: String,
    pub md_sha256: String,
    pub source: String,
    pub name: String,
    /// `YYYY-MM-DD HH:MM:SS` in the export's wall clock.
    pub local_wall: String,
    /// Vault-relative path of the markdown file, such as `workouts/2024-01-08_064500.workout.md`.
    pub md_path: String,
}

/// Bytes of a file that already exists in the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedFile {
    pub relative_path: String,
    pub contents: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    Workout,
    Manifest,
    Source,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    pub relative_path: String,
    pub contents: Vec<u8>,
    pub kind: FileKind,
}

/// A resolved civil time that fell in a DST fold or gap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TzWarning {
    /// Autumn repeated hour. The earlier offset was kept.
    RepeatedHour { offset: String },
    /// Spring skipped hour. The local time was shifted forward.
    SkippedHour { shifted_to: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportWarning {
    BomPresent,
    RepeatedHour {
        wall_time: String,
        offset: String,
    },
    SkippedHour {
        wall_time: String,
        shifted_to: String,
    },
    /// The same workout key occurred again in a later, non-adjacent run.
    SplitWorkout {
        wall_time: String,
        workout_name: String,
        occurrence: u32,
    },
    /// C and D exports may mean different things by an `(Assisted)` weight.
    AssistedWeightMeaningUnconfirmed {
        exercises: Vec<String>,
    },
    InconsistentWorkoutNotes {
        wall_time: String,
        workout_name: String,
    },
    InconsistentDuration {
        wall_time: String,
        workout_name: String,
    },
    AlreadyImported {
        import_id: String,
    },
    Conflict {
        import_id: String,
        existing_sha256: String,
        new_sha256: String,
    },
    CrossSourceDuplicate {
        import_id: String,
        existing_import_id: String,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub layout: Layout,
    pub delimiter: u8,
    pub bom: bool,
    pub source_sha256: String,
    pub batch_id: String,
    pub workout_count: usize,
    pub sidecar_only_rows: usize,
    pub md_partial_rows: usize,
    pub warnings: Vec<ImportWarning>,
    /// How many `VaultIndex.import_ids` the caller passed.
    pub supplied_import_ids: usize,
    pub already_imported: Vec<String>,
    pub conflicts: Vec<ImportConflict>,
    pub cross_source_skipped: Vec<CrossSourceSkip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportConflict {
    pub import_id: String,
    pub existing_sha256: String,
    pub new_sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossSourceSkip {
    pub import_id: String,
    pub existing_import_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    pub files: Vec<PlannedFile>,
    pub report: ImportReport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewInstant {
    pub workout_name: String,
    pub wall_time: String,
    pub local: String,
    pub utc: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    pub detected: Detected,
    pub warnings: Vec<ImportWarning>,
    pub workout_count: usize,
    pub sidecar_only_rows: usize,
    pub md_partial_rows: usize,
    pub already_imported: usize,
    pub conflicts: usize,
    pub cross_source_skipped: usize,
    pub first: Option<PreviewInstant>,
    pub last: Option<PreviewInstant>,
    pub assisted_exercises: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetKind {
    Working,
    Warmup,
    Drop,
    Failure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowRole {
    Set,
    MdPartial,
    EmptySet,
    RestTimer,
    ExerciseNote,
    Unwritten,
}

impl RowRole {
    pub fn is_sidecar_only(self) -> bool {
        matches!(self, Self::EmptySet | Self::RestTimer | Self::Unwritten)
    }
}

/// One raw CSV cell. `quoted` distinguishes `""` from a field that was absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawCell {
    pub column: String,
    pub raw: String,
    pub quoted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormSet {
    pub raw_line: String,
    pub parsed: ParsedSet,
    pub kind: SetKind,
    pub md_partial: bool,
    pub source_line: usize,
    pub set_order: String,
    pub cells: Vec<RawCell>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NormRow {
    Set(NormSet),
    EmptySet {
        source_line: usize,
        set_order: String,
        cells: Vec<RawCell>,
    },
    RestTimer {
        source_line: usize,
        seconds_raw: String,
        cells: Vec<RawCell>,
    },
    ExerciseNote {
        source_line: usize,
        text: String,
        cells: Vec<RawCell>,
    },
    Unwritten {
        source_line: usize,
        set_order: String,
        cells: Vec<RawCell>,
    },
}

impl NormRow {
    pub fn cells(&self) -> &[RawCell] {
        match self {
            Self::Set(set) => &set.cells,
            Self::EmptySet { cells, .. }
            | Self::RestTimer { cells, .. }
            | Self::ExerciseNote { cells, .. }
            | Self::Unwritten { cells, .. } => cells,
        }
    }

    pub fn source_line(&self) -> usize {
        match self {
            Self::Set(set) => set.source_line,
            Self::EmptySet { source_line, .. }
            | Self::RestTimer { source_line, .. }
            | Self::ExerciseNote { source_line, .. }
            | Self::Unwritten { source_line, .. } => *source_line,
        }
    }

    pub fn role(&self) -> RowRole {
        match self {
            Self::Set(set) if set.md_partial => RowRole::MdPartial,
            Self::Set(_) => RowRole::Set,
            Self::EmptySet { .. } => RowRole::EmptySet,
            Self::RestTimer { .. } => RowRole::RestTimer,
            Self::ExerciseNote { .. } => RowRole::ExerciseNote,
            Self::Unwritten { .. } => RowRole::Unwritten,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NormExercise {
    /// Exercise name as exported, before heading sanitizing.
    pub name_original: String,
    /// Text after `## `, which the markdown parser keeps as `raw_heading`.
    pub name_heading: String,
    /// `raw_heading` after the parser strips a leading `1.` / `1)` / `1-`.
    pub name_view: String,
    /// Non-empty blockquote lines written under this exercise.
    pub notes_md: Vec<String>,
    pub rows: Vec<NormRow>,
}

/// One imported workout, in source order.
///
/// [`crate::project`] rebuilds this from the generated markdown plus the
/// manifest. It does not read `source.csv`.
#[derive(Debug, Clone, PartialEq)]
pub struct NormWorkout {
    pub import_id: String,
    pub occurrence: u32,
    pub layout: Layout,
    pub raw_started_at: String,
    /// `YYYY-MM-DD HH:MM:SS` from the export's wall clock, with seconds `00` for Hevy.
    pub local_wall: String,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub utc: String,
    pub timezone: String,
    pub tz_warning: Option<TzWarning>,
    pub workout_name: String,
    pub title_date: String,
    pub title: String,
    pub workout_number: Option<String>,
    pub raw_duration: String,
    pub duration_md: Option<String>,
    pub duration_minutes_floor: Option<u64>,
    pub status: String,
    pub hybrid: bool,
    pub workout_notes_raw: String,
    /// Non-empty workout blockquote lines, in order.
    pub workout_notes_md: Vec<String>,
    pub exercises: Vec<NormExercise>,
    pub md_sha256: String,
}

impl NormWorkout {
    pub fn sidecar_only_rows(&self) -> usize {
        self.exercises
            .iter()
            .flat_map(|exercise| exercise.rows.iter())
            .filter(|row| row.role().is_sidecar_only())
            .count()
    }

    pub fn md_partial_rows(&self) -> usize {
        self.exercises
            .iter()
            .flat_map(|exercise| exercise.rows.iter())
            .filter(|row| row.role() == RowRole::MdPartial)
            .count()
    }
}
