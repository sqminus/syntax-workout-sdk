//! Canonical JSONL report shared with the Swift comparison executable.
//!
//! Each case is one JSON object. Keys are emitted in the order below. Strings
//! use serde_json's escaping. Finite floats are the 16 lowercase hex digits of
//! their IEEE-754 bits, so Swift can format `Double.bitPattern` the same way
//! without a decimal-rendering mismatch.
//!
//! Success:
//! `case`, `status` ("ok"), `editability` ("editable"|"read_only"),
//! `formatted`, `diagnostics`, `heading`, `metadata`, `exercises`,
//! `candidate_markdown` (null for parse).
//! Plan and routine successes contain `case`, `status`, and `plan` or `routine`.
//! Goal and schedule successes contain `case`, `status`, and one of `goals`
//! (`goals`, `errors`, `warnings`), `schedule` (`entries`, `errors`,
//! `warnings`), `written` (`markdown`), `query` (`entries`), or `next`
//! (`entry`). A goal is `id`, `title`, `status`, `target_date`, `target`,
//! `current`, `note`, `extra`; an entry is `date`, `title`, `routine`,
//! `goal`, `status`, `note`, `exercises`, `extra`; an issue is `line`,
//! `message`.
//!
//! Error:
//! `case`, `status` ("error"), `kind`
//! ("unsupported_syntax"|"validation"|"internal_failure"), `code` (null when
//! the kind has none), `message`, `diagnostics`.
//!
//! A diagnostic is `line`, `construct`, `message`. A heading is `date`,
//! `title`. Metadata is `key`, `value`. An exercise is `index`, `level`,
//! `raw_heading`, `name`, `sets`. A set is `index`, `raw`, `warmup`, `note`,
//! `rpe`, `body`. Load body is `kind` "load", `weight`, `unit`
//! ("kg"|"lbs"|"bodyweight"), `unit_explicit`, `reps`. Other bodies use
//! `kind` "timed"|"distance"|"cardio"|"labeled" and their string fields
//! (`duration`, `distance`, `label`, `value`). Cardio also has `load`: null,
//! or an object `weight` (f64 bits) and `unit` ("kg"|"lbs"). `label` is
//! "distance"|"pace"|"target"|"time"|"duration".

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::{
    ApplyResult, BoundaryError, DocumentView, ExerciseRecord, GoalRecord, GoalStatusView,
    HeadingEdit, IssueRecord, MassUnitSpec, MetadataRecord, ScheduleEntryRecord,
    ScheduleStatusView, SetBodyView, SetLabelView, SetRecord, SetSpec, SetUnitView, WorkoutCommand,
    apply_command, edit_heading, f64_bits, next_planned_entry, parse_document,
    probe_panic_is_internal, query_schedule, read_goals, read_plan, read_schedule, write_goals,
    write_routine, write_schedule,
};

pub fn comparison_report(repo_root: &Path) -> Result<String, String> {
    let cases_path = repo_root.join("bindings/swift/fixtures/cases.json");
    let text = fs::read_to_string(&cases_path)
        .map_err(|err| format!("read {}: {err}", cases_path.display()))?;
    let cases: Vec<Value> = serde_json::from_str(&text)
        .map_err(|err| format!("parse {}: {err}", cases_path.display()))?;
    let mut lines = Vec::with_capacity(cases.len());
    for case in &cases {
        let name = case
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| "case is missing name".to_string())?;
        lines.push(render_case(repo_root, name, case).map_err(|err| format!("{name}: {err}"))?);
    }
    let mut report = lines.join("\n");
    report.push('\n');
    Ok(report)
}

fn render_case(repo_root: &Path, name: &str, case: &Value) -> Result<String, String> {
    let op = case
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| "case is missing op".to_string())?;
    if op == "probe_panic" {
        return Ok(match probe_panic_is_internal() {
            Ok(()) => error_line(
                name,
                &BoundaryError::InternalFailure {
                    message: "probe returned Ok".into(),
                },
            ),
            Err(error) => error_line(name, &error),
        });
    }
    if op == "write_routine" {
        let title = required_string(case, "title")?;
        return Ok(match write_routine(title, names(case)?) {
            Ok(routine) => json!({
                "case": name, "status": "ok", "routine": {
                    "slug": routine.slug, "markdown": routine.markdown,
                }
            })
            .to_string(),
            Err(error) => error_line(name, &error),
        });
    }
    let markdown = case_markdown(repo_root, case)?;
    if op == "read_plan" {
        let plan = read_plan(markdown);
        let exercises: Vec<_> = plan
            .exercises
            .into_iter()
            .map(|exercise| json!({ "name": exercise.name, "target": exercise.target }))
            .collect();
        return Ok(json!({
            "case": name, "status": "ok", "plan": {
                "title": plan.title, "note": plan.note, "scheduled": plan.scheduled,
                "exercises": exercises,
            }
        })
        .to_string());
    }
    if let Some(line) = render_planning_case(name, op, case, markdown.clone())? {
        return Ok(line);
    }
    let result = match op {
        "parse" => parse_document(markdown).map(Outcome::Parsed),
        "add_set" => apply_command(
            markdown,
            WorkoutCommand::AddSet {
                exercise_index: required_u32(case, "exercise_index")?,
                draft: set_from_json(case.get("set").ok_or("add_set needs set")?)?,
            },
        )
        .map(Outcome::Applied),
        "start_workout" => apply_command(
            markdown,
            WorkoutCommand::StartWorkout {
                title: optional_string(case.get("title"))?,
                date: optional_string(case.get("date"))?,
            },
        )
        .map(Outcome::Applied),
        "edit_set" => apply_command(
            markdown,
            WorkoutCommand::EditSet {
                exercise_index: required_u32(case, "exercise_index")?,
                set_index: required_u32(case, "set_index")?,
                draft: set_from_json(case.get("set").ok_or("edit_set needs set")?)?,
            },
        )
        .map(Outcome::Applied),
        "delete_set" => apply_command(
            markdown,
            WorkoutCommand::DeleteSet {
                exercise_index: required_u32(case, "exercise_index")?,
                set_index: required_u32(case, "set_index")?,
            },
        )
        .map(Outcome::Applied),
        "finish_workout" => {
            apply_command(markdown, WorkoutCommand::FinishWorkout).map(Outcome::Applied)
        }
        other => edit_heading(markdown, heading_edit(other, case)?).map(Outcome::Applied),
    };
    Ok(match result {
        Ok(Outcome::Parsed(view)) => success_line(name, &view, None),
        Ok(Outcome::Applied(applied)) => {
            success_line(name, &applied.view, Some(applied.candidate_markdown))
        }
        Err(error) => error_line(name, &error),
    })
}

fn heading_edit(op: &str, case: &Value) -> Result<HeadingEdit, String> {
    Ok(match op {
        "append_exercises" => HeadingEdit::AppendExercises {
            names: names(case)?,
        },
        "rename_exercise" => HeadingEdit::RenameExercise {
            exercise_index: required_u32(case, "exercise_index")?,
            name: required_string(case, "exercise_name")?,
        },
        "remove_empty_exercise" => HeadingEdit::RemoveEmptyExercise {
            exercise_index: required_u32(case, "exercise_index")?,
        },
        "rename_workout" => HeadingEdit::RenameWorkout {
            title: required_string(case, "title")?,
        },
        "set_duration" => HeadingEdit::SetDuration {
            seconds: required_u32(case, "seconds")?,
        },
        other => return Err(format!("unknown op {other}")),
    })
}

fn names(case: &Value) -> Result<Vec<String>, String> {
    case.get("names")
        .and_then(Value::as_array)
        .ok_or("names must be an array")?
        .iter()
        .map(|value| optional_string(Some(value))?.ok_or_else(|| "expected name".into()))
        .collect()
}

fn required_string(case: &Value, key: &str) -> Result<String, String> {
    optional_string(case.get(key))?.ok_or_else(|| format!("{key} must be a string"))
}

enum Outcome {
    Parsed(DocumentView),
    Applied(ApplyResult),
}

fn render_planning_case(
    name: &str,
    op: &str,
    case: &Value,
    markdown: String,
) -> Result<Option<String>, String> {
    let ok =
        |key: &str, value: Value| json!({ "case": name, "status": "ok", key: value }).to_string();
    let written = |result: Result<String, BoundaryError>| match result {
        Ok(markdown) => ok("written", json!({ "markdown": markdown })),
        Err(error) => error_line(name, &error),
    };
    Ok(Some(match op {
        "read_goals" => {
            let view = read_goals(markdown);
            ok(
                "goals",
                json!({
                    "goals": view.goals.iter().map(goal_json).collect::<Vec<_>>(),
                    "errors": issues_json(&view.errors),
                    "warnings": issues_json(&view.warnings),
                }),
            )
        }
        "read_schedule" => {
            let view = read_schedule(markdown);
            ok(
                "schedule",
                json!({
                    "entries": view.entries.iter().map(entry_json).collect::<Vec<_>>(),
                    "errors": issues_json(&view.errors),
                    "warnings": issues_json(&view.warnings),
                }),
            )
        }
        "write_goals_round_trip" => written(write_goals(read_goals(markdown).goals)),
        "write_schedule_round_trip" => written(write_schedule(read_schedule(markdown).entries)),
        "query_schedule" => match query_schedule(
            markdown,
            optional_string(case.get("from"))?,
            optional_string(case.get("to"))?,
        ) {
            Ok(entries) => ok(
                "query",
                json!({ "entries": entries.iter().map(entry_json).collect::<Vec<_>>() }),
            ),
            Err(error) => error_line(name, &error),
        },
        "next_planned_entry" => {
            match next_planned_entry(markdown, required_string(case, "on_or_after")?) {
                Ok(entry) => ok("next", json!({ "entry": entry.as_ref().map(entry_json) })),
                Err(error) => error_line(name, &error),
            }
        }
        _ => return Ok(None),
    }))
}

fn issues_json(issues: &[IssueRecord]) -> Vec<Value> {
    issues
        .iter()
        .map(|issue| json!({ "line": issue.line, "message": issue.message }))
        .collect()
}

fn extra_json(extra: &[MetadataRecord]) -> Vec<Value> {
    extra
        .iter()
        .map(|record| json!({ "key": record.key, "value": record.value }))
        .collect()
}

fn goal_json(goal: &GoalRecord) -> Value {
    let status = match goal.status {
        GoalStatusView::Active => "active",
        GoalStatusView::Completed => "completed",
        GoalStatusView::Paused => "paused",
        GoalStatusView::Archived => "archived",
    };
    json!({
        "id": goal.id, "title": goal.title, "status": status,
        "target_date": goal.target_date, "target": goal.target, "current": goal.current,
        "note": goal.note, "extra": extra_json(&goal.extra),
    })
}

fn entry_json(entry: &ScheduleEntryRecord) -> Value {
    let status = match entry.status {
        ScheduleStatusView::Planned => "planned",
        ScheduleStatusView::Completed => "completed",
        ScheduleStatusView::Skipped => "skipped",
    };
    json!({
        "id": entry.id, "start": entry.start, "duration": entry.duration,
        "date": entry.date, "title": entry.title, "routine": entry.routine, "goal": entry.goal,
        "status": status, "note": entry.note,
        "exercises": entry.exercises.iter()
            .map(|exercise| json!({ "name": exercise.name, "target": exercise.target }))
            .collect::<Vec<_>>(),
        "extra": extra_json(&entry.extra),
    })
}

fn case_markdown(repo_root: &Path, case: &Value) -> Result<String, String> {
    if let Some(inline) = case.get("markdown").and_then(Value::as_str) {
        return Ok(inline.to_string());
    }
    let Some(relative) = case.get("markdown_file").and_then(Value::as_str) else {
        return Err("case needs markdown or markdown_file".into());
    };
    let path = repo_root.join(relative);
    fs::read_to_string(&path).map_err(|err| format!("read {}: {err}", path.display()))
}

fn set_from_json(value: &Value) -> Result<SetSpec, String> {
    let Some(obj) = value.as_object() else {
        return Err("set must be an object".into());
    };
    let unit = match obj.get("unit").filter(|value| !value.is_null()) {
        None => None,
        Some(Value::String(unit)) if unit == "kg" => Some(MassUnitSpec::Kg),
        Some(Value::String(unit)) if unit == "lbs" => Some(MassUnitSpec::Lbs),
        Some(other) => return Err(format!("unknown unit {other}")),
    };
    Ok(SetSpec {
        weight: optional_f64(obj.get("weight"))?,
        unit,
        bodyweight: obj
            .get("bodyweight")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        reps: optional_u32(obj.get("reps"))?,
        rpe: optional_f64(obj.get("rpe"))?,
        warmup: obj.get("warmup").and_then(Value::as_bool).unwrap_or(false),
        note: optional_string(obj.get("note"))?,
        duration: optional_string(obj.get("duration"))?,
        distance: optional_string(obj.get("distance"))?,
    })
}

fn required_u32(case: &Value, key: &str) -> Result<u32, String> {
    case.get(key)
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .ok_or_else(|| format!("{key} must be a u32"))
}

fn optional_string(value: Option<&Value>) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err("expected string".into()),
    }
}

fn optional_f64(value: Option<&Value>) -> Result<Option<f64>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_f64()
            .map(Some)
            .ok_or_else(|| "number does not fit in f64".into()),
        Some(_) => Err("expected number".into()),
    }
}

fn optional_u32(value: Option<&Value>) -> Result<Option<u32>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => {
            let Some(value) = number.as_u64() else {
                return Err("expected u32".into());
            };
            u32::try_from(value)
                .map(Some)
                .map_err(|_| "expected u32".into())
        }
        Some(_) => Err("expected u32".into()),
    }
}

fn success_line(name: &str, view: &DocumentView, candidate: Option<String>) -> String {
    let mut out = String::from("{");
    push_key(&mut out, "case");
    push_string(&mut out, name);
    push_key(&mut out, "status");
    push_string(&mut out, "ok");
    push_key(&mut out, "editability");
    push_string(
        &mut out,
        match view.editability {
            crate::EditabilityView::Editable => "editable",
            crate::EditabilityView::ReadOnly => "read_only",
        },
    );
    push_key(&mut out, "formatted");
    push_string(&mut out, &view.formatted);
    push_key(&mut out, "diagnostics");
    push_diagnostics(&mut out, &view.diagnostics);
    push_key(&mut out, "heading");
    match &view.heading {
        None => out.push_str("null"),
        Some(heading) => {
            out.push('{');
            push_key(&mut out, "date");
            push_opt_string(&mut out, heading.date.as_deref());
            push_key(&mut out, "title");
            push_string(&mut out, &heading.title);
            out.push('}');
        }
    }
    push_key(&mut out, "metadata");
    out.push('[');
    for (index, entry) in view.metadata.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('{');
        push_key(&mut out, "key");
        push_string(&mut out, &entry.key);
        push_key(&mut out, "value");
        push_string(&mut out, &entry.value);
        out.push('}');
    }
    out.push(']');
    push_key(&mut out, "exercises");
    push_exercises(&mut out, &view.exercises);
    push_key(&mut out, "candidate_markdown");
    push_opt_string(&mut out, candidate.as_deref());
    out.push('}');
    out
}

fn error_line(name: &str, error: &BoundaryError) -> String {
    let empty = &[][..];
    let (kind, code, message, diagnostics) = match error {
        BoundaryError::UnsupportedSyntax { diagnostics } => (
            "unsupported_syntax",
            None,
            String::new(),
            diagnostics.as_slice(),
        ),
        BoundaryError::Validation { code, message } => {
            ("validation", Some(code.as_str()), message.clone(), empty)
        }
        BoundaryError::InternalFailure { message } => {
            ("internal_failure", None, message.clone(), empty)
        }
    };
    let mut out = String::from("{");
    push_key(&mut out, "case");
    push_string(&mut out, name);
    push_key(&mut out, "status");
    push_string(&mut out, "error");
    push_key(&mut out, "kind");
    push_string(&mut out, kind);
    push_key(&mut out, "code");
    push_opt_string(&mut out, code);
    push_key(&mut out, "message");
    push_string(&mut out, &message);
    push_key(&mut out, "diagnostics");
    push_diagnostics(&mut out, diagnostics);
    out.push('}');
    out
}

fn push_diagnostics(out: &mut String, diagnostics: &[crate::DiagnosticRecord]) {
    out.push('[');
    for (index, diagnostic) in diagnostics.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('{');
        push_key(out, "line");
        out.push_str(&diagnostic.line.to_string());
        push_key(out, "construct");
        push_string(out, &diagnostic.construct);
        push_key(out, "message");
        push_string(out, &diagnostic.message);
        out.push('}');
    }
    out.push(']');
}

fn push_exercises(out: &mut String, exercises: &[ExerciseRecord]) {
    out.push('[');
    for (index, exercise) in exercises.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('{');
        push_key(out, "index");
        out.push_str(&exercise.index.to_string());
        push_key(out, "level");
        out.push_str(&exercise.level.to_string());
        push_key(out, "raw_heading");
        push_string(out, &exercise.raw_heading);
        push_key(out, "name");
        push_string(out, &exercise.name);
        push_key(out, "sets");
        push_sets(out, &exercise.sets);
        out.push('}');
    }
    out.push(']');
}

fn push_sets(out: &mut String, sets: &[SetRecord]) {
    out.push('[');
    for (index, set) in sets.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('{');
        push_key(out, "index");
        out.push_str(&set.index.to_string());
        push_key(out, "raw");
        push_string(out, &set.raw);
        push_key(out, "warmup");
        out.push_str(if set.warmup { "true" } else { "false" });
        push_key(out, "note");
        push_opt_string(out, set.note.as_deref());
        push_key(out, "rpe");
        push_opt_bits(out, set.rpe);
        push_key(out, "body");
        push_body(out, &set.body);
        out.push('}');
    }
    out.push(']');
}

fn push_body(out: &mut String, body: &SetBodyView) {
    out.push('{');
    match body {
        SetBodyView::Load {
            weight,
            unit,
            unit_explicit,
            reps,
        } => {
            push_key(out, "kind");
            push_string(out, "load");
            push_key(out, "weight");
            push_opt_bits(out, *weight);
            push_key(out, "unit");
            push_string(
                out,
                match unit {
                    SetUnitView::Kg => "kg",
                    SetUnitView::Lbs => "lbs",
                    SetUnitView::Bodyweight => "bodyweight",
                },
            );
            push_key(out, "unit_explicit");
            out.push_str(if *unit_explicit { "true" } else { "false" });
            push_key(out, "reps");
            out.push_str(&reps.to_string());
        }
        SetBodyView::Timed { duration } => {
            push_key(out, "kind");
            push_string(out, "timed");
            push_key(out, "duration");
            push_string(out, duration);
        }
        SetBodyView::Distance { distance } => {
            push_key(out, "kind");
            push_string(out, "distance");
            push_key(out, "distance");
            push_string(out, distance);
        }
        SetBodyView::Cardio {
            distance,
            duration,
            load,
        } => {
            push_key(out, "kind");
            push_string(out, "cardio");
            push_key(out, "distance");
            push_string(out, distance);
            push_key(out, "duration");
            push_string(out, duration);
            push_key(out, "load");
            match load {
                Some(load) => {
                    out.push('{');
                    push_key(out, "weight");
                    push_string(out, &f64_bits(load.weight));
                    push_key(out, "unit");
                    push_string(
                        out,
                        match load.unit {
                            MassUnitSpec::Kg => "kg",
                            MassUnitSpec::Lbs => "lbs",
                        },
                    );
                    out.push('}');
                }
                None => out.push_str("null"),
            }
        }
        SetBodyView::Labeled { label, value } => {
            push_key(out, "kind");
            push_string(out, "labeled");
            push_key(out, "label");
            push_string(
                out,
                match label {
                    SetLabelView::Distance => "distance",
                    SetLabelView::Pace => "pace",
                    SetLabelView::Target => "target",
                    SetLabelView::Time => "time",
                    SetLabelView::Duration => "duration",
                },
            );
            push_key(out, "value");
            push_string(out, value);
        }
    }
    out.push('}');
}

fn push_key(out: &mut String, key: &str) {
    if !out.ends_with('{') {
        out.push(',');
    }
    out.push('"');
    out.push_str(key);
    out.push_str("\":");
}

fn push_string(out: &mut String, value: &str) {
    out.push_str(&json_string(value));
}

fn push_opt_string(out: &mut String, value: Option<&str>) {
    match value {
        Some(value) => push_string(out, value),
        None => out.push_str("null"),
    }
}

fn push_opt_bits(out: &mut String, value: Option<f64>) {
    match value {
        Some(value) => push_string(out, &f64_bits(value)),
        None => out.push_str("null"),
    }
}

pub(crate) fn json_string(value: &str) -> String {
    serde_json::to_string(value).expect("string encoding")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn repo_root() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn cases(report: &str) -> Vec<Value> {
        report
            .lines()
            .map(|line| serde_json::from_str(line).expect(line))
            .collect()
    }

    fn case<'a>(parsed: &'a [Value], name: &str) -> &'a Value {
        parsed
            .iter()
            .find(|value| value["case"] == name)
            .unwrap_or_else(|| panic!("missing {name}"))
    }

    #[test]
    fn report_covers_plan_routine_and_heading_edits() {
        let parsed = cases(&comparison_report(&repo_root()).unwrap());
        let original = case(&parsed, "parse_undated_multibyte");
        let source = original["formatted"].as_str().unwrap();
        assert_eq!(
            original["heading"],
            json!({ "date": null, "title": "全身力量訓練" })
        );

        let plan = &case(&parsed, "read_plan_with_metadata")["plan"];
        assert_eq!(
            *plan,
            json!({
                "title": "Day / 力量🏋️", "note": "heavy", "scheduled": "2026-12-01",
                "exercises": [{"name":"Back Squat", "target":"5×5"}, {"name":"Row", "target":null}]
            })
        );
        let routine = &case(&parsed, "write_routine_normalized")["routine"];
        assert_eq!(
            *routine,
            json!({
                "slug": "upper-lower", "markdown": "# Upper / Lower\n\n## Exercises\n- Bench Press\n- 划船\n"
            })
        );
        assert_eq!(
            case(&parsed, "write_routine_invalid_name")["code"],
            "invalid_routine"
        );

        let goals = &case(&parsed, "read_goals_multibyte")["goals"];
        assert_eq!(goals["goals"][0]["id"], "减脂-到-70kg");
        assert_eq!(goals["goals"][1]["status"], "paused");
        assert_eq!(goals["errors"], json!([]));
        let schedule = &case(&parsed, "read_schedule_multibyte")["schedule"];
        assert_eq!(schedule["entries"][0]["date"], "2026-12-10");
        assert_eq!(schedule["warnings"][0]["line"], 2);
        assert_eq!(
            case(&parsed, "next_planned_entry")["next"]["entry"]["title"],
            "Leg Day"
        );
        assert_eq!(
            case(&parsed, "next_planned_entry_invalid_date")["code"],
            "invalid_date"
        );
        assert_eq!(
            case(&parsed, "query_schedule_range")["query"]["entries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert!(
            case(&parsed, "write_schedule_round_trip")["written"]["markdown"]
                .as_str()
                .unwrap()
                .starts_with("# Schedule\n\n## 2026-12-10 Leg Day\n")
        );
        assert_eq!(
            case(&parsed, "write_goals_duplicate_id")["code"],
            "invalid_goal"
        );

        let appended = case(&parsed, "append_exercises_before_footer");
        assert_eq!(
            appended["candidate_markdown"],
            source.replace("## Row\r\n", "## Row\r\n\r\n## 划船\r\n\r\n## Squat\r\n")
        );
        let renamed = case(&parsed, "rename_numbered_logged_exercise");
        assert_eq!(
            renamed["candidate_markdown"],
            source.replace("### 1. Squat", "### 1. 深蹲")
        );
        assert_eq!(
            renamed["exercises"][0]["sets"],
            original["exercises"][0]["sets"]
        );
        let removed = case(&parsed, "remove_empty_exercise");
        assert_eq!(
            removed["candidate_markdown"],
            source.replace("## Row\r\n", "")
        );
        assert_eq!(
            case(&parsed, "remove_logged_exercise_rejected")["code"],
            "invalid_heading"
        );
        assert_eq!(
            case(&parsed, "rename_workout_with_date")["heading"],
            json!({
                "date": "2026-12-01", "title": "Morning 🏋️ session"
            })
        );
        assert_eq!(
            case(&parsed, "set_duration_missing")["candidate_markdown"],
            source.replacen("\r\n", "\r\nduration: 180s\r\n", 1)
        );
        assert_eq!(
            case(&parsed, "set_duration_existing")["candidate_markdown"],
            "# Run\nDuration: 1:45\n## Run\n"
        );
    }

    #[test]
    fn report_covers_shared_output_and_the_three_errors() {
        let report = comparison_report(&repo_root()).unwrap();
        let parsed = cases(&report);
        assert!(parsed.len() >= 12);

        let push = case(&parsed, "parse_push_day");
        assert_eq!(push["status"], "ok");
        assert_eq!(push["editability"], "editable");
        assert_eq!(push["candidate_markdown"], Value::Null);
        assert_eq!(push["heading"]["title"], "Push Day A");
        assert_eq!(push["exercises"][0]["name"], "Bench Press");
        assert_eq!(push["exercises"][1]["sets"][1]["body"]["unit"], "lbs");
        assert_eq!(
            push["exercises"][1]["sets"][1]["body"]["weight"],
            json!(f64_bits(185.0))
        );
        assert_eq!(
            push["exercises"][2]["sets"][0]["body"]["unit"],
            "bodyweight"
        );
        assert!(push["formatted"].as_str().unwrap().contains("Bench Press"));

        let added = case(&parsed, "add_set_annotated");
        let formatted = added["formatted"].as_str().unwrap();
        let candidate = added["candidate_markdown"].as_str().unwrap();
        assert_eq!(formatted, candidate);
        assert!(formatted.contains("- 100kg × 3 @RPE9 *warmup* \"last set\"\n"));
        let original = fs::read_to_string(
            repo_root().join("crates/markdown/tests/fixtures/syn-n05/push-day.workout.md"),
        )
        .unwrap();
        assert_eq!(
            formatted.replacen("- 100kg × 3 @RPE9 *warmup* \"last set\"\n", "", 1),
            original
        );

        let streams = case(&parsed, "add_set_unsupported_streams");
        assert_eq!(streams["kind"], "unsupported_syntax");
        assert_eq!(streams["code"], Value::Null);
        let constructs: Vec<_> = streams["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|diagnostic| diagnostic["construct"].as_str().unwrap())
            .collect();
        assert!(constructs.contains(&"fenced-streams"));
        assert!(constructs.contains(&"fenced-laps"));

        let unknown = case(&parsed, "add_set_unknown_exercise");
        assert_eq!(unknown["kind"], "validation");
        assert_eq!(unknown["code"], "unknown_exercise");

        let invalid = case(&parsed, "add_set_duration_reads_as_meters");
        assert_eq!(invalid["kind"], "validation");
        assert_eq!(invalid["code"], "invalid_set");

        let started = case(&parsed, "start_workout_already_started");
        assert_eq!(started["kind"], "validation");
        assert_eq!(started["code"], "already_started");

        let started_empty = case(&parsed, "start_workout_empty");
        assert_eq!(started_empty["status"], "ok");
        assert_eq!(
            started_empty["candidate_markdown"].as_str().unwrap(),
            "# 2026-02-19 Push\n"
        );
        assert_eq!(started_empty["heading"]["date"], "2026-02-19");
        assert_eq!(started_empty["heading"]["title"], "Push");

        let edited = case(&parsed, "edit_set_strength");
        let edited_text = edited["candidate_markdown"].as_str().unwrap();
        let edited_line = "- 82.5kg × 5 @RPE8.5 \"felt strong\"\n";
        assert_eq!(
            edited_text.replacen(edited_line, "- 80kg × 5 @RPE8 \"felt strong\"\n", 1),
            original
        );
        assert_eq!(
            edited["exercises"][0]["sets"][1]["raw"],
            "82.5kg × 5 @RPE8.5 \"felt strong\""
        );

        let bad_set = case(&parsed, "edit_set_bad_index");
        assert_eq!(bad_set["kind"], "validation");
        assert_eq!(bad_set["code"], "unknown_set");

        let deleted = case(&parsed, "delete_set_strength");
        assert_eq!(
            original.replacen("- 80kg × 5 @RPE8 \"felt strong\"\n", "", 1),
            deleted["candidate_markdown"].as_str().unwrap()
        );
        assert_eq!(deleted["exercises"][0]["sets"].as_array().unwrap().len(), 2);

        let finished = case(&parsed, "finish_workout_strength");
        let finished_text = finished["candidate_markdown"].as_str().unwrap();
        assert_eq!(
            finished_text.replacen("status: finished\n", "", 1),
            original
        );
        assert_eq!(finished["metadata"].as_array().unwrap().len(), 4);
        assert_eq!(finished["metadata"][3]["key"], "status");
        assert_eq!(finished["metadata"][3]["value"], "finished");

        let already = case(&parsed, "finish_workout_already");
        assert_eq!(already["kind"], "validation");
        assert_eq!(already["code"], "already_finished");

        let unsupported = case(&parsed, "edit_set_unsupported_streams");
        assert_eq!(unsupported["kind"], "unsupported_syntax");

        let panic_case = case(&parsed, "panic_stays_inside_boundary");
        assert_eq!(panic_case["kind"], "internal_failure");
        assert_eq!(panic_case["message"], "panic: boundary-probe");
        assert_eq!(panic_case["code"], Value::Null);

        let hybrid = case(&parsed, "parse_hybrid_half_sim");
        assert_eq!(hybrid["status"], "ok");
        assert_eq!(hybrid["editability"], "editable");
        assert_eq!(hybrid["metadata"][0]["key"], "type");
        assert_eq!(hybrid["metadata"][0]["value"], "hybrid");
        let runs: Vec<_> = hybrid["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|exercise| exercise["name"] == "Run")
            .collect();
        assert_eq!(runs.len(), 3);
        assert_eq!(runs[0]["sets"][0]["body"]["load"], Value::Null);
        assert_eq!(runs[1]["sets"][0]["body"]["distance"], "400m");
        assert_eq!(runs[2]["sets"].as_array().unwrap().len(), 1);
        let sled = &hybrid["exercises"][2];
        assert_eq!(sled["name"], "Sled Push");
        assert_eq!(sled["sets"][0]["body"]["kind"], "cardio");
        assert_eq!(sled["sets"][0]["body"]["distance"], "50m");
        assert_eq!(sled["sets"][0]["body"]["duration"], "2:40");
        assert_eq!(sled["sets"][0]["body"]["load"]["unit"], "kg");
        assert_eq!(
            sled["sets"][0]["body"]["load"]["weight"],
            json!(f64_bits(152.0))
        );
        assert_eq!(hybrid["exercises"][4]["sets"][0]["note"], "2×24kg");
        assert_eq!(hybrid["exercises"][6]["name"], "Wall Balls");
        assert_eq!(hybrid["exercises"][6]["sets"][0]["body"]["kind"], "load");
        assert_eq!(hybrid["exercises"][6]["sets"][0]["body"]["reps"], 100);

        let added = case(&parsed, "add_set_loaded_distance");
        let formatted = added["formatted"].as_str().unwrap();
        let candidate = added["candidate_markdown"].as_str().unwrap();
        assert_eq!(formatted, candidate);
        let inserted = "- 75m × 3:10 @160kg\n";
        assert_eq!(
            formatted.replacen(inserted, "", 1),
            hybrid["formatted"].as_str().unwrap()
        );
        assert_eq!(added["exercises"][2]["sets"][2]["body"]["distance"], "75m");
        assert_eq!(added["exercises"][2]["sets"][2]["body"]["duration"], "3:10");
        assert_eq!(
            added["exercises"][2]["sets"][2]["body"]["load"]["unit"],
            "kg"
        );
        assert_eq!(
            added["exercises"][2]["sets"][2]["body"]["load"]["weight"],
            json!(f64_bits(160.0))
        );
        assert_eq!(added["exercises"][2]["sets"][0]["raw"], "50m × 2:40 @152kg");

        let edited_hybrid = case(&parsed, "edit_set_hybrid");
        let hybrid_text = edited_hybrid["candidate_markdown"].as_str().unwrap();
        assert_eq!(
            hybrid_text.replacen("- 50m × 2:40 @160kg\n", "- 50m × 2:40 @152kg\n", 1),
            hybrid["formatted"].as_str().unwrap()
        );
        assert_eq!(
            edited_hybrid["exercises"][2]["sets"][0]["body"]["load"]["weight"],
            json!(f64_bits(160.0))
        );
        assert_eq!(
            edited_hybrid["exercises"][2]["sets"][1]["raw"],
            "50m × 2:40 @152kg @RPE8 *warmup* \"opener\""
        );
    }
}
