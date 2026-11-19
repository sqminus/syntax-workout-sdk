use crate::grammar::{canonical_distance, format_num, is_duration_token, parse_set_body};
use crate::model::{
    BlockKind, Diagnostic, Editability, ExerciseRef, MarkdownDocument, MassUnit, ParsedSet,
    SetBody, SetUnit,
};

/// One new set, addressed by the exercise index in this parse of this source.
#[derive(Debug, Clone, PartialEq)]
pub struct AddSet {
    pub exercise: ExerciseRef,
    pub set: SetDraft,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetDraft {
    pub weight: Option<f64>,
    pub unit: Option<MassUnit>,
    pub bodyweight: bool,
    pub reps: Option<u32>,
    pub rpe: Option<f64>,
    pub warmup: bool,
    pub note: Option<String>,
    pub duration: Option<String>,
    pub distance: Option<String>,
}

impl SetDraft {
    pub fn kg(weight: f64, reps: u32) -> Self {
        Self::load(MassUnit::Kg, weight, reps)
    }

    pub fn lbs(weight: f64, reps: u32) -> Self {
        Self::load(MassUnit::Lbs, weight, reps)
    }

    pub fn bodyweight(reps: u32) -> Self {
        Self {
            bodyweight: true,
            reps: Some(reps),
            ..Self::empty()
        }
    }

    pub fn duration(duration: impl Into<String>) -> Self {
        Self {
            duration: Some(duration.into()),
            ..Self::empty()
        }
    }

    pub fn distance(distance: impl Into<String>) -> Self {
        Self {
            distance: Some(distance.into()),
            ..Self::empty()
        }
    }

    pub fn cardio(distance: impl Into<String>, duration: impl Into<String>) -> Self {
        Self {
            distance: Some(distance.into()),
            duration: Some(duration.into()),
            ..Self::empty()
        }
    }

    /// Distance × time with one trailing `@<weight><unit>`.
    pub fn loaded_cardio(
        distance: impl Into<String>,
        duration: impl Into<String>,
        unit: MassUnit,
        weight: f64,
    ) -> Self {
        Self {
            weight: Some(weight),
            unit: Some(unit),
            distance: Some(distance.into()),
            duration: Some(duration.into()),
            ..Self::empty()
        }
    }

    pub fn rpe(mut self, rpe: f64) -> Self {
        self.rpe = Some(rpe);
        self
    }

    pub fn warmup(mut self) -> Self {
        self.warmup = true;
        self
    }

    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    fn load(unit: MassUnit, weight: f64, reps: u32) -> Self {
        Self {
            weight: Some(weight),
            unit: Some(unit),
            reps: Some(reps),
            ..Self::empty()
        }
    }

    fn empty() -> Self {
        Self {
            weight: None,
            unit: None,
            bodyweight: false,
            reps: None,
            rpe: None,
            warmup: false,
            note: None,
            duration: None,
            distance: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum EditError {
    ReadOnly { diagnostics: Vec<Diagnostic> },
    UnknownExercise { index: usize, exercise_count: usize },
    InvalidSet { reason: String },
}

impl MarkdownDocument {
    pub fn apply(&mut self, command: AddSet) -> Result<(), EditError> {
        apply_add_set(self, command)
    }
}

fn apply_add_set(doc: &mut MarkdownDocument, command: AddSet) -> Result<(), EditError> {
    if let Editability::ReadOnly { diagnostics } = &doc.editability {
        return Err(EditError::ReadOnly {
            diagnostics: diagnostics.clone(),
        });
    }
    let line = format_set(&command.set)?;
    let newline = preferred_newline(&doc.source);
    let at = insertion_point(doc, command.exercise)?;
    let mut next = String::with_capacity(doc.source.len() + line.len() + newline.len() * 2 + 2);
    next.push_str(&doc.source[..at]);
    if at > 0 && !doc.source[..at].ends_with(['\n', '\r']) {
        next.push_str(newline);
    }
    next.push_str("- ");
    next.push_str(&line);
    next.push_str(newline);
    next.push_str(&doc.source[at..]);

    let parsed = MarkdownDocument::parse(&next);
    if let Editability::ReadOnly { diagnostics } = &parsed.editability {
        return Err(EditError::InvalidSet {
            reason: format!(
                "written set did not leave the document editable: {}",
                diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        });
    }
    *doc = parsed;
    Ok(())
}

fn insertion_point(doc: &MarkdownDocument, exercise: ExerciseRef) -> Result<usize, EditError> {
    let mut seen = 0usize;
    let mut found = false;
    let mut insert_at = 0usize;
    for block in &doc.blocks {
        match &block.kind {
            BlockKind::Exercise { .. } => {
                if found {
                    return Ok(insert_at);
                }
                if seen == exercise.0 {
                    found = true;
                    insert_at = block.span.end;
                }
                seen += 1;
            }
            BlockKind::Set { .. } if found => insert_at = block.span.end,
            _ => {}
        }
    }
    if found {
        Ok(insert_at)
    } else {
        Err(EditError::UnknownExercise {
            index: exercise.0,
            exercise_count: seen,
        })
    }
}

fn preferred_newline(source: &str) -> &'static str {
    if source.contains("\r\n") {
        "\r\n"
    } else if source.contains('\r') {
        "\r"
    } else {
        "\n"
    }
}

fn format_set(draft: &SetDraft) -> Result<String, EditError> {
    if let Some(note) = &draft.note
        && (note.is_empty() || note.contains('"') || note.contains('\n') || note.contains('\r'))
    {
        return Err(invalid(
            "note must be a single line and cannot contain a double quote",
        ));
    }
    if draft.bodyweight && (draft.weight.is_some() || draft.unit.is_some()) {
        return Err(invalid("a bodyweight set does not take a weight"));
    }
    match (draft.weight, draft.unit) {
        (Some(_), None) | (None, Some(_)) => {
            return Err(invalid("weight and unit must be set together"));
        }
        _ => {}
    }
    if let Some(weight) = draft.weight
        && (!weight.is_finite() || weight < 0.0)
    {
        return Err(invalid("weight must be a non-negative finite number"));
    }
    if let Some(rpe) = draft.rpe
        && (!rpe.is_finite() || rpe < 0.0)
    {
        return Err(invalid("rpe must be a non-negative finite number"));
    }

    let has_reps = draft.reps.is_some();
    let duration = draft.duration.as_deref().filter(|value| !value.is_empty());
    let distance = draft.distance.as_deref().filter(|value| !value.is_empty());
    let loaded_distance = draft.weight.is_some()
        && !draft.bodyweight
        && !has_reps
        && distance.is_some()
        && duration.is_some();
    if !loaded_distance {
        let has_load = draft.bodyweight || draft.weight.is_some();
        if has_load && !has_reps {
            if draft.weight.is_some() && (distance.is_some() || duration.is_some()) {
                return Err(invalid(
                    "a loaded distance set needs both a distance and a duration",
                ));
            }
            return Err(invalid("a loaded set requires reps"));
        }
        if has_reps && !has_load {
            return Err(invalid("reps without a load are not written by AddSet"));
        }
        if has_load && (duration.is_some() || distance.is_some()) {
            return Err(invalid(
                "AddSet does not combine a loaded set with distance or duration",
            ));
        }
    }

    let mut parts = Vec::new();
    if draft.bodyweight {
        parts.push("BW".to_string());
        parts.push("×".to_string());
        parts.push(draft.reps.unwrap().to_string());
    } else if let (Some(distance), Some(duration)) = (distance, duration) {
        let distance = canonical_distance(distance)
            .ok_or_else(|| invalid("distance must be a number plus km, mi, or m"))?;
        if !is_duration_token(duration) {
            return Err(invalid("duration is not a supported token"));
        }
        if let (Some(weight), Some(unit)) = (draft.weight, draft.unit) {
            let unit = match unit {
                MassUnit::Kg => "kg",
                MassUnit::Lbs => "lbs",
            };
            parts.push(format!(
                "{distance} × {duration} @{}{unit}",
                format_num(weight)
            ));
        } else {
            parts.push(format!("{distance} × {duration}"));
        }
    } else if let (Some(weight), Some(unit)) = (draft.weight, draft.unit) {
        let unit = match unit {
            MassUnit::Kg => "kg",
            MassUnit::Lbs => "lbs",
        };
        parts.push(format!("{}{unit}", format_num(weight)));
        parts.push("×".to_string());
        parts.push(draft.reps.unwrap().to_string());
    } else if let Some(distance) = distance {
        let distance = canonical_distance(distance)
            .ok_or_else(|| invalid("distance must be a number plus km, mi, or m"))?;
        parts.push(distance);
    } else if let Some(duration) = duration {
        if !is_duration_token(duration) {
            return Err(invalid("duration is not a supported token"));
        }
        parts.push(duration.to_string());
    } else {
        return Err(invalid(
            "set needs a load and reps, a duration, or a distance",
        ));
    }

    if let Some(rpe) = draft.rpe {
        parts.push(format!("@RPE{}", format_num(rpe)));
    }
    if draft.warmup {
        parts.push("*warmup*".to_string());
    }
    if let Some(note) = &draft.note {
        parts.push(format!("\"{note}\""));
    }
    let formatted = parts.join(" ");
    match_draft(&formatted, draft)?;
    Ok(formatted)
}

fn match_draft(formatted: &str, draft: &SetDraft) -> Result<(), EditError> {
    let Some(parsed) = parse_set_body(formatted) else {
        return Err(invalid(
            "the canonical set line does not parse; it was not written",
        ));
    };
    if parsed.warmup != draft.warmup || parsed.note != draft.note || parsed.rpe != draft.rpe {
        return Err(invalid(
            "the canonical set line would not read back the requested annotations",
        ));
    }
    if !body_matches(&parsed, draft) {
        return Err(invalid(format!(
            "the canonical set line would not read back as requested: {formatted}"
        )));
    }
    Ok(())
}

fn body_matches(parsed: &ParsedSet, draft: &SetDraft) -> bool {
    let duration = draft.duration.as_deref().filter(|value| !value.is_empty());
    let distance = draft.distance.as_deref().and_then(canonical_distance);
    match &parsed.body {
        SetBody::Load {
            weight, unit, reps, ..
        } => {
            if draft.bodyweight {
                return weight.is_none()
                    && *unit == SetUnit::Bodyweight
                    && draft.reps == Some(*reps);
            }
            let expected = match draft.unit {
                Some(MassUnit::Kg) => SetUnit::Kg,
                Some(MassUnit::Lbs) => SetUnit::Lbs,
                None => return false,
            };
            *unit == expected && *weight == draft.weight && draft.reps == Some(*reps)
        }
        SetBody::Timed {
            duration: parsed_duration,
        } => distance.is_none() && duration == Some(parsed_duration.as_str()),
        SetBody::Distance {
            distance: parsed_distance,
        } => duration.is_none() && distance.as_deref() == Some(parsed_distance.as_str()),
        SetBody::Cardio {
            distance: parsed_distance,
            duration: parsed_duration,
            load,
        } => {
            distance.as_deref() == Some(parsed_distance.as_str())
                && duration == Some(parsed_duration.as_str())
                && match (draft.weight, draft.unit, load) {
                    (None, None, None) => true,
                    (Some(weight), Some(unit), Some(load)) => {
                        load.weight == weight && load.unit == unit
                    }
                    _ => false,
                }
        }
        SetBody::Labeled { .. } => false,
    }
}

fn invalid(reason: impl Into<String>) -> EditError {
    EditError::InvalidSet {
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_duration_that_reads_back_as_meters() {
        let err = format_set(&SetDraft::duration("60m")).unwrap_err();
        assert!(matches!(err, EditError::InvalidSet { .. }));
    }

    #[test]
    fn writes_annotations_without_changing_their_meaning() {
        let line = format_set(&SetDraft::kg(100.0, 3).rpe(9.5).warmup().note("last set")).unwrap();
        assert_eq!(line, r#"100kg × 3 @RPE9.5 *warmup* "last set""#);
    }

    #[test]
    fn writes_loaded_distance_without_changing_the_unloaded_form() {
        assert_eq!(
            format_set(&SetDraft::cardio("50m", "2:40")).unwrap(),
            "50m × 2:40"
        );
        assert_eq!(
            format_set(&SetDraft::loaded_cardio("50m", "2:40", MassUnit::Kg, 152.0)).unwrap(),
            "50m × 2:40 @152kg"
        );
        assert_eq!(
            format_set(
                &SetDraft::loaded_cardio("25m", "0:45", MassUnit::Lbs, 300.0)
                    .rpe(9.0)
                    .warmup()
                    .note("first push")
            )
            .unwrap(),
            r#"25m × 0:45 @300lbs @RPE9 *warmup* "first push""#
        );

        let mut reps_and_distance = SetDraft::kg(80.0, 5);
        reps_and_distance.distance = Some("50m".into());
        match format_set(&reps_and_distance).unwrap_err() {
            EditError::InvalidSet { reason } => {
                assert_eq!(
                    reason,
                    "AddSet does not combine a loaded set with distance or duration"
                );
            }
            other => panic!("{other:?}"),
        }

        let mut weight_only = SetDraft::kg(80.0, 5);
        weight_only.reps = None;
        match format_set(&weight_only).unwrap_err() {
            EditError::InvalidSet { reason } => {
                assert_eq!(reason, "a loaded set requires reps");
            }
            other => panic!("{other:?}"),
        }

        let mut half = SetDraft::loaded_cardio("50m", "2:40", MassUnit::Kg, 152.0);
        half.duration = None;
        match format_set(&half).unwrap_err() {
            EditError::InvalidSet { reason } => {
                assert_eq!(
                    reason,
                    "a loaded distance set needs both a distance and a duration"
                );
            }
            other => panic!("{other:?}"),
        }
    }
}
