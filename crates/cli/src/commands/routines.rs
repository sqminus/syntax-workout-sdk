//! `routine list|show|set|rm`: routine files under `programs/`.

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::plan::Plan;
use crate::routine::{self, RoutineTarget, target_json};
use crate::vault::{Vault, exercise_key};

use super::{
    CommandError, CommandResult, NormalizedExercises, Output, normalize_exercises, single_line,
    write_atomic,
};

struct LoadedRoutine {
    slug: String,
    path: String,
    abs_path: PathBuf,
    title: String,
    exercises: Vec<String>,
    targets: Vec<RoutineTarget>,
    markdown: String,
}

fn load_routines(vault: &Vault) -> Result<Vec<LoadedRoutine>, CommandError> {
    let dir = vault.programs_dir();
    let entries = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(CommandError::runtime(format!(
                "read {}: {err}",
                dir.display()
            )));
        }
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            !name.starts_with('.')
                && name.ends_with(".md")
                && entry.file_type().is_ok_and(|ft| ft.is_file())
        })
        .map(|entry| entry.path())
        .collect();
    paths.sort();

    let mut out = Vec::new();
    for abs_path in paths {
        let rel = vault.rel(&abs_path);
        let markdown = fs::read_to_string(&abs_path)
            .map_err(|err| CommandError::runtime(format!("read {rel}: {err}")))?;
        let plan = Plan::parse(&markdown);
        let slug = routine::file_slug(&rel);
        let title = routine::routine_title(&plan, &slug);
        let exercises = plan.exercises.into_iter().map(|e| e.name).collect();
        let targets = routine::parse_targets(&markdown);
        out.push(LoadedRoutine {
            slug,
            path: rel,
            abs_path,
            title,
            exercises,
            targets,
            markdown,
        });
    }
    Ok(out)
}

fn find_routine(vault: &Vault, query: &str) -> Result<Option<LoadedRoutine>, CommandError> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err(CommandError::input(
            "routine name or slug must not be empty",
        ));
    }
    let query_slug = routine::slug(trimmed);
    let query_key = exercise_key(trimmed);
    let mut matches = load_routines(vault)?
        .into_iter()
        .filter_map(|r| {
            let rank = if r.slug == trimmed {
                0
            } else if r.slug.eq_ignore_ascii_case(trimmed) {
                1
            } else if exercise_key(&r.title) == query_key {
                2
            } else if !query_slug.is_empty()
                && (r.slug == query_slug || routine::slug(&r.title) == query_slug)
            {
                3
            } else {
                return None;
            };
            Some((rank, r))
        })
        .collect::<Vec<_>>();
    matches.sort_by_key(|(rank, _)| *rank);
    let mut matches = matches.into_iter();
    let Some((rank, routine)) = matches.next() else {
        return Ok(None);
    };
    if matches
        .next()
        .is_some_and(|(other_rank, _)| other_rank == rank)
    {
        return Err(CommandError::input(format!(
            "more than one routine matches `{trimmed}`; use its exact slug"
        )));
    }
    Ok(Some(routine))
}

/// Slugs and titles of every routine, for `routine:` reference checks.
pub(super) fn routine_names(vault: &Vault) -> Result<Vec<String>, CommandError> {
    Ok(load_routines(vault)?
        .into_iter()
        .flat_map(|r| [r.slug, r.title])
        .collect())
}

/// Lists the routines under `programs/`.
pub fn routine_list(vault: &Vault) -> CommandResult {
    let routines = load_routines(vault)?;
    let items: Vec<Value> = routines
        .iter()
        .map(|r| {
            json!({
                "slug": r.slug,
                "path": r.path,
                "title": r.title,
                "exercises": r.exercises,
                "targets": r.targets.iter().map(target_json).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut text = String::new();
    if routines.is_empty() {
        text.push_str("No routines found.\n");
    }
    let width = routines
        .iter()
        .map(|r| r.slug.chars().count())
        .max()
        .unwrap_or(0);
    for r in &routines {
        let _ = writeln!(
            text,
            "{:<width$}  {}  ({} exercises)",
            r.slug,
            r.title,
            r.exercises.len(),
        );
    }
    Ok(Output::ok(
        json!({ "count": items.len(), "routines": items }),
        text,
    ))
}

/// Prints one routine, found by title or slug.
pub fn routine_show(vault: &Vault, query: &str) -> CommandResult {
    let Some(r) = find_routine(vault, query)? else {
        return Err(CommandError::runtime(format!(
            "no routine named `{}` in this vault",
            query.trim()
        )));
    };
    let mut text = r.markdown.clone();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    Ok(Output::ok(
        json!({
            "slug": r.slug,
            "path": r.path,
            "title": r.title,
            "exercises": r.exercises,
            "targets": r.targets.iter().map(target_json).collect::<Vec<_>>(),
            "markdown": r.markdown,
        }),
        text,
    ))
}

/// Arguments of `routine set`.
pub struct RoutineSet {
    /// Routine title; also determines the file slug.
    pub title: String,
    /// Exercise specs, `Name` or `Name | Target`.
    pub exercises: Vec<String>,
    /// Muscle targets, `muscle:percent`.
    pub targets: Vec<String>,
}

/// Creates or replaces `programs/<slug>.md` atomically.
pub fn routine_set(vault: &Vault, request: RoutineSet) -> CommandResult {
    let title = single_line("title", &request.title)?;
    if title.is_empty() {
        return Err(CommandError::input("title must not be empty"));
    }
    let slug = routine::slug(&title);
    if slug.is_empty() {
        return Err(CommandError::input(format!(
            "title `{title}` must contain at least one ASCII letter or digit"
        )));
    }
    if request.exercises.is_empty() {
        return Err(CommandError::input("at least one --exercise is required"));
    }
    let NormalizedExercises {
        exercises,
        normalized,
        new_names,
        warnings,
    } = normalize_exercises(vault, &request.exercises)?;
    let mut targets = Vec::new();
    for spec in &request.targets {
        targets.push(routine::parse_target_spec(spec).map_err(CommandError::input)?);
    }

    let markdown = routine::render(&title, &exercises, &targets);
    let dir = vault.programs_dir();
    fs::create_dir_all(&dir)
        .map_err(|err| CommandError::runtime(format!("create {}: {err}", dir.display())))?;
    let path = dir.join(format!("{slug}.md"));
    write_atomic(&path, markdown.as_bytes())
        .map_err(|err| CommandError::runtime(format!("write {}: {err}", path.display())))?;

    let rel = format!("programs/{slug}.md");
    let exercise_names: Vec<String> = exercises.iter().map(|e| e.name.clone()).collect();
    let mut text = format!("Wrote {}\n", path.display());
    for warning in &warnings {
        let _ = writeln!(text, "warning: {warning}");
    }
    Ok(Output::ok(
        json!({
            "slug": slug,
            "path": rel,
            "title": title,
            "exercises": exercise_names,
            "targets": targets.iter().map(target_json).collect::<Vec<_>>(),
            "written": true,
            "normalized": normalized,
            "new_exercises": new_names,
            "warnings": warnings,
            "markdown": markdown,
        }),
        text,
    ))
}

/// Deletes one routine, found by title or slug.
pub fn routine_rm(vault: &Vault, query: &str) -> CommandResult {
    let Some(found) = find_routine(vault, query)? else {
        let slug = routine::slug(query);
        let rel = format!("programs/{slug}.md");
        return Ok(Output::ok(
            json!({ "removed": false, "slug": slug, "path": rel }),
            format!("No routine matching `{}` to remove.\n", query.trim()),
        ));
    };
    fs::remove_file(&found.abs_path).map_err(|err| {
        CommandError::runtime(format!("remove {}: {err}", found.abs_path.display()))
    })?;
    Ok(Output::ok(
        json!({
            "removed": true,
            "slug": found.slug,
            "path": found.path,
        }),
        format!("Removed {}\n", found.abs_path.display()),
    ))
}
