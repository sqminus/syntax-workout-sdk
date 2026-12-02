//! Grouping rows into workouts and cell lookups.

use std::collections::{HashMap, HashSet};

use crate::model::RawCell;

use super::layout::Cols;
use super::rows::{Nums, SrcRow};

/// Rows with the same key belong to one workout.
#[derive(PartialEq, Eq, Hash)]
pub(super) struct WorkoutKey {
    pub(super) date: String,
    pub(super) name: String,
    pub(super) number: Option<String>,
}

pub(super) struct Group {
    pub(super) key: WorkoutKey,
    pub(super) occurrence: u32,
    pub(super) rows: Vec<SrcRow>,
    pub(super) notes_differ: bool,
    pub(super) duration_differs: bool,
    pub(super) local_wall: String,
    pub(super) end_local: String,
}

pub(super) fn group_workouts(rows: &[SrcRow], cols: &Cols) -> Vec<Group> {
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

pub(super) fn clone_row(row: &SrcRow) -> SrcRow {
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

pub(super) fn cell<'a>(cells: &'a [RawCell], name: &str) -> &'a str {
    cells
        .iter()
        .find(|cell| cell.column == name)
        .map(|cell| cell.raw.as_str())
        .unwrap_or("")
}

pub(super) fn remember_assisted(names: &mut Vec<String>, exercise: &str) {
    if exercise.contains("(Assisted)") && !names.iter().any(|name| name == exercise) {
        names.push(exercise.to_string());
    }
}

pub(super) fn superset_id(cells: &[RawCell]) -> Option<u32> {
    let raw = cell(cells, "superset_id");
    if raw.is_empty() {
        None
    } else {
        raw.parse().ok()
    }
}
