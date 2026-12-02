//! Writing one grouped workout as `.workout.md` plus its manifest rows.

use crate::error::ImportError;
use crate::hash::import_id;
use crate::manifest::{ManifestExercise, ManifestRow};
use crate::model::{DistUnit, Layout, RowRole, SetKind, WeightUnit};
use crate::time::ResolvedTime;

use super::group::{Group, cell, clone_row, superset_id};
use super::layout::source_name;
use super::rows::{OrderKind, SrcRow, format_span, is_whole, parse_human_duration, whole_u64};

pub(super) struct Rendered {
    pub(super) markdown: String,
    pub(super) exercises: Vec<ManifestExercise>,
}

pub(super) fn render_workout(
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

pub(super) fn exercise_notes(block: &[SrcRow]) -> (Vec<String>, bool) {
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

pub(super) fn note_lines(raw: &str) -> Vec<String> {
    let mut lines = Vec::new();
    push_note_lines(&mut lines, raw);
    lines
}

pub(super) fn set_kind(order: OrderKind) -> Option<SetKind> {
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

pub(super) fn sanitize_heading(raw: &str) -> String {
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
pub(super) fn strip_numbering(name: &str) -> &str {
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
