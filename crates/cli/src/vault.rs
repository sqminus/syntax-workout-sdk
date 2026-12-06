//! Reading a Syntax vault.
//!
//! ```text
//! <vault>/workouts/**/*.workout.md
//! <vault>/programs/**/*.md
//! <vault>/next.md  coach.md  preferences.md  body.md
//! <vault>/exercises.json   (optional custom exercises with aliases)
//! ```

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use syntax_workout_core::stats::{estimate_1rm, lbs_to_kg};
use syntax_workout_markdown::{MarkdownDocument, MassUnit, SetBody, SetUnit};

use crate::catalog::{CatalogExercise, load_catalog};
use crate::date::parse_date;
use crate::plan::{Plan, collapse_ws};

/// A vault on disk.
#[derive(Debug, Clone)]
pub struct Vault {
    /// Vault root directory.
    pub root: PathBuf,
}

/// A file that could not be read as a workout or program.
#[derive(Debug, Clone)]
pub struct LoadIssue {
    /// Vault-relative path.
    pub path: String,
    /// Why the file could not be read.
    pub message: String,
}

/// One set of a logged workout.
#[derive(Debug, Clone, PartialEq)]
pub struct SetRecord {
    /// Position within the exercise, from 0.
    pub index: usize,
    /// Set line text after `- `.
    pub raw: String,
    /// Marked `*warmup*`.
    pub warmup: bool,
    /// `@RPE` value.
    pub rpe: Option<f64>,
    /// Kilograms. `None` for bodyweight, timed, distance, and labeled sets.
    pub weight_kg: Option<f64>,
    /// Repetitions, for load and bodyweight sets.
    pub reps: Option<u32>,
    /// Bodyweight (`BW`) set.
    pub bodyweight: bool,
}

impl SetRecord {
    /// Working (non-warmup) load in kilograms × reps.
    pub fn volume_kg(&self) -> f64 {
        match (self.weight_kg, self.reps) {
            (Some(weight), Some(reps)) if !self.warmup => weight * f64::from(reps),
            _ => 0.0,
        }
    }

    /// Estimated 1RM via [`syntax_workout_core::stats::estimate_1rm`] for a
    /// set with a positive weight and reps.
    pub fn e1rm(&self) -> Option<f64> {
        match (self.weight_kg, self.reps) {
            (Some(weight), Some(reps)) if weight > 0.0 && reps > 0 => {
                Some(estimate_1rm(weight, reps))
            }
            _ => None,
        }
    }
}

/// One exercise of a logged workout.
#[derive(Debug, Clone)]
pub struct ExerciseRecord {
    /// Name with heading numbering removed.
    pub name: String,
    /// Sets the parser could read.
    pub sets: Vec<SetRecord>,
}

/// One `.workout.md` file.
#[derive(Debug, Clone)]
pub struct WorkoutRecord {
    /// Vault-relative path with `/` separators.
    pub path: String,
    /// `YYYY-MM-DD` from the heading or file name.
    pub date: Option<String>,
    /// `date` as days since the Unix epoch.
    pub day: Option<i64>,
    /// Heading title, or the file stem when empty.
    pub title: String,
    /// Exercises in source order.
    pub exercises: Vec<ExerciseRecord>,
}

impl WorkoutRecord {
    /// Sets that are not warmups.
    pub fn working_sets(&self) -> usize {
        self.exercises
            .iter()
            .flat_map(|exercise| &exercise.sets)
            .filter(|set| !set.warmup)
            .count()
    }

    /// Working volume in kilograms.
    pub fn volume_kg(&self) -> f64 {
        self.exercises
            .iter()
            .flat_map(|exercise| &exercise.sets)
            .map(SetRecord::volume_kg)
            .sum()
    }
}

/// One `programs/**/*.md` file.
#[derive(Debug, Clone)]
pub struct ProgramRecord {
    /// Vault-relative path.
    pub path: String,
    /// Parsed plan.
    pub plan: Plan,
}

/// Case- and whitespace-insensitive key for an exercise name.
pub fn exercise_key(name: &str) -> String {
    collapse_ws(name).to_lowercase()
}

impl Vault {
    /// A vault rooted at `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `root/name`.
    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// `root/next.md`.
    pub fn next_path(&self) -> PathBuf {
        self.path("next.md")
    }

    /// `root/exercises.json`.
    pub fn exercises_path(&self) -> PathBuf {
        self.path("exercises.json")
    }

    /// `root/programs`.
    pub fn programs_dir(&self) -> PathBuf {
        self.path("programs")
    }

    /// `path` relative to the root, with `/` separators.
    pub fn rel(&self, path: &Path) -> String {
        let rel = path.strip_prefix(&self.root).unwrap_or(path);
        rel.components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Workouts sorted oldest first (undated first), then by path.
    pub fn workouts(&self) -> (Vec<WorkoutRecord>, Vec<LoadIssue>) {
        let mut files = Vec::new();
        collect_files(&self.path("workouts"), ".workout.md", &mut files);
        let mut records = Vec::new();
        let mut issues = Vec::new();
        for file in files {
            let rel = self.rel(&file);
            match fs::read_to_string(&file) {
                Ok(source) => records.push(workout_from_source(rel, &file, &source)),
                Err(err) => issues.push(LoadIssue {
                    path: rel,
                    message: err.to_string(),
                }),
            }
        }
        records.sort_by(|a, b| (a.day, &a.path).cmp(&(b.day, &b.path)));
        (records, issues)
    }

    /// Every program in file-name order, plus files that could not be read.
    pub fn programs(&self) -> (Vec<ProgramRecord>, Vec<LoadIssue>) {
        let mut files = Vec::new();
        collect_files(&self.path("programs"), ".md", &mut files);
        let mut records = Vec::new();
        let mut issues = Vec::new();
        for file in files {
            let rel = self.rel(&file);
            match fs::read_to_string(&file) {
                Ok(source) => records.push(ProgramRecord {
                    path: rel,
                    plan: Plan::parse(&source),
                }),
                Err(err) => issues.push(LoadIssue {
                    path: rel,
                    message: err.to_string(),
                }),
            }
        }
        (records, issues)
    }

    /// `exercises.json` alias key → canonical custom name.
    pub fn aliases(&self) -> HashMap<String, String> {
        aliases_from_catalog(&load_catalog(&self.exercises_path()).unwrap_or_default())
    }

    /// Exercise index over workouts, programs, and `exercises.json`.
    pub fn exercise_index(&self) -> ExerciseIndex {
        self.index_with_catalog(&load_catalog(&self.exercises_path()).unwrap_or_default())
    }

    /// Exercise index over workouts, programs, and `catalog`.
    pub fn index_with_catalog(&self, catalog: &[CatalogExercise]) -> ExerciseIndex {
        let (workouts, _) = self.workouts();
        let (programs, _) = self.programs();
        ExerciseIndex::build_with_catalog(&workouts, &programs, catalog)
    }
}

fn collect_files(dir: &Path, suffix: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_files(&path, suffix, out);
        } else if name.ends_with(suffix) {
            out.push(path);
        }
    }
}

/// The ISO date in the heading, else a `YYYY-MM-DD` file name prefix.
pub fn workout_date(doc: &MarkdownDocument, file: &Path) -> Option<String> {
    if let Some(date) = doc.heading().and_then(|heading| heading.date)
        && parse_date(&date).is_some()
    {
        return Some(date);
    }
    let name = file.file_name()?.to_str()?;
    let prefix = name.get(..10)?;
    parse_date(prefix).map(|_| prefix.to_string())
}

/// Reads one workout. Never fails; lines the parser cannot read are skipped.
pub fn workout_from_source(path: String, file: &Path, source: &str) -> WorkoutRecord {
    let doc = MarkdownDocument::parse(source);
    let date = workout_date(&doc, file);
    let title = doc
        .heading()
        .map(|heading| heading.title)
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| {
            file.file_name()
                .map(|name| {
                    name.to_string_lossy()
                        .trim_end_matches(".workout.md")
                        .to_string()
                })
                .unwrap_or_default()
        });
    let exercises = doc
        .exercises()
        .into_iter()
        .map(|exercise| ExerciseRecord {
            name: collapse_ws(&exercise.name),
            sets: exercise
                .sets
                .into_iter()
                .map(|set| {
                    let (weight_kg, reps, bodyweight) = match set.parsed.body {
                        SetBody::Load {
                            weight, unit, reps, ..
                        } => match unit {
                            SetUnit::Kg => (weight, Some(reps), false),
                            SetUnit::Lbs => (weight.map(lbs_to_kg), Some(reps), false),
                            SetUnit::Bodyweight => (None, Some(reps), true),
                        },
                        SetBody::Cardio {
                            load: Some(load), ..
                        } => {
                            // Loaded carries/sled pushes: mass but no reps.
                            let kg = match load.unit {
                                MassUnit::Kg => load.weight,
                                MassUnit::Lbs => lbs_to_kg(load.weight),
                            };
                            (Some(kg), None, false)
                        }
                        _ => (None, None, false),
                    };
                    SetRecord {
                        index: set.index,
                        raw: set.raw,
                        warmup: set.parsed.warmup,
                        rpe: set.parsed.rpe,
                        weight_kg,
                        reps,
                        bodyweight,
                    }
                })
                .collect(),
        })
        .collect();
    WorkoutRecord {
        day: date.as_deref().and_then(parse_date),
        date,
        path,
        title,
        exercises,
    }
}

/// One deduplicated exercise in an [`ExerciseIndex`].
#[derive(Debug, Clone, Default)]
pub struct ExerciseEntry {
    /// Display spelling: the custom name, else the most-used spelling.
    pub canonical: String,
    /// Spelling → (occurrences in workouts, latest day seen).
    spellings: BTreeMap<String, (usize, Option<i64>)>,
    /// Workouts that include the exercise.
    pub sessions: usize,
    /// Day of the most recent such workout.
    pub last_day: Option<i64>,
    /// Date of the most recent such workout.
    pub last_date: Option<String>,
    /// Programs that list the exercise.
    pub programs: Vec<String>,
    /// Defined in `exercises.json` as custom.
    pub custom: bool,
    /// Catalog `id`.
    pub id: Option<String>,
    /// Catalog `type`.
    pub exercise_type: Option<String>,
    /// Catalog primary muscles.
    pub primary_muscles: Option<Vec<String>>,
    /// Catalog secondary muscles.
    pub secondary_muscles: Option<Vec<String>>,
    /// Catalog equipment.
    pub equipment: Option<Vec<String>>,
    /// Catalog variants.
    pub variants: Option<Vec<String>>,
}

/// Alias key → canonical name, for every catalog name and alias.
pub fn aliases_from_catalog(catalog: &[CatalogExercise]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for exercise in catalog {
        let canonical = collapse_ws(&exercise.name);
        if canonical.is_empty() {
            continue;
        }
        for alias in &exercise.aliases {
            map.insert(exercise_key(alias), canonical.clone());
        }
        map.insert(exercise_key(&canonical), canonical);
    }
    map
}

/// Deduplicated exercise names across workouts, programs, and custom
/// exercises.
#[derive(Debug, Clone, Default)]
pub struct ExerciseIndex {
    /// Entries by [`exercise_key`].
    pub entries: BTreeMap<String, ExerciseEntry>,
    aliases: HashMap<String, String>,
}

impl ExerciseIndex {
    /// Builds the index and merges catalog fields into it.
    pub fn build_with_catalog(
        workouts: &[WorkoutRecord],
        programs: &[ProgramRecord],
        catalog: &[CatalogExercise],
    ) -> Self {
        let mut index = Self::build(workouts, programs, aliases_from_catalog(catalog));
        for item in catalog {
            let key = exercise_key(&item.name);
            let entry = index.entries.entry(key).or_default();
            entry.canonical = item.name.clone();
            entry.custom = item.custom;
            if !item.id.is_empty() {
                entry.id = Some(item.id.clone());
            }
            if item.exercise_type.is_some() {
                entry.exercise_type = item.exercise_type.clone();
            }
            if item.primary_muscles.is_some() {
                entry.primary_muscles = item.primary_muscles.clone();
            }
            if item.secondary_muscles.is_some() {
                entry.secondary_muscles = item.secondary_muscles.clone();
            }
            if item.equipment.is_some() {
                entry.equipment = item.equipment.clone();
            }
            if item.variants.is_some() {
                entry.variants = item.variants.clone();
            }
        }
        index
    }

    /// Builds the index from workouts and programs, resolving `aliases`.
    pub fn build(
        workouts: &[WorkoutRecord],
        programs: &[ProgramRecord],
        aliases: HashMap<String, String>,
    ) -> Self {
        let mut index = ExerciseIndex {
            entries: BTreeMap::new(),
            aliases,
        };
        for workout in workouts {
            let mut seen = Vec::new();
            for exercise in &workout.exercises {
                let key = index.key_for(&exercise.name);
                let entry = index.entries.entry(key.clone()).or_default();
                let spelling = entry.spellings.entry(exercise.name.clone()).or_default();
                spelling.0 += 1;
                spelling.1 = spelling.1.max(workout.day);
                if !seen.contains(&key) {
                    seen.push(key);
                    entry.sessions += 1;
                    if workout.day >= entry.last_day && workout.day.is_some() {
                        entry.last_day = workout.day;
                        entry.last_date = workout.date.clone();
                    }
                }
            }
        }
        for program in programs {
            for exercise in &program.plan.exercises {
                let key = index.key_for(&exercise.name);
                let entry = index.entries.entry(key).or_default();
                entry
                    .spellings
                    .entry(exercise.name.clone())
                    .or_insert((0, None));
                if !entry.programs.contains(&program.path) {
                    entry.programs.push(program.path.clone());
                }
            }
        }
        let custom: Vec<String> = index.aliases.values().cloned().collect();
        for name in custom {
            if let Some(entry) = index.entries.get_mut(&exercise_key(&name)) {
                entry.custom = true;
                entry.canonical = name;
            }
        }
        for entry in index.entries.values_mut() {
            if entry.canonical.is_empty() {
                // Most used spelling, then most recent, then alphabetical.
                entry.canonical = entry
                    .spellings
                    .iter()
                    .max_by(|a, b| a.1.cmp(b.1).then_with(|| b.0.cmp(a.0)))
                    .map(|(name, _)| name.clone())
                    .unwrap_or_default();
            }
        }
        index
    }

    /// The index key for a name, following `exercises.json` aliases.
    pub fn key_for(&self, name: &str) -> String {
        let key = exercise_key(name);
        match self.aliases.get(&key) {
            Some(canonical) => exercise_key(canonical),
            None => key,
        }
    }

    /// The entry for `name`, following aliases.
    pub fn get(&self, name: &str) -> Option<&ExerciseEntry> {
        self.entries.get(&self.key_for(name))
    }

    /// Canonical spelling for a known exercise.
    pub fn canonical(&self, name: &str) -> Option<String> {
        if let Some(entry) = self.get(name) {
            return Some(entry.canonical.clone());
        }
        self.aliases.get(&exercise_key(name)).cloned()
    }

    /// Up to five known names that contain the query, for error hints.
    pub fn suggestions(&self, name: &str) -> Vec<String> {
        let query = exercise_key(name);
        let words: Vec<&str> = query.split(' ').filter(|word| word.len() > 2).collect();
        self.entries
            .iter()
            .filter(|(key, _)| key.contains(&query) || words.iter().any(|word| key.contains(word)))
            .map(|(_, entry)| entry.canonical.clone())
            .take(5)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workout(path: &str, src: &str) -> WorkoutRecord {
        workout_from_source(path.into(), Path::new(path), src)
    }

    #[test]
    fn converts_units_and_skips_warmups_in_volume() {
        let w = workout(
            "workouts/a.workout.md",
            "# 2026-06-02 Units\n\n## Bench Press\n- 40kg × 10 *warmup*\n- 60kg × 5\n- 135lbs × 5\n\n## Pull-ups\n- BW × 8\n\n## Plank\n- 45s\n",
        );
        assert_eq!(w.date.as_deref(), Some("2026-06-02"));
        assert_eq!(w.working_sets(), 4);
        let expected = 300.0 + lbs_to_kg(135.0) * 5.0;
        assert!((w.volume_kg() - expected).abs() < 1e-9);
        let pullups = &w.exercises[1].sets[0];
        assert!(pullups.bodyweight);
        assert_eq!(pullups.reps, Some(8));
        assert_eq!(pullups.e1rm(), None);
    }

    #[test]
    fn date_falls_back_to_file_name_and_title_to_stem() {
        let w = workout(
            "workouts/2026-06-04_0900.workout.md",
            "## Squat\n- 100 × 5\n",
        );
        assert_eq!(w.date.as_deref(), Some("2026-06-04"));
        assert_eq!(w.title, "2026-06-04_0900");
        let w = workout("workouts/quick.workout.md", "# Quick\n");
        assert_eq!(w.date, None);
    }

    #[test]
    fn set_e1rm_delegates_to_core_estimate_1rm() {
        let w = workout(
            "workouts/a.workout.md",
            "# 2026-06-02 Max\n\n## Bench Press\n- 100kg × 1\n- 100kg × 5\n",
        );
        let sets = &w.exercises[0].sets;
        assert_eq!(sets[0].e1rm(), Some(100.0));
        assert!((sets[1].e1rm().unwrap() - 116.666_666_666_666_67).abs() < 1e-9);
    }

    #[test]
    fn index_dedupes_case_and_whitespace_and_prefers_common_spelling() {
        let ws = vec![
            workout("a", "# 2026-01-01 A\n\n## bench press\n- 60 × 5\n"),
            workout(
                "b",
                "# 2026-01-02 B\n\n## Bench Press\n- 60 × 5\n\n## Bench  Press\n- 60 × 5\n",
            ),
            workout("c", "# 2026-01-03 C\n\n## Bench Press\n- 60 × 5\n"),
        ];
        let index = ExerciseIndex::build(&ws, &[], HashMap::new());
        assert_eq!(index.entries.len(), 1);
        let entry = index.get("BENCH PRESS").unwrap();
        assert_eq!(entry.canonical, "Bench Press");
        assert_eq!(entry.sessions, 3);
        assert_eq!(entry.last_date.as_deref(), Some("2026-01-03"));
    }

    #[test]
    fn aliases_map_to_custom_names() {
        let mut aliases = HashMap::new();
        aliases.insert("example seated row".into(), "Example Cable Row".into());
        aliases.insert("example cable row".into(), "Example Cable Row".into());
        let ws = vec![workout(
            "a",
            "# 2026-01-01 A\n\n## example seated row\n- 30 × 10\n",
        )];
        let index = ExerciseIndex::build(&ws, &[], aliases);
        assert_eq!(
            index.canonical("Example Seated Row").as_deref(),
            Some("Example Cable Row")
        );
        assert!(index.get("example cable row").unwrap().custom);
    }
}
