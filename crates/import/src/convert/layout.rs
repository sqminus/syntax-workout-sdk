//! Header recognition: Strong B/C/D and Hevy column sets, and unit resolution.

use crate::error::ImportError;
use crate::model::{Detected, DistUnit, ImportOptions, Layout, WeightUnit};
use crate::read::Table;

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

pub(super) fn units_for(
    layout: Layout,
    opts: &ImportOptions,
) -> Result<(WeightUnit, DistUnit), ImportError> {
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

pub(super) struct Cols {
    pub(super) date: usize,
    pub(super) workout_duration: Option<usize>,
    pub(super) exercise: usize,
    pub(super) set_order: usize,
    pub(super) set_type: Option<usize>,
    pub(super) weight: usize,
    pub(super) reps: usize,
    pub(super) distance: usize,
    pub(super) seconds: usize,
    pub(super) rpe: usize,
    pub(super) workout_number: Option<usize>,
    pub(super) end_time: Option<usize>,
    pub(super) superset: Option<usize>,
    pub(super) names: Vec<String>,
}

pub(super) fn columns(header: &[String]) -> Cols {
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

pub(super) fn source_name(layout: Layout) -> &'static str {
    match layout {
        Layout::Hevy { .. } => "hevy",
        _ => "strong",
    }
}
