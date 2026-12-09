//! Athlete goals in `<vault>/goals.md`.
//!
//! ```text
//! # Goals
//!
//! ## <Title>
//! id: <slug>
//! status: active | completed | paused | archived
//! target_date: <optional YYYY-MM-DD>
//! target: <optional free text>
//! current: <optional free text>
//!
//! <optional free-form note, any number of lines>
//! ```
//!
//! Each `## <Title>` starts one goal. The `key: value` lines directly under
//! the heading are its metadata; the block ends at the first blank line or
//! the first line that is not `key: value`. Everything after the block, up to
//! the next `##`, is the note. A `note:` metadata line is also accepted and
//! is placed before any body text. Keys are case-insensitive; `target-date`
//! is an alias of `target_date`. Unknown keys are kept in
//! [`Goal::extra`] and written back after the known keys.
//!
//! Without `id:`, the id is [`goal_slug`] of the title. `status` defaults to
//! `active`. [`Goals::render`] always writes `id:` and `status:` so ids stay
//! stable when a title changes, and keeps goals in file order. A missing
//! file and an empty file are both an empty list.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use crate::date::parse_date;
use crate::plan::{Issue, collapse_ws};

/// Lifecycle of a goal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GoalStatus {
    /// Being worked on (the default).
    #[default]
    Active,
    /// Reached.
    Completed,
    /// On hold.
    Paused,
    /// Kept for history only.
    Archived,
}

impl GoalStatus {
    /// Every status, in display order.
    pub const ALL: [GoalStatus; 4] = [
        GoalStatus::Active,
        GoalStatus::Completed,
        GoalStatus::Paused,
        GoalStatus::Archived,
    ];

    /// The Markdown spelling, e.g. `active`.
    pub fn as_str(self) -> &'static str {
        match self {
            GoalStatus::Active => "active",
            GoalStatus::Completed => "completed",
            GoalStatus::Paused => "paused",
            GoalStatus::Archived => "archived",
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

/// One goal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Goal {
    /// Stable slug: `id:` or [`goal_slug`] of the title.
    pub id: String,
    /// Text of the `##` heading.
    pub title: String,
    /// `status:`, default [`GoalStatus::Active`].
    pub status: GoalStatus,
    /// `target_date:` as `YYYY-MM-DD`.
    pub target_date: Option<String>,
    /// `target:`, e.g. `Sub 1:15:00` or `100kg x 5`.
    pub target: Option<String>,
    /// `current:`, e.g. `1:22:00`.
    pub current: Option<String>,
    /// Free-form note; may span several lines.
    pub note: Option<String>,
    /// Unknown `key: value` lines, in file order.
    pub extra: Vec<(String, String)>,
}

/// A parsed `goals.md`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Goals {
    /// Goals in file order.
    pub goals: Vec<Goal>,
    /// Problems that make the file invalid.
    pub errors: Vec<Issue>,
    /// Lines that were ignored or look wrong.
    pub warnings: Vec<Issue>,
}

/// Slug for goal ids: lowercase, each run of characters that are not Unicode
/// letters or digits becomes one `-`, no leading or trailing `-`. Unlike
/// [`crate::routine::slug`], non-ASCII letters are kept, so `减脂 2027`
/// becomes `减脂-2027`.
pub fn goal_slug(title: &str) -> String {
    let mut output = String::new();
    let mut pending_dash = false;
    for ch in title.trim().to_lowercase().chars() {
        if ch.is_alphanumeric() {
            if pending_dash && !output.is_empty() {
                output.push('-');
            }
            output.push(ch);
            pending_dash = false;
        } else {
            pending_dash = true;
        }
    }
    output
}

/// Splits `key: value` when `key` is a metadata key: ASCII letters, digits,
/// `_`, or `-`, starting with a letter. URLs and prose such as `Tip: rest`
/// are not keys unless they fit; callers decide which keys they know.
pub(crate) fn split_meta(line: &str) -> Option<(String, String)> {
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    let mut chars = key.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphabetic()
        || !chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return None;
    }
    Some((key.to_ascii_lowercase(), value.trim().to_string()))
}

pub(crate) fn non_empty(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn canonical_key(key: &str) -> &str {
    match key {
        "target-date" | "targetdate" => "target_date",
        other => other,
    }
}

const GOAL_KEYS: &[&str] = &["id", "status", "target_date", "target", "current", "note"];

/// Checks a goal note before it is written: no line may read as a `#` or
/// `##` heading. Deeper headings and `#tags` are fine. The renderer puts a
/// blank line before the note, so a first line like `Tip: rest` stays note
/// text.
pub fn check_note(note: &str) -> Result<(), String> {
    for line in note.lines() {
        let line = line.trim();
        if matches!(line, "#" | "##") || line.starts_with("# ") || line.starts_with("## ") {
            return Err(format!(
                "note lines must not start with `#` (they would read as a heading): `{}`",
                line
            ));
        }
    }
    Ok(())
}

impl Goals {
    /// Parses `goals.md`. Never fails; problems go to `errors` and `warnings`.
    pub fn parse(source: &str) -> Self {
        let mut doc = Goals::default();
        let mut current: Option<GoalBuilder> = None;
        let mut saw_title = false;
        for (index, raw) in source.lines().enumerate() {
            let line_no = index + 1;
            let line = raw.trim();
            if let Some(heading) = line.strip_prefix("## ") {
                if let Some(builder) = current.take() {
                    builder.finish(&mut doc);
                }
                let title = collapse_ws(heading);
                if title.is_empty() {
                    doc.errors
                        .push(Issue::new(Some(line_no), "goal heading has no title"));
                }
                current = Some(GoalBuilder::new(title, line_no));
                continue;
            }
            if line == "##" {
                doc.errors
                    .push(Issue::new(Some(line_no), "goal heading has no title"));
                if let Some(builder) = current.take() {
                    builder.finish(&mut doc);
                }
                current = Some(GoalBuilder::new(String::new(), line_no));
                continue;
            }
            if line.starts_with("# ") && current.is_none() && !saw_title {
                saw_title = true;
                continue;
            }
            match current.as_mut() {
                None => {
                    if !(line.is_empty() || line == "---") {
                        doc.warnings.push(Issue::new(
                            Some(line_no),
                            format!("line before the first ## goal is ignored: {line}"),
                        ));
                    }
                }
                Some(builder) => builder.line(raw, line_no, &mut doc),
            }
        }
        if let Some(builder) = current.take() {
            builder.finish(&mut doc);
        }
        let mut seen: Vec<&str> = Vec::new();
        let mut duplicates = Vec::new();
        for goal in &doc.goals {
            if !goal.id.is_empty() {
                if seen.contains(&goal.id.as_str()) {
                    duplicates.push(goal.id.clone());
                } else {
                    seen.push(&goal.id);
                }
            }
        }
        for id in duplicates {
            doc.errors
                .push(Issue::new(None, format!("duplicate goal id `{id}`")));
        }
        doc
    }

    /// Reads and parses `path`. A missing file is an empty list.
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

    /// Renders the canonical form. `parse(render(x)).goals == x.goals` for
    /// goals that pass [`check_goal`].
    pub fn render(&self) -> String {
        render_goals(&self.goals)
    }

    /// Finds a goal by exact id, then by [`goal_slug`] of `query`, then by
    /// title ignoring case and whitespace.
    pub fn find(&self, query: &str) -> Option<&Goal> {
        find_index(&self.goals, query).map(|index| &self.goals[index])
    }

    /// Index of the goal [`Goals::find`] would return.
    pub fn position(&self, query: &str) -> Option<usize> {
        find_index(&self.goals, query)
    }

    /// Goals with `status`, or all goals when `None`.
    pub fn with_status(&self, status: Option<GoalStatus>) -> Vec<&Goal> {
        self.goals
            .iter()
            .filter(|goal| status.is_none_or(|status| goal.status == status))
            .collect()
    }

    /// Ids of all goals, in file order.
    pub fn ids(&self) -> Vec<String> {
        self.goals.iter().map(|goal| goal.id.clone()).collect()
    }
}

fn find_index(goals: &[Goal], query: &str) -> Option<usize> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let slug = goal_slug(query);
    let title = collapse_ws(query).to_lowercase();
    goals
        .iter()
        .position(|goal| goal.id == query)
        .or_else(|| {
            (!slug.is_empty())
                .then(|| goals.iter().position(|goal| goal.id == slug))
                .flatten()
        })
        .or_else(|| {
            goals
                .iter()
                .position(|goal| goal.title.to_lowercase() == title)
        })
}

/// Validates one goal for writing; returns every problem found.
pub fn check_goal(goal: &Goal) -> Vec<String> {
    let mut problems = Vec::new();
    if goal.title.trim().is_empty() {
        problems.push("title must not be empty".to_string());
    }
    if goal.title.contains(['\n', '\r']) {
        problems.push("title must be a single line".to_string());
    }
    if goal.id.is_empty() {
        problems.push(format!(
            "goal `{}` needs an id with at least one letter or digit",
            goal.title
        ));
    } else if goal_slug(&goal.id) != goal.id {
        problems.push(format!(
            "id `{}` must be a lowercase slug such as `{}`",
            goal.id,
            goal_slug(&goal.id)
        ));
    }
    if let Some(date) = &goal.target_date
        && parse_date(date).is_none()
    {
        problems.push(format!("target_date must be YYYY-MM-DD, got `{date}`"));
    }
    for (field, value) in [("target", &goal.target), ("current", &goal.current)] {
        if value.as_deref().is_some_and(|v| v.contains(['\n', '\r'])) {
            problems.push(format!("{field} must be a single line"));
        }
    }
    if let Some(note) = &goal.note
        && let Err(message) = check_note(note)
    {
        problems.push(message);
    }
    problems
}

/// Renders `goals` in the canonical `goals.md` form.
pub fn render_goals(goals: &[Goal]) -> String {
    let mut out = String::from("# Goals\n");
    for goal in goals {
        let _ = write!(out, "\n## {}\n", goal.title);
        let _ = writeln!(out, "id: {}", goal.id);
        let _ = writeln!(out, "status: {}", goal.status.as_str());
        if let Some(date) = &goal.target_date {
            let _ = writeln!(out, "target_date: {date}");
        }
        if let Some(target) = &goal.target {
            let _ = writeln!(out, "target: {target}");
        }
        if let Some(current) = &goal.current {
            let _ = writeln!(out, "current: {current}");
        }
        for (key, value) in &goal.extra {
            let _ = writeln!(out, "{key}: {value}");
        }
        if let Some(note) = &goal.note {
            out.push('\n');
            for line in note.lines() {
                let _ = writeln!(out, "{}", line.trim_end());
            }
        }
    }
    out
}

struct GoalBuilder {
    goal: Goal,
    heading_line: usize,
    explicit_id: bool,
    in_meta: bool,
    meta_note: Option<String>,
    body: Vec<String>,
}

impl GoalBuilder {
    fn new(title: String, heading_line: usize) -> Self {
        Self {
            goal: Goal {
                title,
                ..Goal::default()
            },
            heading_line,
            explicit_id: false,
            in_meta: true,
            meta_note: None,
            body: Vec::new(),
        }
    }

    fn line(&mut self, raw: &str, line_no: usize, doc: &mut Goals) {
        let line = raw.trim();
        if self.in_meta {
            if line.is_empty() {
                self.in_meta = false;
                return;
            }
            if let Some((key, value)) = split_meta(line) {
                self.meta(canonical_key(&key), value, line_no, doc);
                return;
            }
            self.in_meta = false;
        }
        if line.starts_with("# ") {
            doc.warnings.push(Issue::new(
                Some(line_no),
                format!("# heading inside a goal is ignored: {line}"),
            ));
            return;
        }
        self.body.push(raw.trim_end().to_string());
    }

    fn meta(&mut self, key: &str, value: String, line_no: usize, doc: &mut Goals) {
        if GOAL_KEYS.contains(&key) && key != "note" {
            let repeated = match key {
                "id" => self.explicit_id,
                "target_date" => self.goal.target_date.is_some(),
                "target" => self.goal.target.is_some(),
                "current" => self.goal.current.is_some(),
                _ => false,
            };
            if repeated {
                doc.warnings.push(Issue::new(
                    Some(line_no),
                    format!("repeated `{key}:`; the last value wins"),
                ));
            }
        }
        match key {
            "id" => {
                self.explicit_id = true;
                let slug = goal_slug(&value);
                if value.is_empty() {
                    doc.errors.push(Issue::new(Some(line_no), "empty id"));
                } else if slug != value {
                    doc.errors.push(Issue::new(
                        Some(line_no),
                        format!("id `{value}` must be a lowercase slug such as `{slug}`"),
                    ));
                }
                self.goal.id = value;
            }
            "status" => match GoalStatus::parse(&value) {
                Some(status) => self.goal.status = status,
                None if value.is_empty() => {}
                None => doc.errors.push(Issue::new(
                    Some(line_no),
                    format!("status must be active, completed, paused, or archived, got `{value}`"),
                )),
            },
            "target_date" => {
                if value.is_empty() {
                    self.goal.target_date = None;
                } else if parse_date(&value).is_none() {
                    doc.errors.push(Issue::new(
                        Some(line_no),
                        format!("target_date must be YYYY-MM-DD, got `{value}`"),
                    ));
                } else {
                    self.goal.target_date = Some(value);
                }
            }
            "target" => self.goal.target = non_empty(&value),
            "current" => self.goal.current = non_empty(&value),
            "note" => {
                if let Some(value) = non_empty(&value) {
                    self.meta_note = Some(match self.meta_note.take() {
                        Some(previous) => format!("{previous}\n{value}"),
                        None => value,
                    });
                }
            }
            other => self.goal.extra.push((other.to_string(), value)),
        }
    }

    fn finish(mut self, doc: &mut Goals) {
        if !self.explicit_id {
            self.goal.id = goal_slug(&self.goal.title);
            if self.goal.id.is_empty() && !self.goal.title.is_empty() {
                doc.errors.push(Issue::new(
                    Some(self.heading_line),
                    format!(
                        "goal `{}` needs an `id:` because its title has no letters or digits",
                        self.goal.title
                    ),
                ));
            }
        }
        while self.body.first().is_some_and(|line| line.trim().is_empty()) {
            self.body.remove(0);
        }
        while self.body.last().is_some_and(|line| line.trim().is_empty()) {
            self.body.pop();
        }
        // Collapse runs of blank lines so rendering is stable.
        let mut body: Vec<String> = Vec::new();
        for line in self.body {
            if line.trim().is_empty() && body.last().is_some_and(|l| l.is_empty()) {
                continue;
            }
            body.push(if line.trim().is_empty() {
                String::new()
            } else {
                line
            });
        }
        let body = (!body.is_empty()).then(|| body.join("\n"));
        self.goal.note = match (self.meta_note, body) {
            (Some(meta), Some(body)) => Some(format!("{meta}\n\n{body}")),
            (meta, body) => meta.or(body),
        };
        doc.goals.push(self.goal);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Goals

## Half Marathon Sub 1:15
id: half-marathon-sub-1-15
status: active
target_date: 2027-03-15
target: Sub 1:15:00
current: 1:22:00

Build mileage first.
Long run on Sundays.

## 卧推 100kg
id: 卧推-100kg
status: paused
target: 100kg x 5
current: 85kg x 5
";

    #[test]
    fn parses_the_documented_format() {
        let goals = Goals::parse(SAMPLE);
        assert!(goals.errors.is_empty(), "{:?}", goals.errors);
        assert!(goals.warnings.is_empty(), "{:?}", goals.warnings);
        assert_eq!(goals.goals.len(), 2);
        let half = &goals.goals[0];
        assert_eq!(half.id, "half-marathon-sub-1-15");
        assert_eq!(half.title, "Half Marathon Sub 1:15");
        assert_eq!(half.status, GoalStatus::Active);
        assert_eq!(half.target_date.as_deref(), Some("2027-03-15"));
        assert_eq!(half.target.as_deref(), Some("Sub 1:15:00"));
        assert_eq!(half.current.as_deref(), Some("1:22:00"));
        assert_eq!(
            half.note.as_deref(),
            Some("Build mileage first.\nLong run on Sundays.")
        );
        let bench = &goals.goals[1];
        assert_eq!(bench.id, "卧推-100kg");
        assert_eq!(bench.status, GoalStatus::Paused);
        assert_eq!(bench.note, None);
    }

    #[test]
    fn render_round_trips() {
        let goals = Goals::parse(SAMPLE);
        assert_eq!(goals.render(), SAMPLE);
        assert_eq!(Goals::parse(&goals.render()), goals);
    }

    #[test]
    fn defaults_and_derived_ids() {
        let goals = Goals::parse("## 减脂 到 70kg\n\n## Deadlift 200\nnote: pull from the floor\n");
        assert!(goals.errors.is_empty(), "{:?}", goals.errors);
        assert_eq!(goals.goals[0].id, "减脂-到-70kg");
        assert_eq!(goals.goals[0].status, GoalStatus::Active);
        assert_eq!(goals.goals[1].id, "deadlift-200");
        assert_eq!(goals.goals[1].note.as_deref(), Some("pull from the floor"));
        let rendered = goals.render();
        assert_eq!(
            rendered,
            "# Goals\n\n## 减脂 到 70kg\nid: 减脂-到-70kg\nstatus: active\n\n## Deadlift 200\nid: deadlift-200\nstatus: active\n\npull from the floor\n"
        );
        assert_eq!(Goals::parse(&rendered).goals, goals.goals);
    }

    #[test]
    fn unknown_keys_are_preserved_and_notes_keep_inner_blank_lines() {
        let src = "# Goals\n\n## Squat\nStatus: Completed\npriority: high\ntarget-date: 2026-12-31\n\nTip: brace hard\n\n\nsecond paragraph\n";
        let goals = Goals::parse(src);
        assert!(goals.errors.is_empty(), "{:?}", goals.errors);
        let squat = &goals.goals[0];
        assert_eq!(squat.status, GoalStatus::Completed);
        assert_eq!(squat.target_date.as_deref(), Some("2026-12-31"));
        assert_eq!(squat.extra, vec![("priority".into(), "high".into())]);
        assert_eq!(
            squat.note.as_deref(),
            Some("Tip: brace hard\n\nsecond paragraph")
        );
        let again = Goals::parse(&goals.render());
        assert_eq!(again.goals, goals.goals);
        assert_eq!(again.render(), goals.render());
    }

    #[test]
    fn reports_errors_and_warnings() {
        let goals = Goals::parse(
            "stray\n# Goals\n## A\nid: Bad Id\nstatus: done\ntarget_date: 2026-02-30\n## a\n## !!!\n##\n",
        );
        let errors: Vec<_> = goals.errors.iter().map(|e| e.message.as_str()).collect();
        assert!(
            errors.iter().any(|m| m.contains("lowercase slug")),
            "{errors:?}"
        );
        assert!(errors.iter().any(|m| m.contains("status must be")));
        assert!(errors.iter().any(|m| m.contains("target_date")));
        assert!(errors.iter().any(|m| m.contains("needs an `id:`")));
        assert!(errors.iter().any(|m| m.contains("no title")));
        assert_eq!(goals.warnings.len(), 1);
        assert_eq!(goals.warnings[0].line, Some(1));

        let dup = Goals::parse("## A\n## a\n");
        assert_eq!(dup.errors.len(), 1);
        assert!(dup.errors[0].message.contains("duplicate goal id `a`"));
    }

    #[test]
    fn empty_and_missing_files_are_empty_lists() {
        assert_eq!(Goals::parse(""), Goals::default());
        assert_eq!(Goals::parse("# Goals\n").goals, Vec::<Goal>::new());
        let missing = std::env::temp_dir().join("syntax-goals-does-not-exist/goals.md");
        assert_eq!(Goals::read(&missing).unwrap(), Goals::default());
        assert_eq!(render_goals(&[]), "# Goals\n");
    }

    #[test]
    fn find_and_filter() {
        let goals = Goals::parse(SAMPLE);
        assert_eq!(
            goals.find("half-marathon-sub-1-15").unwrap().title,
            "Half Marathon Sub 1:15"
        );
        assert_eq!(
            goals.find("Half Marathon SUB 1:15").unwrap().id,
            "half-marathon-sub-1-15"
        );
        assert_eq!(goals.find("卧推 100KG").unwrap().id, "卧推-100kg");
        assert!(goals.find("nope").is_none());
        assert!(goals.find("  ").is_none());
        assert_eq!(goals.with_status(Some(GoalStatus::Paused)).len(), 1);
        assert_eq!(goals.with_status(None).len(), 2);
    }

    #[test]
    fn slug_and_checks() {
        assert_eq!(
            goal_slug("  Half Marathon: Sub 1:15! "),
            "half-marathon-sub-1-15"
        );
        assert_eq!(goal_slug("减脂 2027"), "减脂-2027");
        assert_eq!(goal_slug("!!!"), "");
        assert_eq!(GoalStatus::parse(" PAUSED "), Some(GoalStatus::Paused));
        assert_eq!(GoalStatus::parse("done"), None);

        let mut goal = Goal {
            id: "x".into(),
            title: "X".into(),
            ..Goal::default()
        };
        assert!(check_goal(&goal).is_empty());
        goal.note = Some("ok\n## not a heading".into());
        goal.target_date = Some("2026-13-01".into());
        goal.id = "X".into();
        assert_eq!(check_goal(&goal).len(), 3);
    }
}
