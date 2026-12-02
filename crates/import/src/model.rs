//! Public data types: options, vault index, plans, reports, and normalized workouts.

use serde::{Deserialize, Serialize};
use syntax_workout_markdown::ParsedSet;

/// Mass unit chosen by the caller for Strong B and D, or named by a Hevy column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WeightUnit {
    /// Kilograms (`kg`).
    Kg,
    /// Pounds (`lbs`).
    Lbs,
}

/// Distance unit chosen by the caller for Strong B and D.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DistUnit {
    /// Kilometers (`km`).
    Km,
    /// Miles (`mi`).
    Mi,
    /// Meters (`m`).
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
    /// Strong layout B: caller supplies weight and distance units.
    StrongB,
    /// Strong layout C: header names kilograms and meters.
    StrongC,
    /// Strong layout D: caller supplies weight and distance units.
    StrongD,
    /// Hevy, with units taken from the column names.
    Hevy {
        /// Unit of the weight column.
        weight: WeightUnit,
        /// Unit of the distance column.
        distance: DistUnit,
    },
}

impl Layout {
    /// Stable identifier, e.g. `strong-c` or `hevy-kg-km`. Written to the manifest.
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
    /// Recognized layout.
    pub layout: Layout,
    /// Field delimiter byte, e.g. `b','` or `b';'`.
    pub delimiter: u8,
    /// Whether the file starts with a UTF-8 byte-order mark.
    pub bom: bool,
    /// Header row cells, in order.
    pub header: Vec<String>,
}

/// Caller options. `timezone` is required; there is no default zone.
///
/// `weight_unit` and `distance_unit` are required for Strong B and D and must
/// be omitted for Strong C, whose header already names kilograms and meters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOptions {
    /// IANA zone of the export's wall-clock times, e.g. `Europe/London`.
    pub timezone: String,
    /// Weight unit for Strong B and D.
    pub weight_unit: Option<WeightUnit>,
    /// Distance unit for Strong B and D.
    pub distance_unit: Option<DistUnit>,
    /// When true (the caller's usual choice), [`crate::plan`] includes a
    /// byte-exact `source.csv` next to the manifest.
    pub keep_source_copy: bool,
    /// When false (the default), a workout that matches another source's
    /// name and start time within two minutes is skipped. Set true to import it.
    pub import_cross_source: bool,
}

impl ImportOptions {
    /// Options for `timezone` with no units, a source copy, and cross-source
    /// duplicates skipped.
    pub fn new(timezone: impl Into<String>) -> Self {
        Self {
            timezone: timezone.into(),
            weight_unit: None,
            distance_unit: None,
            keep_source_copy: true,
            import_cross_source: false,
        }
    }

    /// Sets [`ImportOptions::weight_unit`].
    pub fn weight_unit(mut self, unit: WeightUnit) -> Self {
        self.weight_unit = Some(unit);
        self
    }

    /// Sets [`ImportOptions::distance_unit`].
    pub fn distance_unit(mut self, unit: DistUnit) -> Self {
        self.distance_unit = Some(unit);
        self
    }

    /// Sets [`ImportOptions::import_cross_source`].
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
    /// `(import_id, markdown sha256)` pairs already in the vault.
    pub import_ids: Vec<(String, String)>,
    /// Vault-relative paths of existing workout files.
    pub workout_paths: Vec<String>,
    /// Existing imported workouts, for cross-source and sidecar checks.
    pub workouts: Vec<IndexedWorkout>,
    /// Existing sidecar files and their bytes.
    pub existing_files: Vec<IndexedFile>,
}

/// One workout already in the vault, used for cross-source duplicate checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedWorkout {
    /// The workout's `import_id` metadata.
    pub import_id: String,
    /// sha256 of the workout's markdown bytes, lowercase hex.
    pub md_sha256: String,
    /// The workout's `source` metadata, e.g. `strong` or `hevy`.
    pub source: String,
    /// Workout name as exported.
    pub name: String,
    /// `YYYY-MM-DD HH:MM:SS` in the export's wall clock.
    pub local_wall: String,
    /// Vault-relative path of the markdown file, such as `workouts/2024-01-08_064500.workout.md`.
    pub md_path: String,
}

/// Bytes of a file that already exists in the vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedFile {
    /// Vault-relative path.
    pub relative_path: String,
    /// File bytes.
    pub contents: Vec<u8>,
}

/// What a [`PlannedFile`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// A `.workout.md` file.
    Workout,
    /// The batch `manifest.json` sidecar.
    Manifest,
    /// The byte-exact `source.csv` copy.
    Source,
}

/// One file the caller should write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedFile {
    /// Vault-relative destination path.
    pub relative_path: String,
    /// Exact bytes to write.
    pub contents: Vec<u8>,
    /// What the file is.
    pub kind: FileKind,
}

/// A resolved civil time that fell in a DST fold or gap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TzWarning {
    /// Autumn repeated hour. The earlier offset was kept.
    RepeatedHour {
        /// UTC offset that was kept, e.g. `+01:00`.
        offset: String,
    },
    /// Spring skipped hour. The local time was shifted forward.
    SkippedHour {
        /// Resolved local time, RFC 3339 with offset.
        shifted_to: String,
    },
}

/// A non-fatal finding, recorded in the report and (for parse warnings) the
/// manifest. Serialized with a `kind` tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ImportWarning {
    /// The file starts with a UTF-8 byte-order mark.
    BomPresent,
    /// A start time fell in a repeated hour; see [`TzWarning::RepeatedHour`].
    RepeatedHour {
        /// Wall time as exported.
        wall_time: String,
        /// UTC offset that was kept.
        offset: String,
    },
    /// A start time fell in a skipped hour; see [`TzWarning::SkippedHour`].
    SkippedHour {
        /// Wall time as exported.
        wall_time: String,
        /// Resolved local time, RFC 3339 with offset.
        shifted_to: String,
    },
    /// The same workout key occurred again in a later, non-adjacent run.
    SplitWorkout {
        /// Wall time as exported.
        wall_time: String,
        /// Workout name as exported.
        workout_name: String,
        /// 1-based occurrence of this key.
        occurrence: u32,
    },
    /// C and D exports may mean different things by an `(Assisted)` weight.
    AssistedWeightMeaningUnconfirmed {
        /// Affected exercise names.
        exercises: Vec<String>,
    },
    /// Rows of one workout disagree on the workout notes; the first is used.
    InconsistentWorkoutNotes {
        /// Wall time as exported.
        wall_time: String,
        /// Workout name as exported.
        workout_name: String,
    },
    /// Rows of one workout disagree on the duration; the first is used.
    InconsistentDuration {
        /// Wall time as exported.
        wall_time: String,
        /// Workout name as exported.
        workout_name: String,
    },
    /// The workout is already in the vault with identical markdown; skipped.
    AlreadyImported {
        /// The skipped workout.
        import_id: String,
    },
    /// The workout is in the vault with different markdown; not overwritten.
    Conflict {
        /// The conflicting workout.
        import_id: String,
        /// sha256 of the markdown in the vault.
        existing_sha256: String,
        /// sha256 of the newly planned markdown.
        new_sha256: String,
    },
    /// Another source already has this workout; skipped unless
    /// [`ImportOptions::import_cross_source`] is set.
    CrossSourceDuplicate {
        /// The skipped workout.
        import_id: String,
        /// The matching workout already in the vault.
        existing_import_id: String,
        /// Workout name.
        name: String,
    },
}

/// Summary of one [`crate::plan`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    /// Detected layout.
    pub layout: Layout,
    /// Field delimiter byte.
    pub delimiter: u8,
    /// Whether the file had a UTF-8 BOM.
    pub bom: bool,
    /// sha256 of the CSV bytes, lowercase hex.
    pub source_sha256: String,
    /// `<source>-<first 12 hex of source_sha256>`; names the sidecar directory.
    pub batch_id: String,
    /// Workouts planned for writing.
    pub workout_count: usize,
    /// Rows recorded only in the manifest (empty sets, rest timers, unwritable rows).
    pub sidecar_only_rows: usize,
    /// Rows written as a set line that could not carry every value.
    pub md_partial_rows: usize,
    /// Parse warnings plus dedup warnings.
    pub warnings: Vec<ImportWarning>,
    /// How many `VaultIndex.import_ids` the caller passed.
    pub supplied_import_ids: usize,
    /// Workouts skipped because identical markdown is already in the vault.
    pub already_imported: Vec<String>,
    /// Workouts or sidecars that differ from what is in the vault. When
    /// non-empty, the caller must write nothing.
    pub conflicts: Vec<ImportConflict>,
    /// Workouts skipped as cross-source duplicates.
    pub cross_source_skipped: Vec<CrossSourceSkip>,
}

/// A planned file whose path already holds different content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportConflict {
    /// Workout `import_id`, or the sidecar path for a sidecar conflict.
    pub import_id: String,
    /// sha256 of the bytes in the vault.
    pub existing_sha256: String,
    /// sha256 of the planned bytes.
    pub new_sha256: String,
}

/// A workout skipped because another source already imported it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrossSourceSkip {
    /// The skipped workout.
    pub import_id: String,
    /// The matching workout already in the vault.
    pub existing_import_id: String,
    /// Workout name.
    pub name: String,
}

/// Output of [`crate::plan`]: files to write and a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPlan {
    /// Files to write, in order: workouts, then the manifest, then the source copy.
    pub files: Vec<PlannedFile>,
    /// What was planned, skipped, and found.
    pub report: ImportReport,
}

/// The start of one workout, for preview display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewInstant {
    /// Workout name as exported.
    pub workout_name: String,
    /// Start time as exported.
    pub wall_time: String,
    /// Resolved local time, RFC 3339 with offset.
    pub local: String,
    /// Resolved UTC instant.
    pub utc: String,
}

/// Output of [`crate::preview`]: counts and warnings without file contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportPreview {
    /// Header classification.
    pub detected: Detected,
    /// Same as [`ImportReport::warnings`].
    pub warnings: Vec<ImportWarning>,
    /// Workouts that would be written.
    pub workout_count: usize,
    /// See [`ImportReport::sidecar_only_rows`].
    pub sidecar_only_rows: usize,
    /// See [`ImportReport::md_partial_rows`].
    pub md_partial_rows: usize,
    /// Number of workouts already imported.
    pub already_imported: usize,
    /// Number of conflicts.
    pub conflicts: usize,
    /// Number of cross-source duplicates skipped.
    pub cross_source_skipped: usize,
    /// Earliest workout in source order.
    pub first: Option<PreviewInstant>,
    /// Latest workout in source order.
    pub last: Option<PreviewInstant>,
    /// Exercises flagged by [`ImportWarning::AssistedWeightMeaningUnconfirmed`].
    pub assisted_exercises: Vec<String>,
}

/// Kind of a set row, from the set-order column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetKind {
    /// A numbered working set.
    Working,
    /// A warmup set.
    Warmup,
    /// A drop set.
    Drop,
    /// A set taken to failure.
    Failure,
}

/// How one CSV row was represented in the vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowRole {
    /// Written as a complete set line.
    Set,
    /// Written as a set line that could not carry every value; the manifest
    /// keeps the full row.
    MdPartial,
    /// A set row with no values; manifest only.
    EmptySet,
    /// A Strong rest-timer row; manifest only.
    RestTimer,
    /// An exercise note row, written as a blockquote.
    ExerciseNote,
    /// A set row whose values have no set-line form; manifest only.
    Unwritten,
}

impl RowRole {
    /// Whether the row appears only in the manifest, not in the markdown.
    pub fn is_sidecar_only(self) -> bool {
        matches!(self, Self::EmptySet | Self::RestTimer | Self::Unwritten)
    }
}

/// One raw CSV cell. `quoted` distinguishes `""` from a field that was absent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawCell {
    /// Header name of the column.
    pub column: String,
    /// Cell text as read, without surrounding quotes.
    pub raw: String,
    /// Whether the field was quoted in the source.
    pub quoted: bool,
}

/// A row written as a set line.
#[derive(Debug, Clone, PartialEq)]
pub struct NormSet {
    /// Set line text after `- `.
    pub raw_line: String,
    /// The markdown parser's reading of `raw_line`.
    pub parsed: ParsedSet,
    /// Kind from the set-order column.
    pub kind: SetKind,
    /// The line could not carry every value; see [`RowRole::MdPartial`].
    pub md_partial: bool,
    /// 1-based CSV line number of the row.
    pub source_line: usize,
    /// Set-order cell as exported.
    pub set_order: String,
    /// Every cell of the row.
    pub cells: Vec<RawCell>,
}

/// One CSV row of an exercise, by [`RowRole`].
#[derive(Debug, Clone, PartialEq)]
pub enum NormRow {
    /// [`RowRole::Set`] or [`RowRole::MdPartial`].
    Set(NormSet),
    /// [`RowRole::EmptySet`].
    EmptySet {
        /// 1-based CSV line number.
        source_line: usize,
        /// Set-order cell as exported.
        set_order: String,
        /// Every cell of the row.
        cells: Vec<RawCell>,
    },
    /// [`RowRole::RestTimer`].
    RestTimer {
        /// 1-based CSV line number.
        source_line: usize,
        /// Seconds cell as exported.
        seconds_raw: String,
        /// Every cell of the row.
        cells: Vec<RawCell>,
    },
    /// [`RowRole::ExerciseNote`].
    ExerciseNote {
        /// 1-based CSV line number.
        source_line: usize,
        /// Note text.
        text: String,
        /// Every cell of the row.
        cells: Vec<RawCell>,
    },
    /// [`RowRole::Unwritten`].
    Unwritten {
        /// 1-based CSV line number.
        source_line: usize,
        /// Set-order cell as exported.
        set_order: String,
        /// Every cell of the row.
        cells: Vec<RawCell>,
    },
}

impl NormRow {
    /// Every cell of the row.
    pub fn cells(&self) -> &[RawCell] {
        match self {
            Self::Set(set) => &set.cells,
            Self::EmptySet { cells, .. }
            | Self::RestTimer { cells, .. }
            | Self::ExerciseNote { cells, .. }
            | Self::Unwritten { cells, .. } => cells,
        }
    }

    /// 1-based CSV line number of the row.
    pub fn source_line(&self) -> usize {
        match self {
            Self::Set(set) => set.source_line,
            Self::EmptySet { source_line, .. }
            | Self::RestTimer { source_line, .. }
            | Self::ExerciseNote { source_line, .. }
            | Self::Unwritten { source_line, .. } => *source_line,
        }
    }

    /// How the row was represented.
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

/// One exercise block of a workout.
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
    /// CSV rows of this exercise, in source order.
    pub rows: Vec<NormRow>,
}

/// One imported workout, in source order.
///
/// [`crate::project`] rebuilds this from the generated markdown plus the
/// manifest. It does not read `source.csv`.
#[derive(Debug, Clone, PartialEq)]
pub struct NormWorkout {
    /// Stable id from source, start time, name, and occurrence.
    pub import_id: String,
    /// 1-based occurrence of the same source, start, and name.
    pub occurrence: u32,
    /// Layout of the source file.
    pub layout: Layout,
    /// Start time cell as exported.
    pub raw_started_at: String,
    /// `YYYY-MM-DD HH:MM:SS` from the export's wall clock, with seconds `00` for Hevy.
    pub local_wall: String,
    /// `started_at` metadata: local time, RFC 3339 with offset.
    pub started_at: String,
    /// `ended_at` metadata (Hevy only).
    pub ended_at: Option<String>,
    /// Start as a UTC instant.
    pub utc: String,
    /// `timezone` metadata (IANA name).
    pub timezone: String,
    /// Set when the start fell in a DST fold or gap.
    pub tz_warning: Option<TzWarning>,
    /// Workout name as exported.
    pub workout_name: String,
    /// `YYYY-MM-DD` of the heading.
    pub title_date: String,
    /// Heading title after sanitizing; may be empty.
    pub title: String,
    /// Strong `Workout #` cell, when the layout has one.
    pub workout_number: Option<String>,
    /// Duration cell as exported; empty when absent.
    pub raw_duration: String,
    /// `duration` metadata, e.g. `45min` or `90s`.
    pub duration_md: Option<String>,
    /// `duration_md` in whole minutes, rounded down.
    pub duration_minutes_floor: Option<u64>,
    /// `status` metadata; always `finished` for imports.
    pub status: String,
    /// `type: hybrid`: the workout has both strength and distance sets.
    pub hybrid: bool,
    /// Workout notes cell as exported.
    pub workout_notes_raw: String,
    /// Non-empty workout blockquote lines, in order.
    pub workout_notes_md: Vec<String>,
    /// Exercise blocks, in source order.
    pub exercises: Vec<NormExercise>,
    /// sha256 of the markdown bytes, lowercase hex.
    pub md_sha256: String,
}

impl NormWorkout {
    /// Rows recorded only in the manifest.
    pub fn sidecar_only_rows(&self) -> usize {
        self.exercises
            .iter()
            .flat_map(|exercise| exercise.rows.iter())
            .filter(|row| row.role().is_sidecar_only())
            .count()
    }

    /// Rows written as a partial set line.
    pub fn md_partial_rows(&self) -> usize {
        self.exercises
            .iter()
            .flat_map(|exercise| exercise.rows.iter())
            .filter(|row| row.role() == RowRole::MdPartial)
            .count()
    }
}
