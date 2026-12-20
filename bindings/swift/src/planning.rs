//! `goals.md` and `schedule.md` as values. File I/O stays with the caller: a
//! missing file is read as an empty string.

use syntax_workout_markdown::goals::{self, Goal, GoalStatus, Goals};
use syntax_workout_markdown::plan::{Issue, PlanExercise as MdPlanExercise};
use syntax_workout_markdown::schedule::{self, Schedule, ScheduleEntry, ScheduleStatus};

use crate::{BoundaryError, MetadataRecord, PlanExercise, catch_boundary};

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum GoalStatusView {
    Active,
    Completed,
    Paused,
    Archived,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ScheduleStatusView {
    Planned,
    Completed,
    Skipped,
}

/// A parse error or warning. `line` is 1-based; absent for file-level issues.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct IssueRecord {
    pub line: Option<u32>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GoalRecord {
    pub id: String,
    pub title: String,
    pub status: GoalStatusView,
    pub target_date: Option<String>,
    pub target: Option<String>,
    pub current: Option<String>,
    pub note: Option<String>,
    /// Unknown `key: value` lines, written back unchanged.
    pub extra: Vec<MetadataRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GoalsView {
    pub goals: Vec<GoalRecord>,
    pub errors: Vec<IssueRecord>,
    pub warnings: Vec<IssueRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScheduleEntryRecord {
    pub date: String,
    pub title: String,
    pub routine: Option<String>,
    pub goal: Option<String>,
    pub status: ScheduleStatusView,
    pub note: Option<String>,
    pub exercises: Vec<PlanExercise>,
    /// Unknown `key: value` lines, written back unchanged.
    pub extra: Vec<MetadataRecord>,
    #[uniffi(default = None)]
    pub id: Option<String>,
    #[uniffi(default = None)]
    pub start: Option<String>,
    #[uniffi(default = None)]
    pub duration: Option<u32>,
}

/// Entries are sorted by date.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScheduleView {
    pub entries: Vec<ScheduleEntryRecord>,
    pub errors: Vec<IssueRecord>,
    pub warnings: Vec<IssueRecord>,
}

/// Read every goal from `goals.md`. An empty string is an empty list.
#[uniffi::export]
pub fn read_goals(markdown: String) -> GoalsView {
    let parsed = Goals::parse(&markdown);
    GoalsView {
        goals: parsed.goals.iter().map(goal_record).collect(),
        errors: issues(&parsed.errors),
        warnings: issues(&parsed.warnings),
    }
}

/// Render `goals.md` in file order. Rejects invalid fields and duplicate ids.
#[uniffi::export]
pub fn write_goals(goals: Vec<GoalRecord>) -> Result<String, BoundaryError> {
    catch_boundary(move || {
        let goals: Vec<Goal> = goals.into_iter().map(goal_from_record).collect();
        let mut ids = Vec::new();
        for goal in &goals {
            if let Some(problem) = goals::check_goal(goal).into_iter().next() {
                return Err(invalid("invalid_goal", problem));
            }
            if ids.contains(&goal.id) {
                return Err(invalid(
                    "invalid_goal",
                    format!("duplicate goal id `{}`", goal.id),
                ));
            }
            ids.push(goal.id.clone());
        }
        Ok(goals::render_goals(&goals))
    })
}

/// The id a goal titled `title` gets when it has no explicit `id:`.
#[uniffi::export]
pub fn goal_slug(title: String) -> String {
    goals::goal_slug(&title)
}

/// Read every entry from `schedule.md`, sorted by date. An empty string is
/// an empty schedule.
#[uniffi::export]
pub fn read_schedule(markdown: String) -> ScheduleView {
    let parsed = Schedule::parse(&markdown);
    ScheduleView {
        entries: parsed
            .between(None, None, None)
            .into_iter()
            .map(entry_record)
            .collect(),
        errors: issues(&parsed.errors),
        warnings: issues(&parsed.warnings),
    }
}

/// Move one session by ID. Only replace the file after this succeeds.
#[uniffi::export]
pub fn reschedule_entry(
    markdown: String,
    id: String,
    date: String,
) -> Result<String, BoundaryError> {
    catch_boundary(move || {
        let mut schedule = Schedule::parse(&markdown);
        schedule
            .reschedule(&id, &date)
            .map_err(|message| invalid("invalid_schedule", message))?;
        Ok(schedule.render())
    })
}

/// Render `schedule.md` sorted by date. Reject invalid fields, duplicate IDs or dates.
#[uniffi::export]
pub fn write_schedule(entries: Vec<ScheduleEntryRecord>) -> Result<String, BoundaryError> {
    catch_boundary(move || {
        let entries: Vec<ScheduleEntry> = entries.into_iter().map(entry_from_record).collect();
        let mut ids = std::collections::HashSet::new();
        let mut dates = Vec::new();
        for entry in &entries {
            if let Some(problem) = schedule::check_entry(entry).into_iter().next() {
                return Err(invalid("invalid_schedule", problem));
            }
            if let Some(id) = &entry.id
                && !ids.insert(id)
            {
                return Err(invalid(
                    "invalid_schedule",
                    format!("duplicate schedule id `{id}`"),
                ));
            }
            if dates.contains(&entry.date) {
                return Err(invalid(
                    "invalid_schedule",
                    format!("more than one entry for {}", entry.date),
                ));
            }
            dates.push(entry.date.clone());
        }
        Ok(schedule::render_schedule(&entries))
    })
}

/// Entries with `from <= date <= to` (each bound optional), sorted by date.
#[uniffi::export]
pub fn query_schedule(
    markdown: String,
    from: Option<String>,
    to: Option<String>,
) -> Result<Vec<ScheduleEntryRecord>, BoundaryError> {
    catch_boundary(move || {
        check_date(from.as_deref())?;
        check_date(to.as_deref())?;
        let parsed = Schedule::parse(&markdown);
        Ok(parsed
            .between(from.as_deref(), to.as_deref(), None)
            .into_iter()
            .map(entry_record)
            .collect())
    })
}

/// The earliest `planned` entry on or after `on_or_after` (`YYYY-MM-DD`).
#[uniffi::export]
pub fn next_planned_entry(
    markdown: String,
    on_or_after: String,
) -> Result<Option<ScheduleEntryRecord>, BoundaryError> {
    catch_boundary(move || {
        check_date(Some(&on_or_after))?;
        let parsed = Schedule::parse(&markdown);
        Ok(parsed.next_planned(&on_or_after).map(entry_record))
    })
}

fn invalid(code: &str, message: String) -> BoundaryError {
    BoundaryError::Validation {
        code: code.into(),
        message,
    }
}

fn check_date(value: Option<&str>) -> Result<(), BoundaryError> {
    match value {
        Some(date) if syntax_workout_markdown::date::parse_date(date).is_none() => Err(invalid(
            "invalid_date",
            format!("date must be YYYY-MM-DD, got `{date}`"),
        )),
        _ => Ok(()),
    }
}

fn issues(list: &[Issue]) -> Vec<IssueRecord> {
    list.iter()
        .map(|issue| IssueRecord {
            line: issue
                .line
                .map(|line| u32::try_from(line).unwrap_or(u32::MAX)),
            message: issue.message.clone(),
        })
        .collect()
}

fn extra_records(extra: &[(String, String)]) -> Vec<MetadataRecord> {
    extra
        .iter()
        .map(|(key, value)| MetadataRecord {
            key: key.clone(),
            value: value.clone(),
        })
        .collect()
}

fn extra_pairs(extra: Vec<MetadataRecord>) -> Vec<(String, String)> {
    extra
        .into_iter()
        .map(|record| (record.key, record.value))
        .collect()
}

fn goal_record(goal: &Goal) -> GoalRecord {
    GoalRecord {
        id: goal.id.clone(),
        title: goal.title.clone(),
        status: match goal.status {
            GoalStatus::Active => GoalStatusView::Active,
            GoalStatus::Completed => GoalStatusView::Completed,
            GoalStatus::Paused => GoalStatusView::Paused,
            GoalStatus::Archived => GoalStatusView::Archived,
        },
        target_date: goal.target_date.clone(),
        target: goal.target.clone(),
        current: goal.current.clone(),
        note: goal.note.clone(),
        extra: extra_records(&goal.extra),
    }
}

fn goal_from_record(record: GoalRecord) -> Goal {
    Goal {
        id: record.id,
        title: record.title,
        status: match record.status {
            GoalStatusView::Active => GoalStatus::Active,
            GoalStatusView::Completed => GoalStatus::Completed,
            GoalStatusView::Paused => GoalStatus::Paused,
            GoalStatusView::Archived => GoalStatus::Archived,
        },
        target_date: record.target_date.filter(|v| !v.trim().is_empty()),
        target: record.target.filter(|v| !v.trim().is_empty()),
        current: record.current.filter(|v| !v.trim().is_empty()),
        note: record.note.filter(|v| !v.trim().is_empty()),
        extra: extra_pairs(record.extra),
    }
}

fn entry_record(entry: &ScheduleEntry) -> ScheduleEntryRecord {
    ScheduleEntryRecord {
        id: entry.id.clone(),
        start: entry.start.clone(),
        duration: entry.duration,
        date: entry.date.clone(),
        title: entry.title.clone(),
        routine: entry.routine.clone(),
        goal: entry.goal.clone(),
        status: match entry.status {
            ScheduleStatus::Planned => ScheduleStatusView::Planned,
            ScheduleStatus::Completed => ScheduleStatusView::Completed,
            ScheduleStatus::Skipped => ScheduleStatusView::Skipped,
        },
        note: entry.note.clone(),
        exercises: entry
            .exercises
            .iter()
            .map(|exercise| PlanExercise {
                name: exercise.name.clone(),
                target: exercise.target.clone(),
            })
            .collect(),
        extra: extra_records(&entry.extra),
    }
}

fn entry_from_record(record: ScheduleEntryRecord) -> ScheduleEntry {
    ScheduleEntry {
        id: record.id,
        start: record.start,
        duration: record.duration,
        date: record.date,
        title: record.title,
        routine: record.routine.filter(|v| !v.trim().is_empty()),
        goal: record.goal.filter(|v| !v.trim().is_empty()),
        status: match record.status {
            ScheduleStatusView::Planned => ScheduleStatus::Planned,
            ScheduleStatusView::Completed => ScheduleStatus::Completed,
            ScheduleStatusView::Skipped => ScheduleStatus::Skipped,
        },
        note: record.note.filter(|v| !v.trim().is_empty()),
        exercises: record
            .exercises
            .into_iter()
            .map(|exercise| MdPlanExercise {
                name: exercise.name,
                target: exercise.target.filter(|v| !v.trim().is_empty()),
            })
            .collect(),
        extra: extra_pairs(record.extra),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOALS: &str = "# Goals\n\n## 减脂 到 70kg\nid: 减脂-到-70kg\nstatus: active\ntarget_date: 2027-06-01\ntarget: 70kg\ncurrent: 78kg\npriority: high\n\n每周三次有氧。\n";
    const SCHEDULE: &str = "# Schedule\n\n## 2026-12-10 Leg Day\nroutine: leg-day\ngoal: 减脂-到-70kg\nstatus: planned\n\n- Back Squat | 5x5\n\n## 2026-12-12 长距离慢跑\nstatus: completed\n";

    #[test]
    fn goals_round_trip_through_records() {
        let view = read_goals(GOALS.into());
        assert!(view.errors.is_empty(), "{:?}", view.errors);
        assert_eq!(view.goals[0].id, "减脂-到-70kg");
        assert_eq!(view.goals[0].status, GoalStatusView::Active);
        assert_eq!(view.goals[0].extra[0].key, "priority");
        assert_eq!(write_goals(view.goals).unwrap(), GOALS);
        assert_eq!(goal_slug("减脂 到 70kg".into()), "减脂-到-70kg");
        assert_eq!(read_goals(String::new()).goals, vec![]);
    }

    #[test]
    fn write_goals_rejects_bad_records() {
        let mut goal = read_goals(GOALS.into()).goals.remove(0);
        let duplicate = vec![goal.clone(), goal.clone()];
        assert!(matches!(
            write_goals(duplicate),
            Err(BoundaryError::Validation { code, .. }) if code == "invalid_goal"
        ));
        goal.target_date = Some("2027-02-30".into());
        assert!(write_goals(vec![goal]).is_err());
    }

    #[test]
    fn reschedule_entry_rejects_ignored_intro() {
        let source = "# Schedule\nintro line\n\n## 2026-12-12 长距离慢跑 🏃\nid: Run_42-a\n";
        assert!(matches!(
            reschedule_entry(source.into(), "Run_42-a".into(), "2026-12-11".into()),
            Err(BoundaryError::Validation { code, .. }) if code == "invalid_schedule"
        ));
    }

    #[test]
    fn calendar_fixture_preserves_identity_and_rejects_invalid_records() {
        let source = include_str!("../../../examples/schedule.md");
        let moved =
            reschedule_entry(source.into(), "Leg_42-a".into(), "2026-12-11".into()).unwrap();
        assert_eq!(moved, source.replace("2026-12-10", "2026-12-11"));
        assert!(reschedule_entry(source.into(), "Leg_42-a".into(), "2026-12-12".into()).is_err());
        let mut entries = read_schedule(source.into()).entries;
        assert_eq!(write_schedule(entries.clone()).unwrap(), source);
        assert_eq!(entries[0].id.as_deref(), Some("Leg_42-a"));
        assert_eq!(entries[0].start.as_deref(), Some("07:05"));
        assert_eq!(entries[0].duration, Some(65));
        assert_eq!(entries[1].id, None);
        entries[1].id = entries[0].id.clone();
        assert!(write_schedule(entries.clone()).is_err());
        entries[1].id = None;
        entries[0].duration = Some(0);
        assert!(write_schedule(entries.clone()).is_err());
        entries[0].duration = None;
        entries[0].start = Some("7:05".into());
        assert!(write_schedule(entries).is_err());
    }

    #[test]
    fn schedule_round_trip_and_queries() {
        let view = read_schedule(SCHEDULE.into());
        assert!(view.errors.is_empty(), "{:?}", view.errors);
        assert_eq!(view.entries.len(), 2);
        assert_eq!(view.entries[1].status, ScheduleStatusView::Completed);
        let mut reversed = view.entries.clone();
        reversed.reverse();
        assert_eq!(write_schedule(reversed).unwrap(), SCHEDULE);

        let ranged = query_schedule(SCHEDULE.into(), Some("2026-12-11".into()), None).unwrap();
        assert_eq!(ranged.len(), 1);
        assert_eq!(ranged[0].title, "长距离慢跑");
        let next = next_planned_entry(SCHEDULE.into(), "2026-12-01".into()).unwrap();
        assert_eq!(next.unwrap().date, "2026-12-10");
        assert!(
            next_planned_entry(SCHEDULE.into(), "2026-12-11".into())
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            next_planned_entry(SCHEDULE.into(), "tomorrow".into()),
            Err(BoundaryError::Validation { code, .. }) if code == "invalid_date"
        ));
        let mut twice = view.entries.clone();
        twice.push(view.entries[0].clone());
        assert!(write_schedule(twice).is_err());
    }
}
