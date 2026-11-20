use std::cell::Cell;
use std::collections::{HashMap, HashSet};

use syntax_workout_markdown::{Editability, MarkdownDocument, SetBody};

use crate::error::{FieldFault, ImportError};
use crate::hash::{import_id, sha256_hex};
use crate::manifest::{ManifestExercise, ManifestRow};
use crate::model::{
    Detected, DistUnit, ImportOptions, ImportWarning, Layout, NormExercise, NormRow, NormSet,
    NormWorkout, RawCell, RowRole, SetKind, TzWarning, WeightUnit,
};
use crate::read::{self, LexCell, Record, Table};
use crate::time::{self, ResolvedTime};

const STRONG_B: &[&str] = &[
    "Date",
    "Workout Name",
    "Duration",
    "Exercise Name",
    "Set Order",
    "Weight",
    "Reps",
    "Distance",
    "Seconds",
    "Notes",
    "Workout Notes",
    "RPE",
];
const STRONG_C: &[&str] = &[
    "Workout #",
    "Date",
    "Workout Name",
    "Duration (sec)",
    "Exercise Name",
    "Set Order",
    "Weight (kg)",
    "Reps",
    "RPE",
    "Distance (meters)",
    "Seconds",
    "Notes",
    "Workout Notes",
];
const STRONG_D: &[&str] = &[
    "Date",
    "Workout Name",
    "Duration",
    "Exercise Name",
    "Set Order",
    "Weight",
    "Reps",
    "Distance",
    "Seconds",
    "RPE",
];
const STRONG_A_12: &[&str] = &[
    "Date",
    "Workout Name",
    "Exercise Name",
    "Set Order",
    "Weight",
    "Weight Unit",
    "Reps",
    "Distance",
    "Distance Unit",
    "Seconds",
    "Notes",
    "Workout Notes",
];
const STRONG_A_14: &[&str] = &[
    "Date",
    "Workout Name",
    "Exercise Name",
    "Set Order",
    "Weight",
    "Weight Unit",
    "Reps",
    "RPE",
    "Distance",
    "Distance Unit",
    "Seconds",
    "Notes",
    "Workout Notes",
    "Workout Duration",
];

pub(crate) struct Built {
    pub norm: NormWorkout,
    pub markdown: String,
}

pub(crate) struct Outcome {
    pub detected: Detected,
    pub warnings: Vec<ImportWarning>,
    pub source_sha256: String,
    pub batch_id: String,
    pub workouts: Vec<Built>,
}

pub(crate) fn prepare(bytes: &[u8], opts: &ImportOptions) -> Result<Outcome, ImportError> {
    let table = read::read_table(bytes)?;
    let detected = identify(&table)?;
    let (weight_unit, distance_unit) = units_for(detected.layout, opts)?;
    let zone = time::require_timezone(&opts.timezone)?;
    let cols = columns(&detected.header);
    let mut faults = Vec::new();
    let mut src_rows = Vec::new();
    for record in table.records.iter().skip(1) {
        match validate_row(record, &cols, detected.layout) {
            Ok(row) => src_rows.push(row),
            Err(mut row_faults) => faults.append(&mut row_faults),
        }
    }
    if !faults.is_empty() {
        faults.sort_by(|a, b| a.line.cmp(&b.line).then(a.column.cmp(&b.column)));
        return Err(ImportError::InvalidFields { faults });
    }
    if src_rows.is_empty() {
        return Err(ImportError::NoWorkoutRows);
    }

    let mut warnings = Vec::new();
    if table.bom {
        warnings.push(ImportWarning::BomPresent);
    }
    let groups = group_workouts(&src_rows, &cols);
    let mut assisted = Vec::new();
    let mut workouts = Vec::new();
    for group in groups {
        let resolved = time::resolve(&group.local_wall, &zone)?;
        if let Some(warning) = &resolved.warning {
            warnings.push(match warning {
                TzWarning::RepeatedHour { offset } => ImportWarning::RepeatedHour {
                    wall_time: group.key.date.clone(),
                    offset: offset.clone(),
                },
                TzWarning::SkippedHour { shifted_to } => ImportWarning::SkippedHour {
                    wall_time: group.key.date.clone(),
                    shifted_to: shifted_to.clone(),
                },
            });
        }
        if group.occurrence > 1 {
            warnings.push(ImportWarning::SplitWorkout {
                wall_time: group.key.date.clone(),
                workout_name: group.key.name.clone(),
                occurrence: group.occurrence,
            });
        }
        if group.notes_differ {
            warnings.push(ImportWarning::InconsistentWorkoutNotes {
                wall_time: group.key.date.clone(),
                workout_name: group.key.name.clone(),
            });
        }
        if group.duration_differs {
            warnings.push(ImportWarning::InconsistentDuration {
                wall_time: group.key.date.clone(),
                workout_name: group.key.name.clone(),
            });
        }
        for row in &group.rows {
            remember_assisted(&mut assisted, &row.exercise);
        }
        let end_resolved = if group.end_local.is_empty() {
            None
        } else {
            let end_resolved = time::resolve(&group.end_local, &zone)?;
            let start_instant: jiff::Timestamp =
                resolved
                    .started_at
                    .parse()
                    .map_err(|err| ImportError::Inconsistent {
                        message: format!("started_at is not an instant: {err}"),
                    })?;
            let end_instant: jiff::Timestamp =
                end_resolved
                    .started_at
                    .parse()
                    .map_err(|err| ImportError::Inconsistent {
                        message: format!("ended_at is not an instant: {err}"),
                    })?;
            if end_instant < start_instant {
                return Err(ImportError::InvalidFields {
                    faults: vec![FieldFault {
                        line: group.rows[0].line,
                        column: "end_time".into(),
                        reason: "end_time is before start_time".into(),
                    }],
                });
            }
            Some(end_resolved)
        };
        let built = render_workout(
            &group,
            detected.layout,
            weight_unit,
            distance_unit,
            &opts.timezone,
            &resolved,
            end_resolved.as_ref(),
        )?;
        let digest = sha256_hex(built.markdown.as_bytes());
        let norm = assemble(
            &built.markdown,
            detected.layout,
            group.occurrence,
            resolved.warning.clone(),
            &built.exercises,
            digest,
        )?;
        workouts.push(Built {
            norm,
            markdown: built.markdown,
        });
    }
    if !assisted.is_empty() {
        warnings.push(ImportWarning::AssistedWeightMeaningUnconfirmed {
            exercises: assisted,
        });
    }
    let source_sha256 = sha256_hex(bytes);
    let batch_id = format!("{}-{}", source_name(detected.layout), &source_sha256[..12]);
    Ok(Outcome {
        detected,
        warnings,
        source_sha256,
        batch_id,
        workouts,
    })
}

pub(crate) fn identify(table: &Table) -> Result<Detected, ImportError> {
    let header: Vec<String> = table.records[0]
        .cells
        .iter()
        .map(|cell| cell.value.trim().to_string())
        .collect();
    let layout = match_header(&header, table.delimiter)?;
    Ok(Detected {
        layout,
        delimiter: table.delimiter,
        bom: table.bom,
        header,
    })
}

fn match_header(header: &[String], delimiter: u8) -> Result<Layout, ImportError> {
    let same = |expected: &[&str]| -> bool {
        header.len() == expected.len() && header.iter().zip(expected).all(|(got, want)| got == want)
    };
    if delimiter == b',' && same(STRONG_B) {
        return Ok(Layout::StrongB);
    }
    if delimiter == b';' && same(STRONG_C) {
        return Ok(Layout::StrongC);
    }
    if delimiter == b',' && same(STRONG_D) {
        return Ok(Layout::StrongD);
    }
    if same(STRONG_A_12) || same(STRONG_A_14) {
        return Err(ImportError::UnsupportedLayout {
            layout: "strong-a",
            reason: "Strong exports with Weight Unit and Distance Unit columns are a known gap and are rejected",
        });
    }
    if let Some(layout) = hevy_layout(header, delimiter) {
        return Ok(layout);
    }
    let delimiter_char = delimiter as char;
    Err(ImportError::UnknownLayout {
        header: header.join(&delimiter_char.to_string()),
        delimiter: delimiter_char,
    })
}

fn hevy_layout(header: &[String], delimiter: u8) -> Option<Layout> {
    if delimiter != b',' || header.len() != 14 {
        return None;
    }
    const PREFIX: [&str; 9] = [
        "title",
        "start_time",
        "end_time",
        "description",
        "exercise_title",
        "superset_id",
        "exercise_notes",
        "set_index",
        "set_type",
    ];
    if header.iter().zip(PREFIX).any(|(got, want)| got != want) {
        return None;
    }
    if header[10] != "reps" || header[12] != "duration_seconds" || header[13] != "rpe" {
        return None;
    }
    let weight = match header[9].as_str() {
        "weight_kg" => WeightUnit::Kg,
        "weight_lbs" => WeightUnit::Lbs,
        _ => return None,
    };
    let distance = match header[11].as_str() {
        "distance_km" => DistUnit::Km,
        "distance_miles" => DistUnit::Mi,
        _ => return None,
    };
    Some(Layout::Hevy { weight, distance })
}

fn units_for(layout: Layout, opts: &ImportOptions) -> Result<(WeightUnit, DistUnit), ImportError> {
    match layout {
        Layout::StrongB | Layout::StrongD => {
            let weight = opts
                .weight_unit
                .ok_or(ImportError::WeightUnitRequired { layout })?;
            let distance = opts
                .distance_unit
                .ok_or(ImportError::DistanceUnitRequired { layout })?;
            Ok((weight, distance))
        }
        Layout::StrongC => {
            if opts.weight_unit.is_some() {
                return Err(ImportError::WeightUnitUnexpected { layout });
            }
            if opts.distance_unit.is_some() {
                return Err(ImportError::DistanceUnitUnexpected { layout });
            }
            Ok((WeightUnit::Kg, DistUnit::M))
        }
        Layout::Hevy { weight, distance } => {
            if opts.weight_unit.is_some() {
                return Err(ImportError::WeightUnitUnexpected { layout });
            }
            if opts.distance_unit.is_some() {
                return Err(ImportError::DistanceUnitUnexpected { layout });
            }
            Ok((weight, distance))
        }
    }
}

struct Cols {
    date: usize,
    workout_duration: Option<usize>,
    exercise: usize,
    set_order: usize,
    set_type: Option<usize>,
    weight: usize,
    reps: usize,
    distance: usize,
    seconds: usize,
    rpe: usize,
    workout_number: Option<usize>,
    end_time: Option<usize>,
    superset: Option<usize>,
    names: Vec<String>,
}

fn columns(header: &[String]) -> Cols {
    let names = header.to_vec();
    let index = |name: &str| names.iter().position(|candidate| candidate == name);
    Cols {
        date: index("Date").or_else(|| index("start_time")).unwrap_or(0),
        workout_duration: index("Duration").or_else(|| index("Duration (sec)")),
        exercise: index("Exercise Name")
            .or_else(|| index("exercise_title"))
            .unwrap_or(0),
        set_order: index("Set Order")
            .or_else(|| index("set_index"))
            .unwrap_or(0),
        set_type: index("set_type"),
        weight: index("Weight")
            .or_else(|| index("Weight (kg)"))
            .or_else(|| index("weight_kg"))
            .or_else(|| index("weight_lbs"))
            .unwrap_or(0),
        reps: index("Reps").or_else(|| index("reps")).unwrap_or(0),
        distance: index("Distance")
            .or_else(|| index("Distance (meters)"))
            .or_else(|| index("distance_km"))
            .or_else(|| index("distance_miles"))
            .unwrap_or(0),
        seconds: index("Seconds")
            .or_else(|| index("duration_seconds"))
            .unwrap_or(0),
        rpe: index("RPE").or_else(|| index("rpe")).unwrap_or(0),
        workout_number: index("Workout #"),
        end_time: index("end_time"),
        superset: index("superset_id"),
        names,
    }
}

fn source_name(layout: Layout) -> &'static str {
    match layout {
        Layout::Hevy { .. } => "hevy",
        _ => "strong",
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OrderKind {
    Working(u32),
    Warmup,
    Drop,
    Failure,
    Rest,
    Note,
}

struct SrcRow {
    line: usize,
    cells: Vec<RawCell>,
    exercise: String,
    order: OrderKind,
    set_order: String,
    nums: Nums,
    /// `YYYY-MM-DD HH:MM:SS`, with `:00` seconds for Hevy.
    local_wall: String,
    end_local: String,
    hevy_index: Option<u32>,
}

struct Nums {
    weight: Option<f64>,
    reps: Option<u32>,
    distance: Option<f64>,
    seconds: Option<f64>,
    seconds_raw: String,
    rpe: Option<f64>,
}

fn validate_row(record: &Record, cols: &Cols, layout: Layout) -> Result<SrcRow, Vec<FieldFault>> {
    let mut faults = Vec::new();
    if record.cells.len() != cols.names.len() {
        faults.push(FieldFault {
            line: record.line,
            column: "column count".into(),
            reason: format!(
                "expected {} columns, found {}",
                cols.names.len(),
                record.cells.len()
            ),
        });
        return Err(faults);
    }
    let raw = |index: usize| record.cells[index].value.as_str();
    let fault = |column: &str, reason: String| FieldFault {
        line: record.line,
        column: column.to_string(),
        reason,
    };
    let hevy = matches!(layout, Layout::Hevy { .. });
    let local_wall = if hevy {
        match time::parse_hevy_wall(raw(cols.date)) {
            Some(civil) => Some(time::canonical_wall(civil)),
            None => {
                faults.push(fault(
                    "start_time",
                    format!(
                        "expected an English date like 9 Sep 2025, 06:46, found {}",
                        raw(cols.date)
                    ),
                ));
                None
            }
        }
    } else if time::parse_wall(raw(cols.date)).is_none() {
        faults.push(fault(
            "Date",
            format!("expected YYYY-MM-DD HH:MM:SS, found {}", raw(cols.date)),
        ));
        None
    } else {
        Some(raw(cols.date).to_string())
    };
    let end_local = if let Some(index) = cols.end_time {
        match time::parse_hevy_wall(raw(index)) {
            Some(civil) => Some(time::canonical_wall(civil)),
            None => {
                faults.push(fault(
                    "end_time",
                    format!(
                        "expected an English date like 9 Sep 2025, 06:46, found {}",
                        raw(index)
                    ),
                ));
                None
            }
        }
    } else {
        Some(String::new())
    };
    let (order, hevy_index) = if hevy {
        let index = match parse_u32_token(raw(cols.set_order)) {
            Some(index) => Some(index),
            None => {
                faults.push(fault(
                    "set_index",
                    format!(
                        "expected a non-negative integer, found {}",
                        raw(cols.set_order)
                    ),
                ));
                None
            }
        };
        let kind = cols.set_type.and_then(|slot| match raw(slot) {
            "normal" => Some(OrderKind::Working(index.unwrap_or(0))),
            "warmup" => Some(OrderKind::Warmup),
            "failure" => Some(OrderKind::Failure),
            "dropset" => Some(OrderKind::Drop),
            other => {
                faults.push(fault(
                    "set_type",
                    format!("expected normal, warmup, failure, or dropset, found {other}"),
                ));
                None
            }
        });
        (kind, index)
    } else {
        let order = match classify_order(raw(cols.set_order)) {
            Ok(order) => Some(order),
            Err(()) => {
                faults.push(fault(
                    "Set Order",
                    format!(
                        "expected a positive integer or W, D, F, Rest Timer, Note, found {}",
                        raw(cols.set_order)
                    ),
                ));
                None
            }
        };
        (order, None)
    };
    if let Some(index) = cols.superset {
        let value = raw(index);
        if !value.is_empty() && parse_u32_token(value).is_none() {
            faults.push(fault(
                "superset_id",
                format!("expected an empty cell or a non-negative integer, found {value}"),
            ));
        }
    }
    if let Some(index) = cols.workout_duration {
        let duration_raw = raw(index);
        if !duration_raw.is_empty() {
            let ok = match layout {
                Layout::StrongC => whole_u64(duration_raw).is_some(),
                _ => parse_human_duration(duration_raw).is_some(),
            };
            if !ok {
                faults.push(fault(
                    &cols.names[index],
                    format!("unrecognized duration {duration_raw}"),
                ));
            }
        }
    }
    if let Some(index) = cols.workout_number {
        let number = raw(index);
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            faults.push(fault(
                "Workout #",
                format!("expected digits, found {number}"),
            ));
        }
    }
    let weight = optional_number(
        raw(cols.weight),
        &cols.names[cols.weight],
        record.line,
        &mut faults,
    );
    let reps = optional_reps(raw(cols.reps), record.line, &mut faults);
    let distance = optional_number(
        raw(cols.distance),
        &cols.names[cols.distance],
        record.line,
        &mut faults,
    );
    let seconds = optional_number(
        raw(cols.seconds),
        &cols.names[cols.seconds],
        record.line,
        &mut faults,
    );
    let rpe = optional_number(
        raw(cols.rpe),
        &cols.names[cols.rpe],
        record.line,
        &mut faults,
    );
    if !faults.is_empty() {
        return Err(faults);
    }
    let cells = named_cells(&cols.names, &record.cells);
    Ok(SrcRow {
        line: record.line,
        cells,
        exercise: raw(cols.exercise).to_string(),
        order: order.expect("set order fault would have returned"),
        set_order: raw(cols.set_order).to_string(),
        nums: Nums {
            weight: weight.filter(|value| *value > 0.0),
            reps: reps.filter(|value| *value > 0),
            distance: distance.filter(|value| *value > 0.0),
            seconds: seconds.filter(|value| *value > 0.0),
            seconds_raw: raw(cols.seconds).to_string(),
            rpe,
        },
        local_wall: local_wall.expect("date fault would have returned"),
        end_local: end_local.expect("end time fault would have returned"),
        hevy_index,
    })
}

fn parse_u32_token(raw: &str) -> Option<u32> {
    if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

fn named_cells(names: &[String], cells: &[LexCell]) -> Vec<RawCell> {
    names
        .iter()
        .zip(cells)
        .map(|(column, cell)| RawCell {
            column: column.clone(),
            raw: cell.value.clone(),
            quoted: cell.quoted,
        })
        .collect()
}

fn classify_order(raw: &str) -> Result<OrderKind, ()> {
    match raw {
        "W" => Ok(OrderKind::Warmup),
        "D" => Ok(OrderKind::Drop),
        "F" => Ok(OrderKind::Failure),
        "Rest Timer" => Ok(OrderKind::Rest),
        "Note" => Ok(OrderKind::Note),
        _ => {
            if raw.is_empty() || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(());
            }
            let number: u32 = raw.parse().map_err(|_| ())?;
            if number == 0 {
                return Err(());
            }
            Ok(OrderKind::Working(number))
        }
    }
}

fn optional_number(
    raw: &str,
    column: &str,
    line: usize,
    faults: &mut Vec<FieldFault>,
) -> Option<f64> {
    if raw.is_empty() {
        return None;
    }
    match parse_decimal(raw) {
        Ok(value) => Some(value),
        Err(reason) => {
            faults.push(FieldFault {
                line,
                column: column.to_string(),
                reason,
            });
            None
        }
    }
}

fn optional_reps(raw: &str, line: usize, faults: &mut Vec<FieldFault>) -> Option<u32> {
    if raw.is_empty() {
        return None;
    }
    match parse_decimal(raw) {
        Ok(value) if is_whole(value) && value <= u32::MAX as f64 => {
            if value == 0.0 {
                None
            } else {
                Some(value as u32)
            }
        }
        Ok(_) => {
            faults.push(FieldFault {
                line,
                column: "Reps".into(),
                reason: format!("reps must be a whole number, found {raw}"),
            });
            None
        }
        Err(reason) => {
            faults.push(FieldFault {
                line,
                column: "Reps".into(),
                reason,
            });
            None
        }
    }
}

fn parse_decimal(raw: &str) -> Result<f64, String> {
    if raw.contains(',') {
        return Err(format!("comma decimals are rejected, found {raw}"));
    }
    let bytes = raw.as_bytes();
    if bytes.is_empty() || bytes[0] == b'.' || bytes[bytes.len() - 1] == b'.' {
        return Err(format!("expected a dot-decimal number, found {raw}"));
    }
    let mut dot = false;
    for byte in bytes {
        match byte {
            b'.' if !dot => dot = true,
            b'0'..=b'9' => {}
            _ => return Err(format!("expected a dot-decimal number, found {raw}")),
        }
    }
    let value: f64 = raw
        .parse()
        .map_err(|_| format!("expected a dot-decimal number, found {raw}"))?;
    if !value.is_finite() || value < 0.0 {
        return Err(format!("expected a non-negative number, found {raw}"));
    }
    Ok(value)
}

fn is_whole(value: f64) -> bool {
    value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= u64::MAX as f64
}

fn whole_u64(raw: &str) -> Option<u64> {
    let value = parse_decimal(raw).ok()?;
    if is_whole(value) {
        Some(value as u64)
    } else {
        None
    }
}

fn parse_human_duration(raw: &str) -> Option<u64> {
    if raw.is_empty() {
        return None;
    }
    let mut total = 0u64;
    let mut seen_h = false;
    let mut seen_m = false;
    let mut seen_s = false;
    for part in raw.split(' ') {
        if part.is_empty() {
            return None;
        }
        let unit = part.chars().last()?;
        let number = &part[..part.len() - unit.len_utf8()];
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let value: u64 = number.parse().ok()?;
        match unit {
            'h' if !seen_h && !seen_m && !seen_s => {
                seen_h = true;
                total += value.checked_mul(3600)?;
            }
            'm' if !seen_m && !seen_s => {
                seen_m = true;
                total += value.checked_mul(60)?;
            }
            's' if !seen_s => {
                seen_s = true;
                total += value;
            }
            _ => return None,
        }
    }
    if seen_h || seen_m || seen_s {
        Some(total)
    } else {
        None
    }
}

fn format_span(seconds: u64) -> String {
    if seconds.is_multiple_of(60) {
        format!("{}min", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}

struct WorkoutKey {
    date: String,
    name: String,
    number: Option<String>,
}

impl PartialEq for WorkoutKey {
    fn eq(&self, other: &Self) -> bool {
        self.date == other.date && self.name == other.name && self.number == other.number
    }
}
impl Eq for WorkoutKey {}
impl std::hash::Hash for WorkoutKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.date.hash(state);
        self.name.hash(state);
        self.number.hash(state);
    }
}

struct Group {
    key: WorkoutKey,
    occurrence: u32,
    rows: Vec<SrcRow>,
    notes_differ: bool,
    duration_differs: bool,
    local_wall: String,
    end_local: String,
}

fn group_workouts(rows: &[SrcRow], cols: &Cols) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for row in rows {
        let name = if cols.end_time.is_some() {
            cell(&row.cells, "title").to_string()
        } else {
            cell(&row.cells, "Workout Name").to_string()
        };
        let number = if cols.end_time.is_some() {
            Some(cell(&row.cells, "end_time").to_string())
        } else {
            cols.workout_number
                .map(|_| cell(&row.cells, "Workout #").to_string())
        };
        let key = WorkoutKey {
            date: if cols.end_time.is_some() {
                cell(&row.cells, "start_time").to_string()
            } else {
                cell(&row.cells, "Date").to_string()
            },
            name,
            number,
        };
        let same = groups.last().is_some_and(|group| group.key == key);
        if same {
            groups.last_mut().unwrap().rows.push(clone_row(row));
        } else {
            groups.push(Group {
                key,
                occurrence: 1,
                rows: vec![clone_row(row)],
                notes_differ: false,
                duration_differs: false,
                local_wall: row.local_wall.clone(),
                end_local: row.end_local.clone(),
            });
        }
    }
    let mut seen: HashMap<WorkoutKey, u32> = HashMap::new();
    for group in &mut groups {
        let count = seen
            .entry(WorkoutKey {
                date: group.key.date.clone(),
                name: group.key.name.clone(),
                number: group.key.number.clone(),
            })
            .or_insert(0);
        *count += 1;
        group.occurrence = *count;
        let notes_column = if group.rows[0].hevy_index.is_some() {
            "description"
        } else {
            "Workout Notes"
        };
        let notes: HashSet<&str> = group
            .rows
            .iter()
            .map(|row| cell(&row.cells, notes_column))
            .collect();
        group.notes_differ = notes.len() > 1;
        let durations: HashSet<&str> = group
            .rows
            .iter()
            .map(|row| {
                row.cells
                    .iter()
                    .find(|cell| cell.column == "Duration" || cell.column == "Duration (sec)")
                    .map(|cell| cell.raw.as_str())
                    .unwrap_or("")
            })
            .collect();
        group.duration_differs = durations.len() > 1;
    }
    groups
}

fn clone_row(row: &SrcRow) -> SrcRow {
    SrcRow {
        line: row.line,
        cells: row.cells.clone(),
        exercise: row.exercise.clone(),
        order: row.order,
        set_order: row.set_order.clone(),
        nums: Nums {
            weight: row.nums.weight,
            reps: row.nums.reps,
            distance: row.nums.distance,
            seconds: row.nums.seconds,
            seconds_raw: row.nums.seconds_raw.clone(),
            rpe: row.nums.rpe,
        },
        local_wall: row.local_wall.clone(),
        end_local: row.end_local.clone(),
        hevy_index: row.hevy_index,
    }
}

fn cell<'a>(cells: &'a [RawCell], name: &str) -> &'a str {
    cells
        .iter()
        .find(|cell| cell.column == name)
        .map(|cell| cell.raw.as_str())
        .unwrap_or("")
}

fn remember_assisted(names: &mut Vec<String>, exercise: &str) {
    if exercise.contains("(Assisted)") && !names.iter().any(|name| name == exercise) {
        names.push(exercise.to_string());
    }
}

struct Rendered {
    markdown: String,
    exercises: Vec<ManifestExercise>,
}

fn render_workout(
    group: &Group,
    layout: Layout,
    weight_unit: WeightUnit,
    distance_unit: DistUnit,
    timezone: &str,
    resolved: &ResolvedTime,
    end_resolved: Option<&ResolvedTime>,
) -> Result<Rendered, ImportError> {
    let hevy = matches!(layout, Layout::Hevy { .. });
    let blocks = split_blocks(&group.rows, hevy);
    let mut hybrid_strength = false;
    let mut hybrid_distance = false;
    let mut exercises = Vec::new();
    let mut body = String::new();
    for (exercise_index, block) in blocks.iter().enumerate() {
        let heading = sanitize_heading(&block[0].exercise);
        let (note_lines, per_set) = if hevy {
            (hevy_exercise_note(block), false)
        } else {
            exercise_notes(block)
        };
        if exercise_index > 0 {
            body.push('\n');
        }
        body.push_str("## ");
        body.push_str(&heading);
        body.push('\n');
        for line in &note_lines {
            body.push_str("> ");
            body.push_str(line);
            body.push('\n');
        }
        let mut rows = Vec::new();
        let mut set_index = 0usize;
        for row in block {
            let kind = set_kind(row.order);
            let (role, written_kind, partial) = match row.order {
                OrderKind::Note => (RowRole::ExerciseNote, None, false),
                OrderKind::Rest => (RowRole::RestTimer, None, false),
                _ => match write_set(row, weight_unit, distance_unit, per_set) {
                    Written::Empty => (RowRole::EmptySet, None, false),
                    Written::Unwritten => (RowRole::Unwritten, kind, false),
                    Written::Line {
                        text,
                        partial,
                        strength,
                        distance,
                    } => {
                        body.push_str("- ");
                        body.push_str(&text);
                        body.push('\n');
                        hybrid_strength |= strength;
                        hybrid_distance |= distance;
                        let role = if partial {
                            RowRole::MdPartial
                        } else {
                            RowRole::Set
                        };
                        (role, kind, partial)
                    }
                },
            };
            let this_set = if matches!(role, RowRole::Set | RowRole::MdPartial) {
                let index = set_index;
                set_index += 1;
                Some(index)
            } else {
                None
            };
            rows.push(ManifestRow {
                line: row.line,
                role,
                set_kind: written_kind,
                set_order: Some(row.set_order.clone()),
                md_partial: partial,
                exercise_index,
                set_index: this_set,
                superset_id: superset_id(&row.cells),
                cells: row.cells.clone(),
            });
        }
        exercises.push(ManifestExercise { rows });
    }
    let notes_column = if hevy { "description" } else { "Workout Notes" };
    let workout_notes_raw = group
        .rows
        .first()
        .map(|row| cell(&row.cells, notes_column))
        .unwrap_or("");
    let note_lines = note_lines(workout_notes_raw);
    let duration_raw = group
        .rows
        .first()
        .and_then(|row| {
            row.cells
                .iter()
                .find(|cell| cell.column == "Duration" || cell.column == "Duration (sec)")
                .map(|cell| cell.raw.as_str())
        })
        .unwrap_or("");
    let duration_md = if let Some(end_resolved) = end_resolved {
        let start: jiff::Timestamp =
            resolved
                .started_at
                .parse()
                .map_err(|err| ImportError::Inconsistent {
                    message: format!("started_at is not an instant: {err}"),
                })?;
        let end: jiff::Timestamp =
            end_resolved
                .started_at
                .parse()
                .map_err(|err| ImportError::Inconsistent {
                    message: format!("ended_at is not an instant: {err}"),
                })?;
        let seconds = end.as_second() - start.as_second();
        if seconds < 0 {
            return Err(ImportError::Inconsistent {
                message: "end_time is before start_time".into(),
            });
        }
        Some(format_span(seconds as u64))
    } else {
        match layout {
            Layout::StrongC => whole_u64(duration_raw).map(format_span),
            _ => parse_human_duration(duration_raw).map(format_span),
        }
    };
    let title = sanitize_heading(&group.key.name);
    let title_date = &group.local_wall[..10];
    let mut markdown = String::new();
    if title.is_empty() {
        markdown.push_str(&format!("# {title_date}\n"));
    } else {
        markdown.push_str(&format!("# {title_date} {title}\n"));
    }
    markdown.push('\n');
    markdown.push_str(&format!("started_at: {}\n", resolved.started_at));
    markdown.push_str(&format!("timezone: {timezone}\n"));
    if let Some(end_resolved) = end_resolved {
        markdown.push_str(&format!("ended_at: {}\n", end_resolved.started_at));
    }
    if let Some(duration) = &duration_md {
        markdown.push_str(&format!("duration: {duration}\n"));
    }
    markdown.push_str(&format!("source: {}\n", source_name(layout)));
    let id = import_id(
        source_name(layout),
        &group.key.date,
        &group.key.name,
        group.occurrence,
    );
    markdown.push_str(&format!("import_id: {id}\n"));
    markdown.push_str("status: finished\n");
    if hybrid_strength && hybrid_distance {
        markdown.push_str("type: hybrid\n");
    }
    markdown.push('\n');
    for line in &note_lines {
        markdown.push_str("> ");
        markdown.push_str(line);
        markdown.push('\n');
    }
    if !note_lines.is_empty() {
        markdown.push('\n');
    }
    markdown.push_str(&body);
    Ok(Rendered {
        markdown,
        exercises,
    })
}

fn hevy_exercise_note(block: &[SrcRow]) -> Vec<String> {
    let mut lines = Vec::new();
    let text = block
        .iter()
        .map(|row| cell(&row.cells, "exercise_notes"))
        .find(|text| !text.is_empty())
        .unwrap_or("");
    push_note_lines(&mut lines, text);
    lines
}

fn split_blocks(rows: &[SrcRow], hevy: bool) -> Vec<Vec<SrcRow>> {
    let mut blocks: Vec<Vec<SrcRow>> = Vec::new();
    let mut current: Vec<SrcRow> = Vec::new();
    let mut current_name: Option<String> = None;
    let mut last_number: Option<u32> = None;
    for row in rows {
        let name_changed = current_name.as_ref() != Some(&row.exercise);
        let split = if hevy {
            let index = row.hevy_index.unwrap_or(0);
            name_changed || last_number.is_some_and(|previous| index <= previous)
        } else {
            let restarted = matches!(row.order, OrderKind::Working(1))
                && last_number.is_some_and(|number| number >= 1)
                && !name_changed;
            let warmup_after =
                matches!(row.order, OrderKind::Warmup) && last_number.is_some() && !name_changed;
            name_changed || restarted || warmup_after
        };
        if current_name.is_some() && split {
            blocks.push(std::mem::take(&mut current));
            last_number = None;
        }
        current_name = Some(row.exercise.clone());
        if hevy {
            last_number = row.hevy_index;
        } else if let OrderKind::Working(number) = row.order {
            last_number = Some(number);
        }
        current.push(clone_row(row));
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    blocks
}

fn exercise_notes(block: &[SrcRow]) -> (Vec<String>, bool) {
    let mut lines = Vec::new();
    let note_rows: Vec<&SrcRow> = block
        .iter()
        .filter(|row| matches!(row.order, OrderKind::Note))
        .collect();
    if !note_rows.is_empty() {
        for row in note_rows {
            push_note_lines(&mut lines, cell(&row.cells, "Notes"));
        }
        return (lines, false);
    }
    if let Some(text) = uniform_note(block) {
        push_note_lines(&mut lines, &text);
        return (lines, false);
    }
    (lines, true)
}

fn uniform_note(block: &[SrcRow]) -> Option<String> {
    let texts: Vec<&str> = block.iter().map(|row| cell(&row.cells, "Notes")).collect();
    if texts.is_empty() || texts.iter().any(|text| text.is_empty()) {
        return None;
    }
    if texts.windows(2).all(|pair| pair[0] == pair[1]) {
        Some(texts[0].to_string())
    } else {
        None
    }
}

fn push_note_lines(out: &mut Vec<String>, raw: &str) {
    for line in raw.split('\n') {
        let line = line.trim_end_matches('\r').trim();
        if !line.is_empty() {
            out.push(line.to_string());
        }
    }
}

fn note_lines(raw: &str) -> Vec<String> {
    let mut lines = Vec::new();
    push_note_lines(&mut lines, raw);
    lines
}

fn set_kind(order: OrderKind) -> Option<SetKind> {
    match order {
        OrderKind::Working(_) => Some(SetKind::Working),
        OrderKind::Warmup => Some(SetKind::Warmup),
        OrderKind::Drop => Some(SetKind::Drop),
        OrderKind::Failure => Some(SetKind::Failure),
        OrderKind::Rest | OrderKind::Note => None,
    }
}

enum Written {
    Line {
        text: String,
        partial: bool,
        strength: bool,
        distance: bool,
    },
    Empty,
    Unwritten,
}

fn write_set(
    row: &SrcRow,
    weight_unit: WeightUnit,
    distance_unit: DistUnit,
    per_set_notes: bool,
) -> Written {
    let nums = &row.nums;
    if nums.weight.is_none()
        && nums.reps.is_none()
        && nums.distance.is_none()
        && nums.seconds.is_none()
    {
        return Written::Empty;
    }
    let note = if per_set_notes {
        quotable_note(cell(&row.cells, "Notes"))
    } else {
        None
    };
    let warmup = matches!(row.order, OrderKind::Warmup);
    let annotate = |body: String, partial: bool, strength: bool, distance: bool| Written::Line {
        text: annotate_line(&body, nums.rpe, warmup, note.as_deref()),
        partial,
        strength,
        distance,
    };
    if let (Some(weight), Some(reps)) = (nums.weight, nums.reps) {
        let body = format!("{weight}{} × {reps}", weight_unit.suffix());
        return annotate(
            body,
            nums.distance.is_some() || nums.seconds.is_some(),
            true,
            false,
        );
    }
    if let Some(reps) = nums.reps {
        return annotate(
            format!("BW × {reps}"),
            nums.distance.is_some() || nums.seconds.is_some(),
            true,
            false,
        );
    }
    if let (Some(distance), Some(seconds)) = (nums.distance, nums.seconds)
        && is_whole(seconds)
    {
        let mut body = format!(
            "{distance}{} × {}",
            distance_unit.suffix(),
            clock(seconds as u64)
        );
        if let Some(weight) = nums.weight {
            body.push_str(&format!(" @{weight}{}", weight_unit.suffix()));
        }
        return annotate(body, false, false, true);
    }
    if let Some(distance) = nums.distance {
        return annotate(
            format!("{distance}{}", distance_unit.suffix()),
            nums.weight.is_some() || nums.seconds.is_some(),
            false,
            true,
        );
    }
    if let Some(seconds) = nums.seconds {
        let body = if is_whole(seconds) {
            format!("{}s", seconds as u64)
        } else {
            format!("Duration: {}s", nums.seconds_raw)
        };
        return annotate(body, nums.weight.is_some(), false, false);
    }
    Written::Unwritten
}

fn annotate_line(body: &str, rpe: Option<f64>, warmup: bool, note: Option<&str>) -> String {
    let mut line = body.to_string();
    if let Some(rpe) = rpe {
        line.push_str(" @RPE");
        line.push_str(&rpe.to_string());
    }
    if warmup {
        line.push_str(" *warmup*");
    }
    if let Some(note) = note {
        line.push_str(" \"");
        line.push_str(note);
        line.push('"');
    }
    line
}

fn quotable_note(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.contains('"') || raw.contains('\n') || raw.contains('\r') {
        None
    } else {
        Some(raw.to_string())
    }
}

fn clock(total: u64) -> String {
    if total >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            total / 3600,
            (total % 3600) / 60,
            total % 60
        )
    } else {
        format!("{}:{:02}", total / 60, total % 60)
    }
}

fn sanitize_heading(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Same numbering strip as `syntax-workout-markdown`'s exercise headings.
fn strip_numbering(name: &str) -> &str {
    let bytes = name.as_bytes();
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == 0 || index >= bytes.len() {
        return name;
    }
    if !matches!(bytes[index], b'.' | b')' | b'-') {
        return name;
    }
    index += 1;
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    &name[index..]
}

thread_local! {
    static FORCE_UNCOVERED: Cell<bool> = const { Cell::new(false) };
}

fn document_covers(doc: &MarkdownDocument) -> bool {
    let covered = doc.covers_source();
    #[cfg(test)]
    if FORCE_UNCOVERED.with(|flag| flag.get()) {
        return false;
    }
    covered
}

pub(crate) fn assemble(
    markdown: &str,
    layout: Layout,
    occurrence: u32,
    tz_warning: Option<TzWarning>,
    exercises: &[ManifestExercise],
    md_sha256: String,
) -> Result<NormWorkout, ImportError> {
    let doc = MarkdownDocument::parse(markdown);
    if !document_covers(&doc) {
        return Err(ImportError::NotEditable {
            diagnostics: "document does not cover its source".into(),
        });
    }
    if let Editability::ReadOnly { diagnostics } = doc.editability() {
        let text = diagnostics
            .iter()
            .map(|item| format!("line {}: {}", item.line, item.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(ImportError::NotEditable { diagnostics: text });
    }
    let (workout_notes_md, exercise_notes) = blockquotes(markdown)?;
    let mut flat = workout_notes_md.clone();
    for notes in &exercise_notes {
        flat.extend(notes.clone());
    }
    if flat != doc.notes() {
        return Err(ImportError::Inconsistent {
            message: "blockquote scan does not match MarkdownDocument::notes".into(),
        });
    }
    let mut meta = std::collections::BTreeMap::new();
    for entry in doc.metadata() {
        if meta.insert(entry.key, entry.value).is_some() {
            return Err(ImportError::Inconsistent {
                message: "duplicate metadata key".into(),
            });
        }
    }
    let require = |key: &str| -> Result<String, ImportError> {
        meta.get(key)
            .cloned()
            .ok_or_else(|| ImportError::Inconsistent {
                message: format!("missing metadata {key}"),
            })
    };
    let started_at = require("started_at")?;
    let timezone = require("timezone")?;
    let source = require("source")?;
    let import_id_md = require("import_id")?;
    let status = require("status")?;
    let hevy = matches!(layout, Layout::Hevy { .. });
    let expected_source = source_name(layout);
    if source != expected_source {
        return Err(ImportError::Inconsistent {
            message: format!("source is {source}"),
        });
    }
    if status != "finished" {
        return Err(ImportError::Inconsistent {
            message: format!("status is {status}"),
        });
    }
    let duration_md = meta.get("duration").cloned();
    let ended_at = meta.get("ended_at").cloned();
    if hevy && ended_at.is_none() {
        return Err(ImportError::Inconsistent {
            message: "missing metadata ended_at".into(),
        });
    }
    if !hevy && ended_at.is_some() {
        return Err(ImportError::Inconsistent {
            message: "unexpected metadata ended_at".into(),
        });
    }
    let hybrid = match meta.get("type").map(String::as_str) {
        None => false,
        Some("hybrid") => true,
        Some(other) => {
            return Err(ImportError::Inconsistent {
                message: format!("unexpected type {other}"),
            });
        }
    };
    for key in meta.keys() {
        if !matches!(
            key.as_str(),
            "started_at"
                | "ended_at"
                | "timezone"
                | "duration"
                | "source"
                | "import_id"
                | "status"
                | "type"
        ) {
            return Err(ImportError::Inconsistent {
                message: format!("unexpected metadata {key}"),
            });
        }
    }
    let heading = doc.heading().ok_or_else(|| ImportError::Inconsistent {
        message: "missing workout heading".into(),
    })?;
    let title_date = heading.date.ok_or_else(|| ImportError::Inconsistent {
        message: "heading has no date".into(),
    })?;
    let first_cells = exercises
        .first()
        .and_then(|exercise| exercise.rows.first())
        .map(|row| &row.cells)
        .ok_or_else(|| ImportError::Inconsistent {
            message: "workout has no rows".into(),
        })?;
    let raw_started_at = if hevy {
        cell(first_cells, "start_time").to_string()
    } else {
        cell(first_cells, "Date").to_string()
    };
    let workout_name = if hevy {
        cell(first_cells, "title").to_string()
    } else {
        cell(first_cells, "Workout Name").to_string()
    };
    let workout_number = first_cells
        .iter()
        .find(|cell| cell.column == "Workout #")
        .map(|cell| cell.raw.clone());
    let raw_duration = first_cells
        .iter()
        .find(|cell| cell.column == "Duration" || cell.column == "Duration (sec)")
        .map(|cell| cell.raw.clone())
        .unwrap_or_default();
    let workout_notes_raw = if hevy {
        cell(first_cells, "description").to_string()
    } else {
        cell(first_cells, "Workout Notes").to_string()
    };
    let local_wall = if hevy {
        time::canonical_wall(time::parse_hevy_wall(&raw_started_at).ok_or_else(|| {
            ImportError::Inconsistent {
                message: format!("start_time {raw_started_at} is not a Hevy date"),
            }
        })?)
    } else {
        raw_started_at.clone()
    };
    if title_date != local_wall[..10] {
        return Err(ImportError::Inconsistent {
            message: format!("title date {title_date} does not match {local_wall}"),
        });
    }
    if heading.title != sanitize_heading(&workout_name) {
        return Err(ImportError::Inconsistent {
            message: "title does not match the sanitized workout name".into(),
        });
    }
    let zone = time::require_timezone(&timezone)?;
    let resolved = time::resolve(&local_wall, &zone)?;
    if resolved.started_at != started_at {
        return Err(ImportError::Inconsistent {
            message: format!(
                "started_at {started_at} does not match {}",
                resolved.started_at
            ),
        });
    }
    if resolved.warning != tz_warning {
        return Err(ImportError::Inconsistent {
            message: "timezone warning does not match the resolved instant".into(),
        });
    }
    let expected_id = import_id(expected_source, &raw_started_at, &workout_name, occurrence);
    if import_id_md != expected_id {
        return Err(ImportError::Inconsistent {
            message: format!("import_id {import_id_md} does not match {expected_id}"),
        });
    }
    let expected_duration = if hevy {
        let end_raw = cell(first_cells, "end_time");
        let end_local = time::canonical_wall(time::parse_hevy_wall(end_raw).ok_or_else(|| {
            ImportError::Inconsistent {
                message: format!("end_time {end_raw} is not a Hevy date"),
            }
        })?);
        let end_resolved = time::resolve(&end_local, &zone)?;
        if ended_at.as_deref() != Some(end_resolved.started_at.as_str()) {
            return Err(ImportError::Inconsistent {
                message: "ended_at does not match end_time".into(),
            });
        }
        let start_instant: jiff::Timestamp =
            resolved
                .started_at
                .parse()
                .map_err(|err| ImportError::Inconsistent {
                    message: format!("started_at is not an instant: {err}"),
                })?;
        let end_instant: jiff::Timestamp =
            end_resolved
                .started_at
                .parse()
                .map_err(|err| ImportError::Inconsistent {
                    message: format!("ended_at is not an instant: {err}"),
                })?;
        let seconds = end_instant.as_second() - start_instant.as_second();
        if seconds < 0 {
            return Err(ImportError::Inconsistent {
                message: "end_time is before start_time".into(),
            });
        }
        Some(format_span(seconds as u64))
    } else {
        match layout {
            Layout::StrongC => whole_u64(&raw_duration).map(format_span),
            _ => parse_human_duration(&raw_duration).map(format_span),
        }
    };
    if duration_md != expected_duration {
        return Err(ImportError::Inconsistent {
            message: format!("duration {duration_md:?} does not match {expected_duration:?}"),
        });
    }
    if note_lines(&workout_notes_raw) != workout_notes_md {
        return Err(ImportError::Inconsistent {
            message: "workout notes do not match the manifest text".into(),
        });
    }
    let parsed = doc.exercises();
    if parsed.len() != exercises.len() || exercise_notes.len() != exercises.len() {
        return Err(ImportError::Inconsistent {
            message: format!(
                "markdown has {} exercises, manifest has {}",
                parsed.len(),
                exercises.len()
            ),
        });
    }
    let mut norm_exercises = Vec::new();
    let mut saw_strength = false;
    let mut saw_distance = false;
    for (index, (spec, parsed_exercise)) in exercises.iter().zip(parsed.iter()).enumerate() {
        let name_column = if hevy {
            "exercise_title"
        } else {
            "Exercise Name"
        };
        let name_original = spec
            .rows
            .first()
            .map(|row| cell(&row.cells, name_column).to_string())
            .unwrap_or_default();
        if parsed_exercise.raw_heading != sanitize_heading(&name_original) {
            return Err(ImportError::Inconsistent {
                message: format!(
                    "exercise heading {} does not match {}",
                    parsed_exercise.raw_heading, name_original
                ),
            });
        }
        if parsed_exercise.name != strip_numbering(&parsed_exercise.raw_heading) {
            return Err(ImportError::Inconsistent {
                message: "exercise view does not match the numbering strip".into(),
            });
        }
        let mut set_cursor = 0usize;
        let mut rows = Vec::new();
        for spec_row in &spec.rows {
            if spec_row.exercise_index != index {
                return Err(ImportError::Inconsistent {
                    message: "exercise_index does not match the manifest nesting".into(),
                });
            }
            match spec_row.role {
                RowRole::Set | RowRole::MdPartial => {
                    let md_set = parsed_exercise.sets.get(set_cursor).ok_or_else(|| {
                        ImportError::Inconsistent {
                            message: "manifest has more sets than the markdown".into(),
                        }
                    })?;
                    if spec_row.set_index != Some(set_cursor) {
                        return Err(ImportError::Inconsistent {
                            message: "set_index is not the markdown set order".into(),
                        });
                    }
                    let kind = spec_row.set_kind.ok_or_else(|| ImportError::Inconsistent {
                        message: "set row is missing a set kind".into(),
                    })?;
                    if (spec_row.role == RowRole::MdPartial) != spec_row.md_partial {
                        return Err(ImportError::Inconsistent {
                            message: "md_partial flag does not match the row role".into(),
                        });
                    }
                    match &md_set.parsed.body {
                        SetBody::Load { .. } => saw_strength = true,
                        SetBody::Distance { .. } | SetBody::Cardio { .. } => saw_distance = true,
                        _ => {}
                    }
                    rows.push(NormRow::Set(NormSet {
                        raw_line: md_set.raw.clone(),
                        parsed: md_set.parsed.clone(),
                        kind,
                        md_partial: spec_row.md_partial,
                        source_line: spec_row.line,
                        set_order: spec_row.set_order.clone().unwrap_or_default(),
                        cells: spec_row.cells.clone(),
                    }));
                    set_cursor += 1;
                }
                RowRole::EmptySet => rows.push(NormRow::EmptySet {
                    source_line: spec_row.line,
                    set_order: spec_row.set_order.clone().unwrap_or_default(),
                    cells: spec_row.cells.clone(),
                }),
                RowRole::RestTimer => rows.push(NormRow::RestTimer {
                    source_line: spec_row.line,
                    seconds_raw: cell(&spec_row.cells, "Seconds").to_string(),
                    cells: spec_row.cells.clone(),
                }),
                RowRole::ExerciseNote => rows.push(NormRow::ExerciseNote {
                    source_line: spec_row.line,
                    text: cell(&spec_row.cells, "Notes").to_string(),
                    cells: spec_row.cells.clone(),
                }),
                RowRole::Unwritten => rows.push(NormRow::Unwritten {
                    source_line: spec_row.line,
                    set_order: spec_row.set_order.clone().unwrap_or_default(),
                    cells: spec_row.cells.clone(),
                }),
            }
        }
        if set_cursor != parsed_exercise.sets.len() {
            return Err(ImportError::Inconsistent {
                message: "markdown has a set the manifest did not record".into(),
            });
        }
        norm_exercises.push(NormExercise {
            name_original,
            name_heading: parsed_exercise.raw_heading.clone(),
            name_view: parsed_exercise.name.clone(),
            notes_md: exercise_notes[index].clone(),
            rows,
        });
    }
    if hybrid != (saw_strength && saw_distance) {
        return Err(ImportError::Inconsistent {
            message: "type: hybrid does not match the sets".into(),
        });
    }
    let duration_minutes_floor = duration_md.as_deref().map(floor_minutes).transpose()?;
    Ok(NormWorkout {
        import_id: import_id_md,
        occurrence,
        layout,
        raw_started_at,
        local_wall,
        started_at,
        ended_at,
        utc: resolved.utc,
        timezone,
        tz_warning,
        workout_name,
        title_date,
        title: heading.title,
        workout_number,
        raw_duration,
        duration_md,
        duration_minutes_floor,
        status,
        hybrid,
        workout_notes_raw,
        workout_notes_md,
        exercises: norm_exercises,
        md_sha256,
    })
}

fn floor_minutes(duration_md: &str) -> Result<u64, ImportError> {
    if let Some(minutes) = duration_md.strip_suffix("min") {
        return minutes.parse().map_err(|_| ImportError::Inconsistent {
            message: format!("bad duration {duration_md}"),
        });
    }
    if let Some(seconds) = duration_md.strip_suffix('s') {
        let seconds: u64 = seconds.parse().map_err(|_| ImportError::Inconsistent {
            message: format!("bad duration {duration_md}"),
        })?;
        return Ok(seconds / 60);
    }
    Err(ImportError::Inconsistent {
        message: format!("bad duration {duration_md}"),
    })
}

fn blockquotes(source: &str) -> Result<(Vec<String>, Vec<Vec<String>>), ImportError> {
    let mut workout = Vec::new();
    let mut exercises: Vec<Vec<String>> = Vec::new();
    let mut current: Option<usize> = None;
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("## ") {
            if rest.is_empty() {
                return Err(ImportError::NotEditable {
                    diagnostics: "empty exercise heading".into(),
                });
            }
            exercises.push(Vec::new());
            current = Some(exercises.len() - 1);
            continue;
        }
        if let Some(text) = trimmed.strip_prefix("> ") {
            let text = text.trim();
            if text.is_empty() {
                return Err(ImportError::NotEditable {
                    diagnostics: "empty blockquote".into(),
                });
            }
            if let Some(index) = current {
                exercises[index].push(text.to_string());
            } else {
                workout.push(text.to_string());
            }
        }
    }
    Ok((workout, exercises))
}

fn superset_id(cells: &[RawCell]) -> Option<u32> {
    let raw = cell(cells, "superset_id");
    if raw.is_empty() {
        None
    } else {
        raw.parse().ok()
    }
}

pub(crate) fn manifest_exercises(workout: &NormWorkout) -> Vec<ManifestExercise> {
    workout
        .exercises
        .iter()
        .enumerate()
        .map(|(exercise_index, exercise)| {
            let mut set_index = 0usize;
            let rows = exercise
                .rows
                .iter()
                .map(|row| {
                    let role = row.role();
                    let assigned = if matches!(role, RowRole::Set | RowRole::MdPartial) {
                        let index = set_index;
                        set_index += 1;
                        Some(index)
                    } else {
                        None
                    };
                    let (set_kind, set_order, md_partial, line, cells) = match row {
                        NormRow::Set(set) => (
                            Some(set.kind),
                            Some(set.set_order.clone()),
                            set.md_partial,
                            set.source_line,
                            set.cells.clone(),
                        ),
                        NormRow::EmptySet {
                            source_line,
                            set_order,
                            cells,
                        }
                        | NormRow::Unwritten {
                            source_line,
                            set_order,
                            cells,
                        } => (
                            None,
                            Some(set_order.clone()),
                            false,
                            *source_line,
                            cells.clone(),
                        ),
                        NormRow::RestTimer {
                            source_line, cells, ..
                        }
                        | NormRow::ExerciseNote {
                            source_line, cells, ..
                        } => (
                            None,
                            cells
                                .iter()
                                .find(|cell| cell.column == "Set Order")
                                .map(|cell| cell.raw.clone()),
                            false,
                            *source_line,
                            cells.clone(),
                        ),
                    };
                    ManifestRow {
                        line,
                        role,
                        set_kind,
                        set_order,
                        md_partial,
                        exercise_index,
                        set_index: assigned,
                        superset_id: superset_id(&cells),
                        cells,
                    }
                })
                .collect();
            ManifestExercise { rows }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::FORCE_UNCOVERED;
    use crate::ImportError;
    use crate::model::{DistUnit, ImportOptions, VaultIndex, WeightUnit};
    use crate::plan;

    #[test]
    fn uncovered_source_is_rejected_by_assemble() {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                FORCE_UNCOVERED.with(|flag| flag.set(false));
            }
        }
        let _reset = Reset;
        FORCE_UNCOVERED.with(|flag| flag.set(true));
        let csv = b"Date,Workout Name,Duration,Exercise Name,Set Order,Weight,Reps,Distance,Seconds,Notes,Workout Notes,RPE\n\
            2024-01-08 06:45:00,Morning,45m,Squat,1,100,5,0,0,,,\n";
        let err = plan(
            csv,
            &ImportOptions::new("UTC")
                .weight_unit(WeightUnit::Kg)
                .distance_unit(DistUnit::M),
            &VaultIndex::default(),
        )
        .unwrap_err();
        match err {
            ImportError::NotEditable { diagnostics } => {
                assert!(
                    diagnostics.contains("does not cover its source"),
                    "{diagnostics}"
                );
            }
            other => panic!("expected the covers_source gate, got {other}"),
        }
    }
}
