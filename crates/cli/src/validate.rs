//! `syntax validate`: workouts via `syntax_workout_markdown`, plans via
//! [`crate::plan`].
//!
//! Workout errors: unreadable or empty file, missing `#` heading, an
//! impossible heading date, `@RPE` above 10, and the parser diagnostics that
//! mean the file is structurally broken (unclosed fence, mixed newlines, a
//! second `#` heading). Lines the parser keeps verbatim but cannot read
//! (unparsed sets, unknown lines, list items before the first exercise) are
//! warnings: the file is valid Markdown, but those lines do not count in
//! stats. Fenced streams and laps are preserved data, not findings.
//! `--strict` turns warnings into failures.
//!
//! `goals.md` and `schedule.md` at the vault root are checked with
//! [`syntax_workout_markdown::goals`] and [`syntax_workout_markdown::schedule`].
//! In `schedule.md`, unknown exercises and `routine:` or `goal:` values that
//! match nothing in `programs/` or `goals.md` are warnings.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use syntax_workout_markdown::goals::Goals;
use syntax_workout_markdown::schedule::Schedule;
use syntax_workout_markdown::{MarkdownDocument, Unpreserved};

use crate::catalog;
use crate::date::parse_date;
use crate::plan::{Issue, Plan, issue_json};
use crate::vault::workout_date;

/// Options for a validation run.
#[derive(Debug, Clone, Copy, Default)]
pub struct ValidateOptions {
    /// Treat warnings as failures.
    pub strict: bool,
}

/// Which grammar a file is checked against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// `*.workout.md`.
    Workout,
    /// `next.md`.
    Next,
    /// `programs/**/*.md`.
    Program,
    /// `exercises.json`.
    Exercises,
    /// `goals.md` at the vault root.
    Goals,
    /// `schedule.md` at the vault root.
    Schedule,
}

impl FileKind {
    fn as_str(self) -> &'static str {
        match self {
            FileKind::Workout => "workout",
            FileKind::Next => "next",
            FileKind::Program => "program",
            FileKind::Exercises => "exercises",
            FileKind::Goals => "goals",
            FileKind::Schedule => "schedule",
        }
    }
}

/// Findings for one file.
#[derive(Debug, Clone)]
pub struct FileReport {
    /// Path as displayed.
    pub path: String,
    /// Grammar the file was checked against.
    pub kind: FileKind,
    /// Findings that fail validation.
    pub errors: Vec<Issue>,
    /// Findings that fail only with `--strict`.
    pub warnings: Vec<Issue>,
}

/// Findings for a validation run.
#[derive(Debug, Clone)]
pub struct Report {
    /// Target path as displayed.
    pub root: String,
    /// Whether warnings fail the run.
    pub strict: bool,
    /// One report per checked file.
    pub files: Vec<FileReport>,
}

impl Report {
    /// Total errors.
    pub fn error_count(&self) -> usize {
        self.files.iter().map(|file| file.errors.len()).sum()
    }

    /// Total warnings.
    pub fn warning_count(&self) -> usize {
        self.files.iter().map(|file| file.warnings.len()).sum()
    }

    /// No errors, and no warnings when strict.
    pub fn ok(&self) -> bool {
        self.error_count() == 0 && (!self.strict || self.warning_count() == 0)
    }

    /// JSON report with per-file results and totals.
    pub fn to_json(&self) -> Value {
        let files: Vec<Value> = self
            .files
            .iter()
            .map(|file| {
                json!({
                    "path": file.path,
                    "kind": file.kind.as_str(),
                    "ok": file.errors.is_empty() && (!self.strict || file.warnings.is_empty()),
                    "errors": file.errors.iter().map(issue_json).collect::<Vec<_>>(),
                    "warnings": file.warnings.iter().map(issue_json).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "root": self.root,
            "ok": self.ok(),
            "strict": self.strict,
            "file_count": self.files.len(),
            "error_count": self.error_count(),
            "warning_count": self.warning_count(),
            "files": files,
        })
    }

    /// `path:line: level: message` lines and a summary line.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for file in &self.files {
            for (level, issues) in [("error", &file.errors), ("warning", &file.warnings)] {
                for issue in issues {
                    match issue.line {
                        Some(line) => out.push_str(&format!(
                            "{}:{line}: {level}: {}\n",
                            file.path, issue.message
                        )),
                        None => {
                            out.push_str(&format!("{}: {level}: {}\n", file.path, issue.message))
                        }
                    }
                }
            }
        }
        out.push_str(&format!(
            "{} file(s) checked, {} error(s), {} warning(s){}\n",
            self.files.len(),
            self.error_count(),
            self.warning_count(),
            if self.ok() { "" } else { " — FAILED" }
        ));
        out
    }
}

/// The file kind from its name and location, or `None` to skip it.
pub fn classify(path: &Path) -> Option<FileKind> {
    let name = path.file_name()?.to_str()?;
    if name.ends_with(".workout.md") {
        return Some(FileKind::Workout);
    }
    if name == "next.md" {
        return Some(FileKind::Next);
    }
    if name == "exercises.json" {
        return Some(FileKind::Exercises);
    }
    if name.ends_with(".md") && path.components().any(|part| part.as_os_str() == "programs") {
        return Some(FileKind::Program);
    }
    match name {
        "goals.md" => Some(FileKind::Goals),
        "schedule.md" => Some(FileKind::Schedule),
        _ => None,
    }
}

/// Validates a file or directory, finding `exercises.json` in the target
/// or its nearest ancestor.
pub fn validate_path(target: &Path, options: &ValidateOptions) -> Report {
    let vault = if target.is_dir() && target.file_name().is_some_and(|name| name != "programs") {
        target
    } else {
        target
            .ancestors()
            .skip(1)
            .find(|path| path.join("exercises.json").is_file())
            .unwrap_or(target)
    };
    validate_path_with_catalog(target, options, &vault.join("exercises.json"))
}

/// Validates a file or directory against the custom exercises in `catalog_path`.
pub fn validate_path_with_catalog(
    target: &Path,
    options: &ValidateOptions,
    catalog_path: &Path,
) -> Report {
    let known = catalog::custom_names(catalog_path);
    let mut files = Vec::new();
    if target.is_dir() {
        let mut found = Vec::new();
        walk(target, target, &mut found);
        // `syntax validate programs/` checks the files in that folder too.
        let in_programs = target
            .canonicalize()
            .ok()
            .and_then(|path| path.file_name().map(|name| name == "programs"))
            .unwrap_or(false);
        for (rel, path) in found {
            // goals.md and schedule.md count only at the vault root.
            let kind = classify(Path::new(&rel))
                .filter(|kind| {
                    !matches!(kind, FileKind::Goals | FileKind::Schedule) || !rel.contains('/')
                })
                .or_else(|| (in_programs && rel.ends_with(".md")).then_some(FileKind::Program));
            if let Some(kind) = kind {
                files.push(validate_file_with_catalog(&path, rel, kind, &known));
            }
        }
    } else {
        // An explicit Markdown file that is not a workout or next.md is
        // checked as a program.
        let kind = classify(target).unwrap_or(FileKind::Program);
        files.push(validate_file_with_catalog(
            target,
            target.display().to_string(),
            kind,
            &known,
        ));
    }
    Report {
        root: target.display().to_string(),
        strict: options.strict,
        files,
    }
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(root, &path, out),
            Ok(_) => {
                let rel = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((rel, path));
            }
            Err(_) => {}
        }
    }
}

/// Validates one file; `display` is the path shown in findings.
pub fn validate_file(path: &Path, display: String, kind: FileKind) -> FileReport {
    let known = path
        .ancestors()
        .skip(1)
        .map(|parent| parent.join("exercises.json"))
        .find(|catalog| catalog.is_file())
        .map_or_else(HashSet::new, |path| catalog::custom_names(&path));
    validate_file_with_catalog(path, display, kind, &known)
}

fn validate_file_with_catalog(
    path: &Path,
    display: String,
    kind: FileKind,
    known: &HashSet<String>,
) -> FileReport {
    let mut report = FileReport {
        path: display,
        kind,
        errors: Vec::new(),
        warnings: Vec::new(),
    };
    let source = match fs::read(path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(source) => source,
            Err(_) => {
                report
                    .errors
                    .push(Issue::new(None, "file is not valid UTF-8"));
                return report;
            }
        },
        Err(err) => {
            report.errors.push(Issue::new(None, err.to_string()));
            return report;
        }
    };
    match kind {
        FileKind::Workout => check_workout(path, &source, &mut report),
        FileKind::Exercises => {
            report.errors.extend(catalog::validate_source(&source));
        }
        FileKind::Goals => {
            let goals = Goals::parse(&source);
            report.errors.extend(goals.errors);
            report.warnings.extend(goals.warnings);
        }
        FileKind::Schedule => {
            let schedule = Schedule::parse(&source);
            report.errors.extend(schedule.errors.iter().cloned());
            report.warnings.extend(schedule.warnings.iter().cloned());
            let names = schedule
                .between(None, None, None)
                .into_iter()
                .flat_map(|entry| entry.exercises.iter().map(|e| e.name.as_str()));
            warn_unknown_exercises(names, known, &mut report);
            let root = path.parent().unwrap_or(Path::new("."));
            let goal_ids = Goals::read(&root.join("goals.md"))
                .map(|goals| goals.ids())
                .unwrap_or_default();
            report.warnings.extend(
                schedule.reference_warnings(&goal_ids, &routine_names(&root.join("programs"))),
            );
        }
        FileKind::Next | FileKind::Program => {
            let plan = Plan::parse(&source);
            report.errors.extend(plan.errors);
            report.warnings.extend(plan.warnings);
            warn_unknown_exercises(
                plan.exercises.iter().map(|e| e.name.as_str()),
                known,
                &mut report,
            );
            // The workout parser still catches structural problems that a
            // plan shares with a workout file.
            let doc = MarkdownDocument::parse(&source);
            for diagnostic in doc.diagnostics() {
                if matches!(
                    diagnostic.construct,
                    Unpreserved::UnclosedFence | Unpreserved::MixedNewlines
                ) {
                    report.errors.push(Issue::new(
                        Some(diagnostic.line),
                        diagnostic.message.clone(),
                    ));
                }
            }
        }
    }
    report
}

fn warn_unknown_exercises<'a>(
    names: impl Iterator<Item = &'a str>,
    known: &HashSet<String>,
    report: &mut FileReport,
) {
    let mut warned = HashSet::new();
    for name in names {
        let key = catalog::match_key(name);
        if !known.contains(&key) && catalog::standard_match(name).is_none() && warned.insert(key) {
            report.warnings.push(Issue::new(
                None,
                format!("unknown exercise `{name}`; register it with `syntax exercises add`"),
            ));
        }
    }
}

/// File stems and `#` titles of the `.md` files directly in `dir`.
fn routine_names(dir: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = file.strip_suffix(".md") else {
            continue;
        };
        if file.starts_with('.') || !path.is_file() {
            continue;
        }
        names.push(stem.to_string());
        if let Ok(source) = fs::read_to_string(&path)
            && let Some(title) = Plan::parse(&source).title
        {
            names.push(title);
        }
    }
    names
}

fn check_workout(path: &Path, source: &str, report: &mut FileReport) {
    if source.trim().is_empty() {
        report
            .errors
            .push(Issue::new(None, "workout file is empty"));
        return;
    }
    let doc = MarkdownDocument::parse(source);
    match doc.heading() {
        None => report
            .errors
            .push(Issue::new(None, "missing `# YYYY-MM-DD Title` heading")),
        Some(heading) => {
            if let Some(date) = &heading.date
                && parse_date(date).is_none()
            {
                report.errors.push(Issue::new(
                    Some(1),
                    format!("heading date `{date}` is not a real date"),
                ));
            }
        }
    }
    if workout_date(&doc, path).is_none() && doc.heading().is_some() {
        report.warnings.push(Issue::new(
            None,
            "no YYYY-MM-DD date in the heading or file name; excluded from date windows",
        ));
    }
    for diagnostic in doc.diagnostics() {
        let issue = Issue::new(Some(diagnostic.line), diagnostic.message.clone());
        match diagnostic.construct {
            Unpreserved::Streams | Unpreserved::Laps | Unpreserved::OtherFence => {}
            Unpreserved::UnclosedFence | Unpreserved::MixedNewlines | Unpreserved::ExtraHeading => {
                report.errors.push(issue)
            }
            Unpreserved::UnparsedSet | Unpreserved::UnattachedList | Unpreserved::UnknownLine => {
                report.warnings.push(issue)
            }
        }
    }
    let exercises = doc.exercises();
    if exercises.is_empty() && doc.heading().is_some() {
        report
            .warnings
            .push(Issue::new(None, "workout has no exercises"));
    }
    for exercise in &exercises {
        for set in &exercise.sets {
            if let Some(rpe) = set.parsed.rpe
                && rpe > 10.0
            {
                report.errors.push(Issue::new(
                    None,
                    format!(
                        "{}: set {} has @RPE{rpe}, above the 0–10 scale: {}",
                        exercise.name,
                        set.index + 1,
                        set.raw
                    ),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(src: &str) -> FileReport {
        let mut report = FileReport {
            path: "x".into(),
            kind: FileKind::Workout,
            errors: vec![],
            warnings: vec![],
        };
        check_workout(Path::new("workouts/x.workout.md"), src, &mut report);
        report
    }

    #[test]
    fn clean_workout_has_no_findings() {
        let report =
            check("# 2026-06-01 A\n\n## Bench\n- 60kg × 5\n\n```streams:heartrate\n0,1\n```\n");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    }

    #[test]
    fn structural_problems_are_errors() {
        assert!(!check("").errors.is_empty());
        assert!(!check("  \n").errors.is_empty());
        assert!(!check("## Bench\n- 60 × 5\n").errors.is_empty());
        assert!(
            !check("# 2026-02-30 A\n\n## Bench\n- 60 × 5\n")
                .errors
                .is_empty()
        );
        assert!(
            !check("# 2026-06-01 A\n\n## B\n- 60 × 5 @RPE12\n")
                .errors
                .is_empty()
        );
        assert!(
            !check("# 2026-06-01 A\n\n## B\n- 60 × 5\n```laps\n")
                .errors
                .is_empty()
        );
    }

    #[test]
    fn unreadable_lines_are_warnings() {
        let report = check("# 2026-06-01 A\n\n## B\n- not-a-set\nbodyweight:\n");
        assert!(report.errors.is_empty());
        assert_eq!(report.warnings.len(), 2);
        assert_eq!(report.warnings[0].line, Some(4));
    }

    #[test]
    fn classification() {
        assert_eq!(
            classify(Path::new("workouts/a.workout.md")),
            Some(FileKind::Workout)
        );
        assert_eq!(classify(Path::new("next.md")), Some(FileKind::Next));
        assert_eq!(
            classify(Path::new("programs/p.md")),
            Some(FileKind::Program)
        );
        assert_eq!(
            classify(Path::new("exercises.json")),
            Some(FileKind::Exercises)
        );
        assert_eq!(classify(Path::new("goals.md")), Some(FileKind::Goals));
        assert_eq!(classify(Path::new("schedule.md")), Some(FileKind::Schedule));
        assert_eq!(
            classify(Path::new("programs/goals.md")),
            Some(FileKind::Program)
        );
        assert_eq!(classify(Path::new("coach.md")), None);
        assert_eq!(classify(Path::new("README.md")), None);
    }
}
