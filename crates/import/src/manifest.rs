use serde::{Deserialize, Serialize};

use crate::model::{DistUnit, ImportWarning, RawCell, RowRole, SetKind, TzWarning, WeightUnit};

pub(crate) const IMPORTER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub importer_version: String,
    pub source: String,
    pub layout: String,
    pub delimiter: String,
    pub bom: bool,
    pub options: ManifestOptions,
    pub source_sha256: String,
    pub batch_id: String,
    pub warnings: Vec<ImportWarning>,
    pub sidecar_only_rows: usize,
    pub md_partial_rows: usize,
    pub workouts: Vec<ManifestWorkout>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestOptions {
    pub timezone: String,
    pub weight_unit: Option<WeightUnit>,
    pub distance_unit: Option<DistUnit>,
    pub keep_source_copy: bool,
    pub import_cross_source: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestWorkout {
    pub import_id: String,
    pub occurrence: u32,
    pub md_path: String,
    pub md_sha256: String,
    pub tz_warning: Option<TzWarning>,
    pub exercises: Vec<ManifestExercise>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestExercise {
    pub rows: Vec<ManifestRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestRow {
    pub line: usize,
    pub role: RowRole,
    pub set_kind: Option<SetKind>,
    pub set_order: Option<String>,
    pub md_partial: bool,
    pub exercise_index: usize,
    pub set_index: Option<usize>,
    /// Hevy only. `Some(0)` is a real superset; `None` means the cell was empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superset_id: Option<u32>,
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
