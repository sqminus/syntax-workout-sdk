//! Date-indexed training calendar in `<vault>/schedule.md`.
//!
//! ```text
//! # Schedule
//!
//! ## <YYYY-MM-DD> <Title>
//! id: <optional stable token>
//! start: <optional local HH:MM>
//! duration: <optional minutes, 1..=1440>
//! routine: <optional programs/*.md slug or title>
//! goal: <optional goals.md id>
//! status: planned | completed | skipped
//! note: <optional single line>
//!
//! - <Exercise Name>
//! - <Exercise Name> | <Target>
//! ```
//!
//! Each `## YYYY-MM-DD Title` heading starts one entry, the same date-first
//! heading as `# YYYY-MM-DD Title` in `.workout.md`. `## YYYY-MM-DD | Title`
//! is also read. There is at most one entry per date. Exercise items use the
//! `next.md` spec ([`crate::plan::parse_spec`]); a `### Exercises` heading
//! above them is allowed and ignored. `key: value` lines with a known key may
//! appear anywhere in the entry; keys are case-insensitive. Unknown keys
//! directly under the heading are kept in [`ScheduleEntry::extra`].
//!
//! `status` defaults to `planned`. [`Schedule::render`] sorts entries by
//! date, always writes `status:`, and puts a blank line before the exercise
//! list. A missing file and an empty file are both an empty schedule.
//!
//! `next.md` is unchanged and independent of this file.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use crate::date::parse_date;
use crate::goals::{goal_slug, non_empty, split_meta};
use crate::plan::{Issue, PlanExercise, collapse_ws, parse_spec};
use crate::routine;

/// Whether a scheduled session happened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ScheduleStatus {
    /// Not done yet (the default).
    #[default]
    Planned,
    /// Done.
    Completed,
    /// Deliberately not done.
    Skipped,
}

impl ScheduleStatus {
    /// Every status, in display order.
    pub const ALL: [ScheduleStatus; 3] = [
        ScheduleStatus::Planned,
        ScheduleStatus::Completed,
        ScheduleStatus::Skipped,
    ];

    /// The Markdown spelling, e.g. `planned`.
    pub fn as_str(self) -> &'static str {
        match self {
            ScheduleStatus::Planned => "planned",
            ScheduleStatus::Completed => "completed",
            ScheduleStatus::Skipped => "skipped",
        }
    }

    /// Parses a status, ignoring ASCII case and surrounding whitespace.
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        Self::ALL
            .into_iter()
            .find(|status| status.as_str().eq_ignore_ascii_case(value))
    }
}

/// One scheduled day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScheduleEntry {
    /// `YYYY-MM-DD` from the heading.
    pub date: String,
    /// Stable, case-sensitive session token.
    pub id: Option<String>,
    /// Local wall time, HH:MM.
    pub start: Option<String>,
    /// Elapsed minutes, 1 through 1440.
    pub duration: Option<u32>,
    /// Heading text after the date.
    pub title: String,
    /// `routine:`, a `programs/*.md` slug or title.
    pub routine: Option<String>,
    /// `goal:`, a `goals.md` id.
    pub goal: Option<String>,
    /// `status:`, default [`ScheduleStatus::Planned`].
    pub status: ScheduleStatus,
    /// `note:`, single line.
    pub note: Option<String>,
    /// Planned exercises, in order.
    pub exercises: Vec<PlanExercise>,
    /// Unknown `key: value` lines, in file order.
    pub extra: Vec<(String, String)>,
}

/// A parsed `schedule.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Schedule {
    /// Entries in file order; [`Schedule::render`] sorts them by date.
    pub entries: Vec<ScheduleEntry>,
    /// Problems that make the file invalid.
    pub errors: Vec<Issue>,
    /// Lines that were ignored or look wrong.
    pub warnings: Vec<Issue>,
}

const ENTRY_KEYS: &[&str] = &[
    "id", "start", "duration", "routine", "goal", "status", "note",
];

/// Splits a `## ` heading body into `(date, title)`.
fn split_heading(heading: &str) -> Result<(String, String), String> {
    let heading = heading.trim();
    let date = heading.get(..10).unwrap_or("");
    if parse_date(date).is_none() {
        let shown = heading.split_whitespace().next().unwrap_or("");
        return Err(if date.len() == 10 && date.as_bytes()[4] == b'-' {
            format!("`{shown}` is not a real date")
        } else {
            format!("entry heading must start with YYYY-MM-DD, got `{heading}`")
        });
    }
    let rest = &heading[10..];
    if !rest.is_empty() && !rest.starts_with([' ', '\t', '|']) {
        return Err(format!(
            "entry heading must be `YYYY-MM-DD Title`, got `{heading}`"
        ));
    }
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('|').unwrap_or(rest);
    Ok((date.to_string(), collapse_ws(rest)))
}

impl Schedule {
    /// Parses `schedule.md`. Never fails; problems go to `errors` and
    /// `warnings`.
    pub fn parse(source: &str) -> Self {
        let mut doc = Schedule::default();
        // `None` before the first entry heading; `Some(None)` inside a
        // heading that could not be read (its lines are skipped).
        let mut current: Option<Option<EntryBuilder>> = None;
        let mut saw_title = false;
        for (index, raw) in source.lines().enumerate() {
            let line_no = index + 1;
            let line = raw.trim();
            let heading = line.strip_prefix("## ").or((line == "##").then_some(""));
            if let Some(heading) = heading {
                if let Some(Some(builder)) = current.take() {
                    doc.entries.push(builder.entry);
                }
                current = Some(match split_heading(heading) {
                    Ok((date, title)) => {
                        if title.is_empty() {
                            doc.errors.push(Issue::new(
                                Some(line_no),
                                format!("entry {date} has no title"),
                            ));
                        }
                        Some(EntryBuilder::new(date, title))
                    }
                    Err(message) => {
                        doc.errors.push(Issue::new(Some(line_no), message));
                        None
                    }
                });
                continue;
            }
            if line.is_empty() || line == "---" {
                continue;
            }
            if line.starts_with("# ") && current.is_none() && !saw_title {
                saw_title = true;
                continue;
            }
            match current.as_mut() {
                None => doc.warnings.push(Issue::new(
                    Some(line_no),
                    format!("line before the first ## entry is ignored: {line}"),
                )),
                Some(None) => {}
                Some(Some(builder)) => builder.line(line, line_no, &mut doc),
            }
        }
        if let Some(Some(builder)) = current.take() {
            doc.entries.push(builder.entry);
        }
        let mut ids = std::collections::HashSet::new();
        for id in doc.entries.iter().filter_map(|e| e.id.as_ref()) {
            if !ids.insert(id) {
                doc.errors
                    .push(Issue::new(None, format!("duplicate schedule id `{id}`")));
            }
        }
        let mut dates: Vec<&str> = doc.entries.iter().map(|e| e.date.as_str()).collect();
        dates.sort_unstable();
        let mut duplicates: Vec<String> = dates
            .windows(2)
            .filter(|pair| pair[0] == pair[1])
            .map(|pair| pair[0].to_string())
            .collect();
        duplicates.dedup();
        for date in duplicates {
            doc.errors.push(Issue::new(
                None,
                format!("more than one entry for {date}; merge them into one"),
            ));
        }
        doc
    }

    /// Reads and parses `path`. A missing file is an empty schedule.
    ///
    /// # Errors
    ///
    /// Returns the I/O error for anything other than a missing file,
    /// including invalid UTF-8.
    pub fn read(path: &Path) -> io::Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(source) => Ok(Self::parse(&source)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        }
    }

    /// Renders the canonical form, sorted by date.
    pub fn render(&self) -> String {
        render_schedule(&self.entries)
    }

    /// Refuse edits when rendering would discard lines flagged by the parser.
    pub fn check_edit_warnings(&self) -> Result<(), String> {
        if let Some(issue) = self.warnings.first() {
            return Err(format!(
                "editing would lose schedule content: {}",
                issue.message
            ));
        }
        Ok(())
    }

    /// Move an identified entry without changing any other fields.
    /// Returns an error without mutation for parse errors or warnings, invalid dates, unknown IDs or occupied days.
    pub fn reschedule(&mut self, id: &str, date: &str) -> Result<&ScheduleEntry, String> {
        if !self.errors.is_empty() || parse_date(date).is_none() {
            return Err("invalid schedule or destination date".into());
        }
        self.check_edit_warnings()?;
        let mut matches = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.id.as_deref() == Some(id));
        let (index, entry) = matches
            .next()
            .ok_or_else(|| format!("unknown schedule id `{id}`"))?;
        if matches.next().is_some() || !valid_id(id) {
            return Err("invalid or duplicate schedule id".into());
        }
        if entry.date != date && self.position(date).is_some() {
            return Err(format!("already an entry for {date}"));
        }
        self.entries[index].date = date.to_owned();
        Ok(&self.entries[index])
    }

    /// The entry on `date`, if any.
    pub fn entry(&self, date: &str) -> Option<&ScheduleEntry> {
        self.entries.iter().find(|entry| entry.date == date.trim())
    }

    /// Index of the entry on `date`, if any.
    pub fn position(&self, date: &str) -> Option<usize> {
        self.entries
            .iter()
            .position(|entry| entry.date == date.trim())
    }

    /// Entries with `from <= date <= to` (each bound optional) and, when
    /// given, `status`, sorted by date. Bounds are `YYYY-MM-DD`, which sorts
    /// the same as the calendar.
    pub fn between(
        &self,
        from: Option<&str>,
        to: Option<&str>,
        status: Option<ScheduleStatus>,
    ) -> Vec<&ScheduleEntry> {
        let mut entries: Vec<&ScheduleEntry> = self
            .entries
            .iter()
            .filter(|entry| from.is_none_or(|from| entry.date.as_str() >= from))
            .filter(|entry| to.is_none_or(|to| entry.date.as_str() <= to))
            .filter(|entry| status.is_none_or(|status| entry.status == status))
            .collect();
        entries.sort_by(|a, b| a.date.cmp(&b.date));
        entries
    }

    /// The earliest `planned` entry on or after `date`.
    pub fn next_planned(&self, date: &str) -> Option<&ScheduleEntry> {
        self.between(Some(date), None, Some(ScheduleStatus::Planned))
            .into_iter()
            .next()
    }

    /// Warnings for `routine:` values that match none of `routines` (slugs
    /// or titles) and `goal:` values that match none of `goal_ids`.
    pub fn reference_warnings(&self, goal_ids: &[String], routines: &[String]) -> Vec<Issue> {
        let mut warnings = Vec::new();
        for entry in self.between(None, None, None) {
            if let Some(name) = &entry.routine
                && !routines.iter().any(|known| routine_matches(known, name))
            {
                warnings.push(Issue::new(
                    None,
                    format!(
                        "{}: routine `{name}` is not in programs/; create it with `syntax routine set`",
                        entry.date
                    ),
                ));
            }
            if let Some(goal) = &entry.goal
                && !goal_ids.iter().any(|id| goal_matches(id, goal))
            {
                warnings.push(Issue::new(
                    None,
                    format!(
                        "{}: goal `{goal}` is not in goals.md; create it with `syntax goal set`",
                        entry.date
                    ),
                ));
            }
        }
        warnings
    }
}

/// Whether a `routine:` value refers to `known` (a routine slug or title):
/// equal ignoring case and whitespace, or the same [`routine::slug`].
pub fn routine_matches(known: &str, value: &str) -> bool {
    let a = collapse_ws(known).to_lowercase();
    let b = collapse_ws(value).to_lowercase();
    if a == b {
        return true;
    }
    let slug = routine::slug(value);
    !slug.is_empty() && routine::slug(known) == slug
}

/// Whether a `goal:` value refers to the goal with id `id`.
pub fn goal_matches(id: &str, value: &str) -> bool {
    id == value.trim() || goal_slug(value) == id
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn valid_start(start: &str) -> bool {
    matches!(
        start.as_bytes(),
        [b'0'..=b'1', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
            | [b'2', b'0'..=b'3', b':', b'0'..=b'5', b'0'..=b'9']
    )
}

const ID_ERROR: &str = "id must be 1-64 ASCII letters, digits, underscores or hyphens";
const START_ERROR: &str = "start must be local HH:MM (00:00 through 23:59)";
const DURATION_ERROR: &str = "duration must be 1-1440 whole minutes";

/// Validates one entry for writing; returns every problem found.
pub fn check_entry(entry: &ScheduleEntry) -> Vec<String> {
    let mut problems = Vec::new();
    if parse_date(&entry.date).is_none() {
        problems.push(format!("date must be YYYY-MM-DD, got `{}`", entry.date));
    }
    if entry.id.as_deref().is_some_and(|v| !valid_id(v)) {
        problems.push(ID_ERROR.into());
    }
    if entry.start.as_deref().is_some_and(|v| !valid_start(v)) {
        problems.push(START_ERROR.into());
    }
    if entry.duration.is_some_and(|v| !(1..=1440).contains(&v)) {
        problems.push(DURATION_ERROR.into());
    }
    for (key, value) in &entry.extra {
        if key.contains(['\r', '\n', ':'])
            || value.contains(['\r', '\n'])
            || split_meta(&format!("{key}:")).is_none_or(|(k, _)| ENTRY_KEYS.contains(&k.as_str()))
        {
            problems.push(format!("invalid or reserved metadata key: {key}"));
        }
    }
    if entry.title.trim().is_empty() {
        problems.push("title must not be empty".to_string());
    }
    for (field, value) in [
        ("title", Some(&entry.title)),
        ("routine", entry.routine.as_ref()),
        ("goal", entry.goal.as_ref()),
        ("note", entry.note.as_ref()),
    ] {
        if value.is_some_and(|v| v.contains(['\n', '\r'])) {
            problems.push(format!("{field} must be a single line"));
        }
    }
    for exercise in &entry.exercises {
        let spec = match &exercise.target {
            Some(target) => format!("{} | {target}", exercise.name),
            None => exercise.name.clone(),
        };
        if let Err(message) = parse_spec(&spec) {
            problems.push(message);
        } else if exercise.name.contains('|') {
            problems.push(format!(
                "exercise name must not contain `|`: `{}`",
                exercise.name
            ));
        }
    }
    problems
}

/// Renders `entries` in the canonical `schedule.md` form, sorted by date.
pub fn render_schedule(entries: &[ScheduleEntry]) -> String {
    let mut sorted: Vec<&ScheduleEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.date.cmp(&b.date));
    let mut out = String::from("# Schedule\n");
    for entry in sorted {
        let _ = write!(out, "\n## {} {}\n", entry.date, entry.title);
        if let Some(id) = &entry.id {
            let _ = writeln!(out, "id: {id}");
        }
        if let Some(start) = &entry.start {
            let _ = writeln!(out, "start: {start}");
        }
        if let Some(duration) = entry.duration {
            let _ = writeln!(out, "duration: {duration}");
        }
        if let Some(routine) = &entry.routine {
            let _ = writeln!(out, "routine: {routine}");
        }
        if let Some(goal) = &entry.goal {
            let _ = writeln!(out, "goal: {goal}");
        }
        let _ = writeln!(out, "status: {}", entry.status.as_str());
        if let Some(note) = &entry.note {
            let _ = writeln!(out, "note: {note}");
        }
        for (key, value) in &entry.extra {
            let _ = writeln!(out, "{key}: {value}");
        }
        if !entry.exercises.is_empty() {
            out.push('\n');
            for exercise in &entry.exercises {
                match &exercise.target {
                    Some(target) => {
                        let _ = writeln!(out, "- {} | {target}", exercise.name);
                    }
                    None => {
                        let _ = writeln!(out, "- {}", exercise.name);
                    }
                }
            }
        }
    }
    out
}

struct EntryBuilder {
    entry: ScheduleEntry,
    in_meta: bool,
    seen: Vec<&'static str>,
}

impl EntryBuilder {
    fn new(date: String, title: String) -> Self {
        Self {
            entry: ScheduleEntry {
                date,
                title,
                ..ScheduleEntry::default()
            },
            in_meta: true,
            seen: Vec::new(),
        }
    }

    fn line(&mut self, line: &str, line_no: usize, doc: &mut Schedule) {
        if let Some(sub) = line.strip_prefix("### ") {
            if !sub.trim().eq_ignore_ascii_case("exercises") {
                doc.warnings.push(Issue::new(
                    Some(line_no),
                    format!("### heading inside an entry is ignored: {line}"),
                ));
            }
            self.in_meta = false;
            return;
        }
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            self.in_meta = false;
            match parse_spec(item) {
                Ok(exercise) => self.entry.exercises.push(exercise),
                Err(message) => doc.errors.push(Issue::new(Some(line_no), message)),
            }
            return;
        }
        if line == "-" || line == "*" {
            doc.errors
                .push(Issue::new(Some(line_no), "empty exercise item"));
            return;
        }
        if let Some((key, value)) = split_meta(line) {
            if let Some(known) = ENTRY_KEYS.iter().find(|k| **k == key) {
                if self.seen.contains(known) && matches!(key.as_str(), "id" | "start" | "duration")
                {
                    doc.errors
                        .push(Issue::new(Some(line_no), format!("repeated `{key}:`")));
                    return;
                }
                if self.seen.contains(known) {
                    doc.warnings.push(Issue::new(
                        Some(line_no),
                        format!("repeated `{key}:`; the last value wins"),
                    ));
                }
                self.seen.push(known);
                self.meta(known, value, line_no, doc);
                return;
            }
            if self.in_meta {
                self.entry.extra.push((key, value));
                return;
            }
        }
        self.in_meta = false;
        doc.warnings.push(Issue::new(
            Some(line_no),
            format!(
                "unrecognized line in {} is ignored: {line}",
                self.entry.date
            ),
        ));
    }

    fn meta(&mut self, key: &str, value: String, line_no: usize, doc: &mut Schedule) {
        match key {
            "id" if valid_id(&value) => self.entry.id = Some(value),
            "id" => doc.errors.push(Issue::new(Some(line_no), ID_ERROR)),
            "start" if valid_start(&value) => self.entry.start = Some(value),
            "start" => doc.errors.push(Issue::new(Some(line_no), START_ERROR)),
            "duration" => match value.parse::<u32>() {
                Ok(minutes @ 1..=1440) if value.bytes().all(|b| b.is_ascii_digit()) => {
                    self.entry.duration = Some(minutes)
                }
                _ => doc.errors.push(Issue::new(Some(line_no), DURATION_ERROR)),
            },
            "routine" => self.entry.routine = non_empty(&value).map(|v| collapse_ws(&v)),
            "goal" => self.entry.goal = non_empty(&value),
            "note" => self.entry.note = non_empty(&value),
            "status" => match ScheduleStatus::parse(&value) {
                Some(status) => self.entry.status = status,
                None if value.is_empty() => {}
                None => doc.errors.push(Issue::new(
                    Some(line_no),
                    format!("status must be planned, completed, or skipped, got `{value}`"),
                )),
            },
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_move_rejects_ignored_lines_without_mutation() {
        for source in [
            "intro line\n## 2026-12-10 Run\nid: run\n",
            "## 2026-12-10 Run\nid: run\n## 2026-12-12 Walk\nkeep this note\n",
            "## 2026-12-10 Run\nid: run\nnote: first\nnote: second\n",
        ] {
            let mut doc = Schedule::parse(source);
            assert!(doc.errors.is_empty());
            assert!(!doc.warnings.is_empty());
            let before = doc.clone();
            assert!(doc.reschedule("run", "2026-12-11").is_err());
            assert_eq!(doc, before);
        }
    }

    #[test]
    fn calendar_fields_are_strict_and_moves_preserve_metadata() {
        for field in [
            "id:",
            "id: a b",
            "id: a\nID: b",
            "start: 7:30",
            "start: 22:60",
            "start: 24:00",
            "duration: -1",
            "duration: 0",
            "duration: 1441",
            "duration: 20min",
        ] {
            assert!(
                !Schedule::parse(&format!("## 2026-12-10 Run\n{field}"))
                    .errors
                    .is_empty(),
                "{field}"
            );
        }
        let source = include_str!("../../../examples/schedule.md");
        let mut doc = Schedule::parse(source);
        assert!(doc.reschedule("Leg_42-a", "2026-12-12").is_err());
        assert_eq!(doc.render(), source);
        doc.reschedule("Leg_42-a", "2026-12-11").unwrap();
        assert_eq!(doc.render(), source.replace("2026-12-10", "2026-12-11"));
    }

    const SAMPLE: &str = "# Schedule

## 2026-12-10 Leg Day
routine: leg-day
goal: half-marathon-sub-1-15
status: planned
note: go heavy

- Back Squat | 5x5 @ 100kg
- Romanian Deadlift

## 2026-12-12 长距离慢跑
status: completed

- 跑步 | 15km @ 5:30/km

## 2026-12-14 Rest
status: skipped
";

    #[test]
    fn parses_the_documented_format() {
        let schedule = Schedule::parse(SAMPLE);
        assert!(schedule.errors.is_empty(), "{:?}", schedule.errors);
        assert!(schedule.warnings.is_empty(), "{:?}", schedule.warnings);
        assert_eq!(schedule.entries.len(), 3);
        let legs = &schedule.entries[0];
        assert_eq!(legs.date, "2026-12-10");
        assert_eq!(legs.title, "Leg Day");
        assert_eq!(legs.routine.as_deref(), Some("leg-day"));
        assert_eq!(legs.goal.as_deref(), Some("half-marathon-sub-1-15"));
        assert_eq!(legs.status, ScheduleStatus::Planned);
        assert_eq!(legs.note.as_deref(), Some("go heavy"));
        assert_eq!(
            legs.exercises,
            vec![
                PlanExercise {
                    name: "Back Squat".into(),
                    target: Some("5x5 @ 100kg".into())
                },
                PlanExercise {
                    name: "Romanian Deadlift".into(),
                    target: None
                },
            ]
        );
        let run = &schedule.entries[1];
        assert_eq!(run.title, "长距离慢跑");
        assert_eq!(run.status, ScheduleStatus::Completed);
        assert_eq!(run.exercises[0].name, "跑步");
        assert!(schedule.entries[2].exercises.is_empty());
    }

    #[test]
    fn render_round_trips_and_sorts() {
        let schedule = Schedule::parse(SAMPLE);
        assert_eq!(schedule.render(), SAMPLE);
        assert_eq!(Schedule::parse(&schedule.render()), schedule);

        let mut reversed = schedule.clone();
        reversed.entries.reverse();
        assert_eq!(reversed.render(), SAMPLE);
    }

    #[test]
    fn lenient_forms() {
        let src = "## 2026-12-03 | Push\nStatus: Completed\nrpe_cap: 8\n### Exercises\n- Bench Press\n* Dip | 3x10\nnote: late\n\n## 2026-12-01   Pull   Day\n";
        let schedule = Schedule::parse(src);
        assert!(schedule.errors.is_empty(), "{:?}", schedule.errors);
        assert!(schedule.warnings.is_empty(), "{:?}", schedule.warnings);
        let push = &schedule.entries[0];
        assert_eq!(push.title, "Push");
        assert_eq!(push.status, ScheduleStatus::Completed);
        assert_eq!(push.note.as_deref(), Some("late"));
        assert_eq!(push.extra, vec![("rpe_cap".into(), "8".into())]);
        assert_eq!(push.exercises.len(), 2);
        assert_eq!(schedule.entries[1].title, "Pull Day");
        assert_eq!(
            schedule.render(),
            "# Schedule\n\n## 2026-12-01 Pull Day\nstatus: planned\n\n## 2026-12-03 Push\nstatus: completed\nnote: late\nrpe_cap: 8\n\n- Bench Press\n- Dip | 3x10\n"
        );
    }

    #[test]
    fn reports_errors_and_warnings() {
        let src = "intro\n# Schedule\n## 2026-02-30 Bad\n- skipped line\n## Leg Day\n## 2026-12-01\n## 2026-12-02 A\nstatus: maybe\n- | 5x5\nrandom words\n## 2026-12-02 B\n## 2026-12-03Z\n";
        let schedule = Schedule::parse(src);
        let errors: Vec<_> = schedule.errors.iter().map(|e| e.message.as_str()).collect();
        assert!(
            errors.iter().any(|m| m.contains("not a real date")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|m| m.contains("must start with YYYY-MM-DD"))
        );
        assert!(errors.iter().any(|m| m.contains("has no title")));
        assert!(errors.iter().any(|m| m.contains("status must be")));
        assert!(errors.iter().any(|m| m.contains("exercise name is empty")));
        assert!(
            errors
                .iter()
                .any(|m| m.contains("more than one entry for 2026-12-02"))
        );
        assert!(errors.iter().any(|m| m.contains("`YYYY-MM-DD Title`")));
        let warnings: Vec<_> = schedule.warnings.iter().map(|w| w.line).collect();
        assert_eq!(warnings, [Some(1), Some(10)]);
    }

    #[test]
    fn queries() {
        let schedule = Schedule::parse(SAMPLE);
        let dates = |entries: Vec<&ScheduleEntry>| -> Vec<String> {
            entries.into_iter().map(|e| e.date.clone()).collect()
        };
        assert_eq!(
            dates(schedule.between(Some("2026-12-11"), None, None)),
            ["2026-12-12", "2026-12-14"]
        );
        assert_eq!(
            dates(schedule.between(None, Some("2026-12-12"), None)),
            ["2026-12-10", "2026-12-12"]
        );
        assert_eq!(
            dates(schedule.between(None, None, Some(ScheduleStatus::Skipped))),
            ["2026-12-14"]
        );
        assert_eq!(
            schedule.next_planned("2026-12-10").unwrap().title,
            "Leg Day"
        );
        assert!(schedule.next_planned("2026-12-11").is_none());
        assert_eq!(schedule.entry("2026-12-12").unwrap().title, "长距离慢跑");
        assert_eq!(schedule.position(" 2026-12-14 "), Some(2));
    }

    #[test]
    fn reference_checks() {
        let schedule = Schedule::parse(SAMPLE);
        let warnings = schedule.reference_warnings(&[], &[]);
        assert_eq!(warnings.len(), 2);
        assert!(warnings[0].message.contains("routine `leg-day`"));
        assert!(
            warnings[1]
                .message
                .contains("goal `half-marathon-sub-1-15`")
        );
        let ok =
            schedule.reference_warnings(&["half-marathon-sub-1-15".into()], &["Leg Day".into()]);
        assert!(ok.is_empty(), "{ok:?}");
        assert!(routine_matches("力量 A", " 力量  a "));
        assert!(goal_matches("half-marathon", "Half Marathon"));
    }

    #[test]
    fn empty_and_missing_files() {
        assert_eq!(Schedule::parse(""), Schedule::default());
        assert!(Schedule::parse("# Schedule\n").entries.is_empty());
        let missing = std::env::temp_dir().join("syntax-schedule-does-not-exist/schedule.md");
        assert_eq!(Schedule::read(&missing).unwrap(), Schedule::default());
        assert_eq!(render_schedule(&[]), "# Schedule\n");
    }

    #[test]
    fn entry_checks() {
        let mut entry = ScheduleEntry {
            date: "2026-12-01".into(),
            title: "A".into(),
            ..ScheduleEntry::default()
        };
        assert!(check_entry(&entry).is_empty());
        entry.date = "2026-12-32".into();
        entry.note = Some("a\nb".into());
        entry.exercises.push(PlanExercise {
            name: " ".into(),
            target: None,
        });
        assert_eq!(check_entry(&entry).len(), 3);
    }
}
