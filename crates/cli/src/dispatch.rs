use std::path::PathBuf;

use crate::args::Args;
use crate::commands::{
    self, CommandError, CommandResult, ExerciseAdd, GoalSet, NextSet, RoutineSet, ScheduleSet,
};
use crate::vault::Vault;

pub(crate) fn no_extra(args: &Args, expected: usize) -> Result<(), String> {
    match args.positionals.get(expected) {
        Some(extra) => Err(format!("unexpected argument `{extra}`")),
        None => Ok(()),
    }
}

fn split_csv(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

pub(crate) fn dispatch(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    let command = args.positionals[0].as_str();
    match command {
        "summary" => {
            args.allow(command, &["days"], &[]).map_err(input)?;
            no_extra(args, 1).map_err(input)?;
            commands::summary(vault, args.number("days").map_err(input)?)
        }
        "history" => {
            args.allow(command, &["exercise", "limit"], &[])
                .map_err(input)?;
            no_extra(args, 1).map_err(input)?;
            commands::history(
                vault,
                args.value("exercise"),
                args.number("limit").map_err(input)?,
            )
        }
        "pr" => {
            args.allow(command, &["exercise"], &[]).map_err(input)?;
            no_extra(args, 1).map_err(input)?;
            commands::pr(vault, args.value("exercise"))
        }
        "exercises" => dispatch_exercises(vault, args),
        "routine" => dispatch_routine(vault, args),
        "goal" => dispatch_goal(vault, args),
        "schedule" => dispatch_schedule(vault, args),
        "validate" => {
            args.allow(command, &[], &["strict"]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            let path = args.positionals.get(1).map(PathBuf::from);
            commands::validate(vault, path.as_deref(), args.flag("strict"))
        }
        "next" => dispatch_next(vault, args),
        "coach" => dispatch_coach(vault, args),
        other => Err(input(format!("unknown command `{other}`"))),
    }
}

fn dispatch_exercises(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    match args.positionals.get(1).map(String::as_str) {
        None => {
            args.allow("exercises", &[], &[]).map_err(input)?;
            commands::exercises(vault)
        }
        Some("add") => dispatch_exercises_add(vault, args),
        Some("rm") => {
            args.allow("exercises rm", &["name"], &[]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            let name = args
                .value("name")
                .ok_or_else(|| CommandError::input("`exercises rm` requires --name"))?;
            commands::exercises_rm(vault, name)
        }
        Some(other) => Err(input(format!(
            "unknown `exercises` subcommand `{other}` (add, rm)"
        ))),
    }
}

fn dispatch_exercises_add(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    args.allow(
        "exercises add",
        &[
            "name",
            "type",
            "primary",
            "secondary",
            "equipment",
            "instructions",
            "base-exercise",
        ],
        &["update", "force"],
    )
    .map_err(input)?;
    no_extra(args, 2).map_err(input)?;
    let name = args
        .value("name")
        .ok_or_else(|| CommandError::input("`exercises add` requires --name"))?;
    let exercise_type = args
        .value("type")
        .ok_or_else(|| CommandError::input("`exercises add` requires --type"))?;
    let primary_muscles = split_csv(&args.values("primary"));
    if primary_muscles.is_empty() {
        return Err(CommandError::input("`exercises add` requires --primary"));
    }
    commands::exercises_add(
        vault,
        ExerciseAdd {
            name: name.to_string(),
            exercise_type: exercise_type.to_string(),
            primary_muscles,
            secondary_muscles: split_csv(&args.values("secondary")),
            equipment: split_csv(&args.values("equipment")),
            update: args.flag("update"),
            force: args.flag("force"),
            instructions: args.values("instructions"),
            base_exercise: args.value("base-exercise").map(str::to_string),
        },
    )
}

fn dispatch_routine(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    match args.positionals.get(1).map(String::as_str) {
        Some("list") => {
            args.allow("routine list", &[], &[]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            commands::routine_list(vault)
        }
        Some("show") => {
            args.allow("routine show", &[], &[]).map_err(input)?;
            no_extra(args, 3).map_err(input)?;
            let name = args.positionals.get(2).ok_or_else(|| {
                CommandError::input("`routine show` requires a routine name or slug")
            })?;
            commands::routine_show(vault, name)
        }
        Some("set") => {
            args.allow("routine set", &["title", "exercise", "target"], &[])
                .map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            let title = args
                .value("title")
                .ok_or_else(|| CommandError::input("`routine set` requires --title"))?;
            commands::routine_set(
                vault,
                RoutineSet {
                    title: title.to_string(),
                    exercises: args.values("exercise"),
                    targets: args.values("target"),
                },
            )
        }
        Some("rm") => {
            args.allow("routine rm", &[], &[]).map_err(input)?;
            no_extra(args, 3).map_err(input)?;
            let name = args.positionals.get(2).ok_or_else(|| {
                CommandError::input("`routine rm` requires a routine name or slug")
            })?;
            commands::routine_rm(vault, name)
        }
        Some(other) => Err(input(format!(
            "unknown `routine` subcommand `{other}` (list, show, set, rm)"
        ))),
        None => Err(CommandError::input(
            "`routine` needs a subcommand: list, show, set, rm",
        )),
    }
}

fn dispatch_goal(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    match args.positionals.get(1).map(String::as_str) {
        Some("list") => {
            args.allow("goal list", &["status"], &[]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            commands::goal_list(vault, args.value("status"))
        }
        Some("show") => {
            args.allow("goal show", &[], &[]).map_err(input)?;
            no_extra(args, 3).map_err(input)?;
            let id = args
                .positionals
                .get(2)
                .ok_or_else(|| CommandError::input("`goal show` requires a goal id"))?;
            commands::goal_show(vault, id)
        }
        Some("set") => dispatch_goal_set(vault, args),
        Some("rm") => {
            args.allow("goal rm", &[], &[]).map_err(input)?;
            no_extra(args, 3).map_err(input)?;
            let id = args
                .positionals
                .get(2)
                .ok_or_else(|| CommandError::input("`goal rm` requires a goal id"))?;
            commands::goal_rm(vault, id)
        }
        Some(other) => Err(input(format!(
            "unknown `goal` subcommand `{other}` (list, show, set, rm)"
        ))),
        None => Err(CommandError::input(
            "`goal` needs a subcommand: list, show, set, rm",
        )),
    }
}

fn dispatch_goal_set(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    args.allow(
        "goal set",
        &[
            "title",
            "id",
            "status",
            "target-date",
            "target",
            "current",
            "note",
        ],
        &[],
    )
    .map_err(input)?;
    no_extra(args, 2).map_err(input)?;
    let title = args
        .value("title")
        .ok_or_else(|| CommandError::input("`goal set` requires --title"))?;
    let owned = |name: &str| args.value(name).map(str::to_string);
    commands::goal_set(
        vault,
        GoalSet {
            title: title.to_string(),
            id: owned("id"),
            status: owned("status"),
            target_date: owned("target-date"),
            target: owned("target"),
            current: owned("current"),
            note: owned("note"),
        },
    )
}

fn dispatch_schedule(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    let date_arg = |sub: &str| {
        args.positionals.get(2).ok_or_else(|| {
            CommandError::input(format!("`schedule {sub}` requires a YYYY-MM-DD date"))
        })
    };
    match args.positionals.get(1).map(String::as_str) {
        Some("list") => {
            args.allow("schedule list", &["from", "to", "status"], &[])
                .map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            commands::schedule_list(
                vault,
                args.value("from"),
                args.value("to"),
                args.value("status"),
            )
        }
        Some("show") => {
            args.allow("schedule show", &[], &[]).map_err(input)?;
            no_extra(args, 3).map_err(input)?;
            commands::schedule_show(vault, date_arg("show")?)
        }
        Some("set") => dispatch_schedule_set(vault, args),
        Some("move") => {
            args.allow("schedule move", &["id", "date"], &[])
                .map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            let id = args
                .value("id")
                .ok_or_else(|| CommandError::input("`schedule move` requires --id"))?;
            let date = args
                .value("date")
                .ok_or_else(|| CommandError::input("`schedule move` requires --date"))?;
            commands::schedule_move(vault, id, date)
        }
        Some("rm") => {
            args.allow("schedule rm", &[], &[]).map_err(input)?;
            no_extra(args, 3).map_err(input)?;
            commands::schedule_rm(vault, date_arg("rm")?)
        }
        Some(other) => Err(input(format!(
            "unknown `schedule` subcommand `{other}` (list, show, set, move, rm)"
        ))),
        None => Err(CommandError::input(
            "`schedule` needs a subcommand: list, show, set, move, rm",
        )),
    }
}

fn dispatch_schedule_set(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    args.allow(
        "schedule set",
        &[
            "date", "title", "id", "start", "duration", "routine", "goal", "status", "note",
            "exercise",
        ],
        &[],
    )
    .map_err(input)?;
    no_extra(args, 2).map_err(input)?;
    let date = args
        .value("date")
        .ok_or_else(|| CommandError::input("`schedule set` requires --date"))?;
    let title = args
        .value("title")
        .ok_or_else(|| CommandError::input("`schedule set` requires --title"))?;
    let owned = |name: &str| args.value(name).map(str::to_string);
    let duration = args
        .value("duration")
        .map(|v| {
            v.parse()
                .map_err(|_| CommandError::input("duration must be whole minutes"))
        })
        .transpose()?;
    commands::schedule_set(
        vault,
        ScheduleSet {
            date: date.to_string(),
            title: Some(title.to_string()),
            id: owned("id"),
            generate_id: false,
            start: owned("start"),
            duration,
            routine: owned("routine"),
            goal: owned("goal"),
            status: owned("status"),
            note: owned("note"),
            exercises: args.values("exercise"),
        },
    )
}

fn dispatch_next(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    match args.positionals.get(1).map(String::as_str) {
        Some("show") => {
            args.allow("next show", &[], &[]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            commands::next_show(vault)
        }
        Some("set") => {
            args.allow("next set", &["title", "note", "scheduled", "exercise"], &[])
                .map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            let title = args
                .value("title")
                .ok_or_else(|| CommandError::input("`next set` requires --title"))?;
            commands::next_set(
                vault,
                NextSet {
                    title: title.to_string(),
                    note: args.value("note").map(str::to_string),
                    scheduled: args.value("scheduled").map(str::to_string),
                    exercises: args.values("exercise"),
                },
            )
        }
        Some("clear") => {
            args.allow("next clear", &[], &[]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            commands::next_clear(vault)
        }
        Some(other) => Err(input(format!(
            "unknown `next` subcommand `{other}` (show, set, clear)"
        ))),
        None => Err(CommandError::input(
            "`next` needs a subcommand: show, set, clear",
        )),
    }
}

fn dispatch_coach(vault: &Vault, args: &Args) -> CommandResult {
    let input = CommandError::input;
    match args.positionals.get(1).map(String::as_str) {
        Some("show") => {
            args.allow("coach show", &[], &[]).map_err(input)?;
            no_extra(args, 2).map_err(input)?;
            commands::coach_show(vault)
        }
        Some(other) => Err(input(format!(
            "unknown `coach` subcommand `{other}` (show)"
        ))),
        None => Err(CommandError::input("`coach` needs a subcommand: show")),
    }
}
