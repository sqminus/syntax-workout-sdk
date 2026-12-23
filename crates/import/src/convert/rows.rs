//! Per-row validation and numeric parsing of set rows.

use crate::error::FieldFault;
use crate::model::{Layout, RawCell};
use crate::read::{LexCell, Record};
use crate::time;

use super::layout::Cols;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OrderKind {
    Working(u32),
    Warmup,
    Drop,
    Failure,
    Rest,
    Note,
}

pub(super) struct SrcRow {
    pub(super) line: usize,
    pub(super) cells: Vec<RawCell>,
    pub(super) exercise: String,
    pub(super) order: OrderKind,
    pub(super) set_order: String,
    pub(super) nums: Nums,
    /// `YYYY-MM-DD HH:MM:SS`, with `:00` seconds for Hevy.
    pub(super) local_wall: String,
    pub(super) end_local: String,
    pub(super) hevy_index: Option<u32>,
}

pub(super) struct Nums {
    pub(super) weight: Option<f64>,
    pub(super) reps: Option<u32>,
    pub(super) distance: Option<f64>,
    pub(super) seconds: Option<f64>,
    pub(super) seconds_raw: String,
    pub(super) rpe: Option<f64>,
}

fn row_fault(line: usize, column: &str, reason: String) -> FieldFault {
    FieldFault {
        line,
        column: column.to_string(),
        reason,
    }
}

fn parse_row_times(
    record: &Record,
    cols: &Cols,
    hevy: bool,
    faults: &mut Vec<FieldFault>,
) -> Option<(String, String)> {
    let raw = |index: usize| record.cells[index].value.as_str();
    let local_wall = if hevy {
        time::parse_hevy_wall(raw(cols.date))
            .map(time::canonical_wall)
            .or_else(|| {
                faults.push(row_fault(
                    record.line,
                    "start_time",
                    format!(
                        "expected an English date like 9 Sep 2025, 06:46, found {}",
                        raw(cols.date)
                    ),
                ));
                None
            })
    } else if time::parse_wall(raw(cols.date)).is_none() {
        faults.push(row_fault(
            record.line,
            "Date",
            format!("expected YYYY-MM-DD HH:MM:SS, found {}", raw(cols.date)),
        ));
        None
    } else {
        Some(raw(cols.date).to_string())
    };
    let end_local = match cols.end_time {
        Some(index) => time::parse_hevy_wall(raw(index))
            .map(time::canonical_wall)
            .or_else(|| {
                faults.push(row_fault(
                    record.line,
                    "end_time",
                    format!(
                        "expected an English date like 9 Sep 2025, 06:46, found {}",
                        raw(index)
                    ),
                ));
                None
            }),
        None => Some(String::new()),
    };
    local_wall.zip(end_local)
}

fn parse_row_order(
    record: &Record,
    cols: &Cols,
    hevy: bool,
    faults: &mut Vec<FieldFault>,
) -> (Option<OrderKind>, Option<u32>) {
    let raw = |index: usize| record.cells[index].value.as_str();
    if hevy {
        let index = parse_u32_token(raw(cols.set_order)).or_else(|| {
            faults.push(row_fault(
                record.line,
                "set_index",
                format!(
                    "expected a non-negative integer, found {}",
                    raw(cols.set_order)
                ),
            ));
            None
        });
        let kind = cols.set_type.and_then(|slot| match raw(slot) {
            "normal" => Some(OrderKind::Working(index.unwrap_or(0))),
            "warmup" => Some(OrderKind::Warmup),
            "failure" => Some(OrderKind::Failure),
            "dropset" => Some(OrderKind::Drop),
            other => {
                faults.push(row_fault(
                    record.line,
                    "set_type",
                    format!("expected normal, warmup, failure, or dropset, found {other}"),
                ));
                None
            }
        });
        (kind, index)
    } else {
        let order = classify_order(raw(cols.set_order)).ok().or_else(|| {
            faults.push(row_fault(
                record.line,
                "Set Order",
                format!(
                    "expected a positive integer or W, D, F, Rest Timer, Note, found {}",
                    raw(cols.set_order)
                ),
            ));
            None
        });
        (order, None)
    }
}

fn check_metadata_cols(record: &Record, cols: &Cols, layout: Layout, faults: &mut Vec<FieldFault>) {
    let raw = |index: usize| record.cells[index].value.as_str();
    if let Some(index) = cols.superset {
        let value = raw(index);
        if !value.is_empty() && parse_u32_token(value).is_none() {
            faults.push(row_fault(
                record.line,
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
                faults.push(row_fault(
                    record.line,
                    &cols.names[index],
                    format!("unrecognized duration {duration_raw}"),
                ));
            }
        }
    }
    if let Some(index) = cols.workout_number {
        let number = raw(index);
        if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
            faults.push(row_fault(
                record.line,
                "Workout #",
                format!("expected digits, found {number}"),
            ));
        }
    }
}

fn parse_row_nums(record: &Record, cols: &Cols, faults: &mut Vec<FieldFault>) -> Nums {
    let raw = |index: usize| record.cells[index].value.as_str();
    let num = |slot: usize, faults: &mut Vec<FieldFault>| {
        optional_number(raw(slot), &cols.names[slot], record.line, faults)
    };
    let weight = num(cols.weight, faults);
    let reps = optional_reps(raw(cols.reps), record.line, faults);
    let distance = num(cols.distance, faults);
    let seconds = num(cols.seconds, faults);
    let rpe = num(cols.rpe, faults);
    Nums {
        weight: weight.filter(|value| *value > 0.0),
        reps: reps.filter(|value| *value > 0),
        distance: distance.filter(|value| *value > 0.0),
        seconds: seconds.filter(|value| *value > 0.0),
        seconds_raw: raw(cols.seconds).to_string(),
        rpe,
    }
}

pub(super) fn validate_row(
    record: &Record,
    cols: &Cols,
    layout: Layout,
) -> Result<SrcRow, Vec<FieldFault>> {
    let mut faults = Vec::new();
    if record.cells.len() != cols.names.len() {
        faults.push(row_fault(
            record.line,
            "column count",
            format!(
                "expected {} columns, found {}",
                cols.names.len(),
                record.cells.len()
            ),
        ));
        return Err(faults);
    }
    let hevy = matches!(layout, Layout::Hevy { .. });
    let times = parse_row_times(record, cols, hevy, &mut faults);
    let (order, hevy_index) = parse_row_order(record, cols, hevy, &mut faults);
    check_metadata_cols(record, cols, layout, &mut faults);
    let nums = parse_row_nums(record, cols, &mut faults);
    if !faults.is_empty() {
        return Err(faults);
    }
    let (Some((local_wall, end_local)), Some(order)) = (times, order) else {
        return Err(faults);
    };
    Ok(SrcRow {
        line: record.line,
        cells: named_cells(&cols.names, &record.cells),
        exercise: record.cells[cols.exercise].value.clone(),
        order,
        set_order: record.cells[cols.set_order].value.clone(),
        nums,
        local_wall,
        end_local,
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

pub(super) fn is_whole(value: f64) -> bool {
    value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= u64::MAX as f64
}

pub(super) fn whole_u64(raw: &str) -> Option<u64> {
    let value = parse_decimal(raw).ok()?;
    if is_whole(value) {
        Some(value as u64)
    } else {
        None
    }
}

pub(super) fn parse_human_duration(raw: &str) -> Option<u64> {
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

pub(super) fn format_span(seconds: u64) -> String {
    if seconds.is_multiple_of(60) {
        format!("{}min", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}
