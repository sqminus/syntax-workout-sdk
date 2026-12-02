//! The `manifest.json` sidecar written next to each import batch.

use serde::{Deserialize, Serialize};

use crate::model::{DistUnit, ImportWarning, RawCell, RowRole, SetKind, TzWarning, WeightUnit};

pub(crate) const IMPORTER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Batch-level record of one import: options, warnings, and every CSV row.
///
/// Together with the markdown it lets [`crate::project`] rebuild the
/// normalized workouts without reading `source.csv`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    /// Version of this crate that wrote the manifest.
    pub importer_version: String,
    /// `strong` or `hevy`.
    pub source: String,
    /// [`Layout::as_str`](crate::Layout::as_str) of the source file.
    pub layout: String,
    /// Field delimiter as a one-character string.
    pub delimiter: String,
    /// Whether the source had a UTF-8 BOM.
    pub bom: bool,
    /// Options the import ran with.
    pub options: ManifestOptions,
    /// sha256 of the CSV bytes, lowercase hex.
    pub source_sha256: String,
    /// Batch id; also the sidecar directory name.
    pub batch_id: String,
    /// Parse warnings (dedup warnings are not recorded here).
    pub warnings: Vec<ImportWarning>,
    /// Rows recorded only here, not in markdown.
    pub sidecar_only_rows: usize,
    /// Rows written as partial set lines.
    pub md_partial_rows: usize,
    /// Workouts in this batch.
    pub workouts: Vec<ManifestWorkout>,
}

/// [`ImportOptions`](crate::ImportOptions) as recorded in the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestOptions {
    /// IANA timezone.
    pub timezone: String,
    /// Caller-supplied weight unit.
    pub weight_unit: Option<WeightUnit>,
    /// Caller-supplied distance unit.
    pub distance_unit: Option<DistUnit>,
    /// Whether `source.csv` was kept.
    pub keep_source_copy: bool,
    /// Whether cross-source duplicates were imported.
    pub import_cross_source: bool,
}

/// One workout of the batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestWorkout {
    /// The workout's `import_id`.
    pub import_id: String,
    /// 1-based occurrence of the same source, start, and name.
    pub occurrence: u32,
    /// Vault-relative path of the markdown file.
    pub md_path: String,
    /// sha256 of the markdown bytes, lowercase hex.
    pub md_sha256: String,
    /// Set when the start fell in a DST fold or gap.
    pub tz_warning: Option<TzWarning>,
    /// Exercise blocks, in markdown order.
    pub exercises: Vec<ManifestExercise>,
}

/// The CSV rows of one exercise block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestExercise {
    /// Rows in source order.
    pub rows: Vec<ManifestRow>,
}

/// One CSV row and where it went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestRow {
    /// 1-based CSV line number.
    pub line: usize,
    /// How the row was represented.
    pub role: RowRole,
    /// Set kind, for set rows.
    pub set_kind: Option<SetKind>,
    /// Set-order cell as exported.
    pub set_order: Option<String>,
    /// The set line could not carry every value.
    pub md_partial: bool,
    /// Index of the exercise in the markdown.
    pub exercise_index: usize,
    /// Index of the set line within the exercise, for written sets.
    pub set_index: Option<usize>,
    /// Hevy only. `Some(0)` is a real superset; `None` means the cell was empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<u32>,
    /// Every cell of the row.
    pub cells: Vec<RawCell>,
}

pub(crate) fn to_bytes(manifest: &Manifest) -> Result<Vec<u8>, serde_json::Error> {
    let mut bytes = serde_json::to_vec(manifest)?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(crate) fn from_bytes(bytes: &[u8]) -> Result<Manifest, serde_json::Error> {
    serde_json::from_slice(bytes)
}
