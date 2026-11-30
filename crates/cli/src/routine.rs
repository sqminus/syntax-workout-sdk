//! Routine files under `<vault>/programs/<slug>.md`.
//!
//! Format and slug rules match `SyntaxApp/Start/RoutineFile.swift`.

use serde_json::{Value, json};

use crate::plan::{Plan, PlanExercise, collapse_ws};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineTarget {
    pub muscle: String,
    pub percent: u32,
}

impl RoutineTarget {
    pub fn to_json(&self) -> Value {
        json!({ "muscle": self.muscle, "percent": self.percent })
    }
}

/// Matches `RoutineFile.slug(_:)`: collapse whitespace, lowercase, collapse
/// each run of non-ASCII-alphanumeric chars into one `-`, strip trailing `-`.
pub fn slug(name: &str) -> String {
    let mut output = String::new();
    let mut pending_dash = false;
    for ch in collapse_ws(name).to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            output.push(ch);
            pending_dash = false;
        } else if !output.is_empty() && !pending_dash {
            output.push('-');
            pending_dash = true;
        }
    }
    if output.ends_with('-') {
        output.pop();
    }
    output
}

/// Parses `muscle:percent` (e.g. `chest:100` or `upper back: 50`).
pub fn parse_target_spec(spec: &str) -> Result<RoutineTarget, String> {
    if spec.contains(['\n', '\r']) {
        return Err("target must be a single line".into());
    }
    let Some((raw_muscle, raw_percent)) = spec.rsplit_once(':') else {
        return Err(format!(
            "target must be `muscle:percent`, got `{}`",
            spec.trim()
        ));
    };
    let muscle = collapse_ws(raw_muscle);
    if muscle.is_empty() {
        return Err(format!("target muscle is empty in `{}`", spec.trim()));
    }
    let percent: u32 = raw_percent.trim().parse().map_err(|_| {
        format!(
            "target percent must be a non-negative integer, got `{}`",
            raw_percent.trim()
        )
    })?;
    Ok(RoutineTarget { muscle, percent })
}

/// Parses `- muscle: percent` lines under `## Targets`.
pub fn parse_targets(source: &str) -> Vec<RoutineTarget> {
    let mut targets = Vec::new();
    let mut in_targets = false;
    for raw in source.lines() {
        let line = raw.trim();
        if let Some(heading) = line.strip_prefix("## ") {
            in_targets = heading.trim().eq_ignore_ascii_case("targets");
            continue;
        }
        if line.starts_with("# ") {
            in_targets = false;
            continue;
        }
        if !in_targets {
            continue;
        }
        if let Some(body) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
            && let Ok(target) = parse_target_spec(body)
        {
            targets.push(target);
        }
    }
    targets
}

/// Renders a routine in `RoutineFile.swift` format:
///
/// ```markdown
/// # <Title>
///
/// ## Exercises
/// - <Exercise 1>
/// - <Exercise 2>
/// ```
///
/// Appends a `## Targets` section when `targets` is non-empty.
pub fn render(title: &str, exercises: &[PlanExercise], targets: &[RoutineTarget]) -> String {
    let mut out = format!("# {title}\n\n## Exercises\n");
    for exercise in exercises {
        match &exercise.target {
            Some(target) => out.push_str(&format!("- {} | {target}\n", exercise.name)),
            None => out.push_str(&format!("- {}\n", exercise.name)),
        }
    }
    if !targets.is_empty() {
        out.push_str("\n## Targets\n");
        for target in targets {
            out.push_str(&format!("- {}: {}\n", target.muscle, target.percent));
        }
    }
    out
}

pub fn file_slug(rel_path: &str) -> String {
    let name = rel_path.rsplit('/').next().unwrap_or(rel_path);
    name.strip_suffix(".md").unwrap_or(name).to_string()
}

pub fn routine_title(plan: &Plan, fallback_slug: &str) -> String {
    plan.title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| fallback_slug.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_matches_swift_routine_file() {
        assert_eq!(slug("Push Day A"), "push-day-a");
        assert_eq!(slug("  Upper / Lower (1)  "), "upper-lower-1");
        assert_eq!(slug("Legs---"), "legs");
        assert_eq!(slug("!!!"), "");
    }

    #[test]
    fn render_and_parse_targets_round_trip() {
        let exercises = vec![
            PlanExercise {
                name: "Bench Press".into(),
                target: None,
            },
            PlanExercise {
                name: "Overhead Press".into(),
                target: Some("3x8".into()),
            },
        ];
        let targets = vec![
            RoutineTarget {
                muscle: "chest".into(),
                percent: 70,
            },
            RoutineTarget {
                muscle: "shoulders".into(),
                percent: 30,
            },
        ];
        let md = render("Push A", &exercises, &targets);
        assert_eq!(
            md,
            "# Push A\n\n## Exercises\n- Bench Press\n- Overhead Press | 3x8\n\n## Targets\n- chest: 70\n- shoulders: 30\n"
        );
        let plan = Plan::parse(&md);
        assert!(plan.errors.is_empty(), "{:?}", plan.errors);
        assert_eq!(plan.title.as_deref(), Some("Push A"));
        assert_eq!(plan.exercises, exercises);
        assert_eq!(parse_targets(&md), targets);
    }

    #[test]
    fn render_without_targets_matches_swift_format() {
        let exercises = vec![
            PlanExercise {
                name: "Squat".into(),
                target: None,
            },
            PlanExercise {
                name: "Lunge".into(),
                target: None,
            },
        ];
        assert_eq!(
            render("Legs", &exercises, &[]),
            "# Legs\n\n## Exercises\n- Squat\n- Lunge\n"
        );
    }

    #[test]
    fn parse_target_spec_validates() {
        assert_eq!(
            parse_target_spec("chest: 100").unwrap(),
            RoutineTarget {
                muscle: "chest".into(),
                percent: 100
            }
        );
        assert!(parse_target_spec("chest").is_err());
        assert!(parse_target_spec(":100").is_err());
        assert!(parse_target_spec("chest:-5").is_err());
        assert!(parse_target_spec("chest:abc").is_err());
    }
}
