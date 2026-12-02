//! Plan documents: `next.md` and `programs/*.md`.
//!
//! ```text
//! # <Title>
//!
//! note: <optional>
//! scheduled: <optional YYYY-MM-DD>
//!
//! ## Exercises
//! - <Exercise Name>
//! - <Exercise Name> | <Target>
//! ```
//!
//! Set lines in `.workout.md` use `-` items too, so the workout grammar in
//! this crate reads these items as unparsed sets. This module reads plans
//! separately from workouts.

use crate::date::parse_date;

/// One `- Name` or `- Name | Target` item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanExercise {
    /// Exercise name with whitespace collapsed.
    pub name: String,
    /// Free-text target after `|`, e.g. `5x5 @ 100kg`.
    pub target: Option<String>,
}

/// A parse error or warning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    /// 1-based line number; `None` for document-level issues.
    pub line: Option<usize>,
    /// Human-readable description.
    pub message: String,
}

impl Issue {
    /// Creates an issue.
    pub fn new(line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

/// A parsed plan document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Text of the first `#` heading.
    pub title: Option<String>,
    /// `note:` value.
    pub note: Option<String>,
    /// `scheduled:` value, validated as `YYYY-MM-DD`.
    pub scheduled: Option<String>,
    /// Items under `## Exercises`, in order.
    pub exercises: Vec<PlanExercise>,
    /// Whether a `## Exercises` heading was seen.
    pub has_exercises_section: bool,
    /// Problems that make the plan invalid.
    pub errors: Vec<Issue>,
    /// Lines that were ignored.
    pub warnings: Vec<Issue>,
}

impl Plan {
    /// Parses a plan. Never fails; problems go to `errors` and `warnings`.
    pub fn parse(source: &str) -> Self {
        let mut plan = Plan::default();
        // None: before any `##`; Some(true): inside `## Exercises`.
        let mut section: Option<bool> = None;
        for (index, raw) in source.lines().enumerate() {
            let line_no = index + 1;
            let line = raw.trim();
            if line.is_empty() || line == "---" || line == "*syntax*" {
                continue;
            }
            if let Some(title) = line.strip_prefix("# ") {
                if plan.title.is_some() {
                    plan.warnings
                        .push(Issue::new(Some(line_no), "additional # heading is ignored"));
                } else if title.trim().is_empty() {
                    plan.errors.push(Issue::new(Some(line_no), "empty title"));
                } else {
                    plan.title = Some(title.trim().to_string());
                }
                continue;
            }
            if let Some(heading) = line
                .strip_prefix("## ")
                .or_else(|| line.strip_prefix("### "))
            {
                let is_exercises = heading.trim().eq_ignore_ascii_case("exercises");
                if is_exercises {
                    if plan.has_exercises_section {
                        plan.warnings.push(Issue::new(
                            Some(line_no),
                            "repeated ## Exercises section; items are appended",
                        ));
                    }
                    plan.has_exercises_section = true;
                }
                section = Some(is_exercises);
                continue;
            }
            match section {
                None => {
                    if let Some((key, value)) = line.split_once(':') {
                        let key = key.trim();
                        let value = value.trim();
                        match key.to_ascii_lowercase().as_str() {
                            "note" => plan.note = non_empty(value),
                            "scheduled" => {
                                if value.is_empty() {
                                    // An empty value is the same as no date.
                                } else if parse_date(value).is_none() {
                                    plan.errors.push(Issue::new(
                                        Some(line_no),
                                        format!("scheduled must be YYYY-MM-DD, got `{value}`"),
                                    ));
                                } else {
                                    plan.scheduled = Some(value.to_string());
                                }
                            }
                            _ => {}
                        }
                    } else {
                        plan.warnings.push(Issue::new(
                            Some(line_no),
                            format!("unrecognized line before ## Exercises: {line}"),
                        ));
                    }
                }
                Some(true) => match line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
                    Some(item) => match parse_spec(item) {
                        Ok(exercise) => plan.exercises.push(exercise),
                        Err(message) => plan.errors.push(Issue::new(Some(line_no), message)),
                    },
                    None if line == "-" => plan
                        .errors
                        .push(Issue::new(Some(line_no), "empty exercise item")),
                    None => plan.warnings.push(Issue::new(
                        Some(line_no),
                        format!("non-list line in ## Exercises is ignored: {line}"),
                    )),
                },
                Some(false) => {}
            }
        }
        if plan.title.is_none() {
            plan.errors.push(Issue::new(None, "missing # title"));
        }
        if !plan.has_exercises_section {
            plan.errors
                .push(Issue::new(None, "missing ## Exercises section"));
        } else if plan.exercises.is_empty() {
            plan.errors
                .push(Issue::new(None, "## Exercises has no exercise items"));
        }
        plan
    }

    /// Renders the canonical `next.md` form.
    pub fn render(&self) -> String {
        let mut out = format!("# {}\n\n", self.title.as_deref().unwrap_or("Next"));
        let mut meta = false;
        if let Some(note) = &self.note {
            out.push_str(&format!("note: {note}\n"));
            meta = true;
        }
        if let Some(scheduled) = &self.scheduled {
            out.push_str(&format!("scheduled: {scheduled}\n"));
            meta = true;
        }
        if meta {
            out.push('\n');
        }
        render_exercises(&mut out, &self.exercises);
        out
    }
}

pub(crate) fn render_exercises(out: &mut String, exercises: &[PlanExercise]) {
    out.push_str("## Exercises\n");
    for exercise in exercises {
        match &exercise.target {
            Some(target) => out.push_str(&format!("- {} | {target}\n", exercise.name)),
            None => out.push_str(&format!("- {}\n", exercise.name)),
        }
    }
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

/// Parses `Name` or `Name | Target`.
pub fn parse_spec(spec: &str) -> Result<PlanExercise, String> {
    if spec.contains(['\n', '\r']) {
        return Err("exercise spec must be a single line".into());
    }
    let (name, target) = match spec.split_once('|') {
        Some((name, target)) => (name.trim(), non_empty(target.trim())),
        None => (spec.trim(), None),
    };
    if name.is_empty() {
        return Err(format!("exercise name is empty in `{}`", spec.trim()));
    }
    if target.as_deref().is_some_and(|target| target.contains('|')) {
        return Err(format!(
            "exercise spec has more than one `|`: `{}`",
            spec.trim()
        ));
    }
    Ok(PlanExercise {
        name: collapse_ws(name),
        target,
    })
}

/// Trims and collapses each whitespace run to one space.
pub fn collapse_ws(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Leg Day\n\nnote: go heavy\nscheduled: 2026-12-01\n\n## Exercises\n- Back Squat | 5x5 @ 100kg\n- Romanian Deadlift\n";

    #[test]
    fn parses_the_documented_format() {
        let plan = Plan::parse(SAMPLE);
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);
        assert_eq!(plan.title.as_deref(), Some("Leg Day"));
        assert_eq!(plan.note.as_deref(), Some("go heavy"));
        assert_eq!(plan.scheduled.as_deref(), Some("2026-12-01"));
        assert_eq!(
            plan.exercises,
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
    }

    #[test]
    fn render_round_trips() {
        let plan = Plan::parse(SAMPLE);
        assert_eq!(plan.render(), SAMPLE);
        assert_eq!(Plan::parse(&plan.render()), plan);
    }

    #[test]
    fn render_without_metadata_has_single_blank_line() {
        let plan = Plan {
            title: Some("Pull".into()),
            exercises: vec![PlanExercise {
                name: "Row".into(),
                target: None,
            }],
            ..Plan::default()
        };
        assert_eq!(plan.render(), "# Pull\n\n## Exercises\n- Row\n");
    }

    #[test]
    fn program_with_targets_section_only_reads_exercises() {
        let src = "# Sample Push Session\n\n## Targets\n- chest: 100\n\n## Exercises\n- Bench Press\n- Overhead Press\n";
        let plan = Plan::parse(src);
        assert!(plan.errors.is_empty());
        let names: Vec<_> = plan.exercises.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Bench Press", "Overhead Press"]);
    }

    #[test]
    fn reports_errors() {
        let plan = Plan::parse("note: x\nscheduled: 2026-02-30\n");
        let messages: Vec<_> = plan.errors.iter().map(|e| e.message.as_str()).collect();
        assert!(messages.iter().any(|m| m.contains("scheduled")));
        assert!(messages.contains(&"missing # title"));
        assert!(messages.contains(&"missing ## Exercises section"));

        let plan = Plan::parse("# T\n\n## Exercises\n- | 5x5\n");
        assert!(plan.errors[0].message.contains("empty"));
        assert_eq!(plan.errors[0].line, Some(4));
    }

    #[test]
    fn spec_parsing() {
        assert_eq!(
            parse_spec("  bench   press |  3x5 ").unwrap(),
            PlanExercise {
                name: "bench press".into(),
                target: Some("3x5".into())
            }
        );
        assert_eq!(parse_spec("Row |").unwrap().target, None);
        assert!(parse_spec(" | x").is_err());
        assert!(parse_spec("a | b | c").is_err());
        assert!(parse_spec("a\nb").is_err());
    }
}
