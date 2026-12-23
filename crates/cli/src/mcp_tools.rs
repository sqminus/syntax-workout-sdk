use serde_json::{Map, Value};

use crate::commands::{
    self, CommandError, CommandResult, ExerciseAdd, GoalSet, NextSet, RoutineSet, ScheduleSet,
};
use crate::vault::Vault;

pub(crate) type Args<'a> = &'a Map<String, Value>;

fn check_keys(args: Args<'_>, allowed: &[&str]) -> Result<(), CommandError> {
    for key in args.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(CommandError::input(format!("unknown argument `{key}`")));
        }
    }
    Ok(())
}

fn opt_str(args: Args<'_>, key: &str) -> Result<Option<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(CommandError::input(format!("`{key}` must be a string"))),
    }
}

fn req_str(args: Args<'_>, key: &str) -> Result<String, CommandError> {
    opt_str(args, key)?.ok_or_else(|| CommandError::input(format!("`{key}` is required")))
}

fn opt_uint(args: Args<'_>, key: &str) -> Result<Option<u64>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => number
            .as_u64()
            .filter(|value| *value > 0)
            .map(Some)
            .ok_or_else(|| CommandError::input(format!("`{key}` must be a positive integer"))),
        Some(_) => Err(CommandError::input(format!(
            "`{key}` must be a positive integer"
        ))),
    }
}

fn opt_bool(args: Args<'_>, key: &str) -> Result<bool, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(false),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(_) => Err(CommandError::input(format!("`{key}` must be a boolean"))),
    }
}

fn vault_relative(vault: &Vault, rel: &str) -> Result<std::path::PathBuf, CommandError> {
    let path = std::path::Path::new(rel);
    if path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(CommandError::input(
            "`path` must be relative to the vault root",
        ));
    }
    Ok(vault.root.join(path))
}

fn exercise_specs(value: Option<&Value>) -> Result<Vec<String>, CommandError> {
    let Some(Value::Array(items)) = value else {
        return Err(CommandError::input("`exercises` must be a non-empty array"));
    };
    items
        .iter()
        .map(|item| match item {
            Value::String(spec) => Ok(spec.clone()),
            Value::Object(object) => {
                check_keys(object, &["name", "target"])?;
                let name = opt_str(object, "name")?
                    .ok_or_else(|| CommandError::input("exercise object requires `name`"))?;
                if name.contains('|') {
                    return Err(CommandError::input("exercise name must not contain `|`"));
                }
                Ok(match opt_str(object, "target")? {
                    Some(target) => format!("{name} | {target}"),
                    None => name,
                })
            }
            _ => Err(CommandError::input(
                "each exercise must be a string or {name, target}",
            )),
        })
        .collect()
}

fn opt_string_array(args: Args<'_>, key: &str) -> Result<Vec<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| CommandError::input(format!("`{key}` items must be strings")))
            })
            .collect(),
        Some(_) => Err(CommandError::input(format!(
            "`{key}` must be an array of strings"
        ))),
    }
}

fn target_specs(args: Args<'_>, key: &str) -> Result<Vec<String>, CommandError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(spec) => Ok(spec.clone()),
                Value::Object(map) => {
                    check_keys(map, &["muscle", "percent"])?;
                    let muscle = opt_str(map, "muscle")?
                        .ok_or_else(|| CommandError::input("target object needs `muscle`"))?;
                    let percent = map.get("percent").and_then(Value::as_u64).ok_or_else(|| {
                        CommandError::input("target `percent` must be a non-negative integer")
                    })?;
                    Ok(format!("{muscle}:{percent}"))
                }
                _ => Err(CommandError::input(
                    "each target must be `muscle:percent` or {muscle, percent}",
                )),
            })
            .collect(),
        Some(_) => Err(CommandError::input(format!("`{key}` must be an array"))),
    }
}

pub(crate) fn call_tool(vault: &Vault, name: &str, args: Args<'_>) -> Option<CommandResult> {
    if let Some(res) = call_query_or_validate(vault, name, args) {
        return Some(res);
    }
    if let Some(res) = call_exercise_or_routine(vault, name, args) {
        return Some(res);
    }
    if let Some(res) = call_next_or_goal(vault, name, args) {
        return Some(res);
    }
    call_schedule_or_coach(vault, name, args)
}

fn call_query_or_validate(vault: &Vault, name: &str, args: Args<'_>) -> Option<CommandResult> {
    Some(match name {
        "syntax_summary" => (|| {
            check_keys(args, &["days"])?;
            let days = opt_uint(args, "days")?.map(|d| u32::try_from(d).unwrap_or(u32::MAX));
            commands::summary(vault, days)
        })(),
        "syntax_history" => (|| {
            check_keys(args, &["exercise", "limit"])?;
            let limit = opt_uint(args, "limit")?.map(|l| usize::try_from(l).unwrap_or(usize::MAX));
            commands::history(vault, opt_str(args, "exercise")?.as_deref(), limit)
        })(),
        "syntax_pr" => (|| {
            check_keys(args, &["exercise"])?;
            commands::pr(vault, opt_str(args, "exercise")?.as_deref())
        })(),
        "syntax_validate" => (|| {
            check_keys(args, &["path", "strict"])?;
            let path = match opt_str(args, "path")? {
                Some(rel) => Some(vault_relative(vault, &rel)?),
                None => None,
            };
            commands::validate(vault, path.as_deref(), opt_bool(args, "strict")?)
        })(),
        _ => return None,
    })
}

fn call_exercise_or_routine(vault: &Vault, name: &str, args: Args<'_>) -> Option<CommandResult> {
    Some(match name {
        "syntax_exercises" => check_keys(args, &[]).and_then(|()| commands::exercises(vault)),
        "syntax_exercises_add" => call_exercises_add(vault, args),
        "syntax_exercises_remove" => (|| {
            check_keys(args, &["name"])?;
            let name = req_str(args, "name")?;
            commands::exercises_rm(vault, &name)
        })(),
        "syntax_routine_list" => check_keys(args, &[]).and_then(|()| commands::routine_list(vault)),
        "syntax_routine_show" => (|| {
            check_keys(args, &["name"])?;
            let name = req_str(args, "name")?;
            commands::routine_show(vault, &name)
        })(),
        "syntax_routine_set" => (|| {
            check_keys(args, &["title", "exercises", "targets"])?;
            let title = req_str(args, "title")?;
            commands::routine_set(
                vault,
                RoutineSet {
                    title,
                    exercises: exercise_specs(args.get("exercises"))?,
                    targets: target_specs(args, "targets")?,
                },
            )
        })(),
        "syntax_routine_remove" => (|| {
            check_keys(args, &["name"])?;
            let name = req_str(args, "name")?;
            commands::routine_rm(vault, &name)
        })(),
        _ => return None,
    })
}

fn call_exercises_add(vault: &Vault, args: Args<'_>) -> CommandResult {
    check_keys(
        args,
        &[
            "name",
            "type",
            "primary_muscles",
            "secondary_muscles",
            "equipment",
            "update",
            "force",
            "instructions",
            "base_exercise",
        ],
    )?;
    let name = req_str(args, "name")?;
    let exercise_type = req_str(args, "type")?;
    let primary_muscles = opt_string_array(args, "primary_muscles")?;
    if primary_muscles.is_empty() {
        return Err(CommandError::input(
            "`primary_muscles` must be a non-empty array of strings",
        ));
    }
    commands::exercises_add(
        vault,
        ExerciseAdd {
            name,
            exercise_type,
            primary_muscles,
            secondary_muscles: opt_string_array(args, "secondary_muscles")?,
            equipment: opt_string_array(args, "equipment")?,
            update: opt_bool(args, "update")?,
            force: opt_bool(args, "force")?,
            instructions: opt_string_array(args, "instructions")?,
            base_exercise: opt_str(args, "base_exercise")?,
        },
    )
}

fn call_next_or_goal(vault: &Vault, name: &str, args: Args<'_>) -> Option<CommandResult> {
    Some(match name {
        "syntax_next_show" => check_keys(args, &[]).and_then(|()| commands::next_show(vault)),
        "syntax_next_set" => (|| {
            check_keys(args, &["title", "note", "scheduled", "exercises"])?;
            let title = req_str(args, "title")?;
            commands::next_set(
                vault,
                NextSet {
                    title,
                    note: opt_str(args, "note")?,
                    scheduled: opt_str(args, "scheduled")?,
                    exercises: exercise_specs(args.get("exercises"))?,
                },
            )
        })(),
        "syntax_next_clear" => check_keys(args, &[]).and_then(|()| commands::next_clear(vault)),
        "syntax_goal_list" => (|| {
            check_keys(args, &["status"])?;
            commands::goal_list(vault, opt_str(args, "status")?.as_deref())
        })(),
        "syntax_goal_show" => (|| {
            check_keys(args, &["id"])?;
            let id = req_str(args, "id")?;
            commands::goal_show(vault, &id)
        })(),
        "syntax_goal_set" => call_goal_set(vault, args),
        "syntax_goal_remove" => (|| {
            check_keys(args, &["id"])?;
            let id = req_str(args, "id")?;
            commands::goal_rm(vault, &id)
        })(),
        _ => return None,
    })
}

fn call_goal_set(vault: &Vault, args: Args<'_>) -> CommandResult {
    check_keys(
        args,
        &[
            "title",
            "id",
            "status",
            "target_date",
            "target",
            "current",
            "note",
        ],
    )?;
    let title = req_str(args, "title")?;
    commands::goal_set(
        vault,
        GoalSet {
            title,
            id: opt_str(args, "id")?,
            status: opt_str(args, "status")?,
            target_date: opt_str(args, "target_date")?,
            target: opt_str(args, "target")?,
            current: opt_str(args, "current")?,
            note: opt_str(args, "note")?,
        },
    )
}

fn call_schedule_or_coach(vault: &Vault, name: &str, args: Args<'_>) -> Option<CommandResult> {
    Some(match name {
        "syntax_coach_show" => check_keys(args, &[]).and_then(|()| commands::coach_show(vault)),
        "syntax_schedule_list" => (|| {
            check_keys(args, &["from", "to", "status"])?;
            commands::schedule_list(
                vault,
                opt_str(args, "from")?.as_deref(),
                opt_str(args, "to")?.as_deref(),
                opt_str(args, "status")?.as_deref(),
            )
        })(),
        "syntax_schedule_show" => (|| {
            check_keys(args, &["date"])?;
            let date = req_str(args, "date")?;
            commands::schedule_show(vault, &date)
        })(),
        "syntax_schedule_set" => call_schedule_set(vault, args),
        "syntax_schedule_move" => (|| {
            check_keys(args, &["id", "date"])?;
            let id = req_str(args, "id")?;
            let date = req_str(args, "date")?;
            commands::schedule_move(vault, &id, &date)
        })(),
        "syntax_schedule_remove" => (|| {
            check_keys(args, &["date"])?;
            let date = req_str(args, "date")?;
            commands::schedule_rm(vault, &date)
        })(),
        _ => return None,
    })
}

fn call_schedule_set(vault: &Vault, args: Args<'_>) -> CommandResult {
    check_keys(
        args,
        &[
            "date",
            "id",
            "start",
            "duration",
            "title",
            "routine",
            "goal",
            "status",
            "note",
            "exercises",
        ],
    )?;
    let date = req_str(args, "date")?;
    for key in ["id", "start", "duration", "title"] {
        if args.get(key).is_some_and(Value::is_null) {
            return Err(CommandError::input(format!("`{key}` cannot be null")));
        }
    }
    let exercises = match args.get("exercises") {
        None | Some(Value::Null) => Vec::new(),
        value => exercise_specs(value)?,
    };
    let duration = opt_uint(args, "duration")?
        .map(|v| u32::try_from(v).map_err(|_| CommandError::input("duration out of range")))
        .transpose()?;
    commands::schedule_set(
        vault,
        ScheduleSet {
            date,
            title: opt_str(args, "title")?,
            id: opt_str(args, "id")?,
            generate_id: true,
            start: opt_str(args, "start")?,
            duration,
            routine: opt_str(args, "routine")?,
            goal: opt_str(args, "goal")?,
            status: opt_str(args, "status")?,
            note: opt_str(args, "note")?,
            exercises,
        },
    )
}
