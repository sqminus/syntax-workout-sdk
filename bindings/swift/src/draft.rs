use syntax_workout_markdown::{
    EditError, Editability, MarkdownDocument, MassUnit, SetDraft, SetDraftKind,
};

use crate::{MassUnitSpec, SetSpec};

pub(crate) fn ensure_editable(document: &MarkdownDocument) -> Result<(), EditError> {
    match document.editability() {
        Editability::Editable => Ok(()),
        Editability::ReadOnly { diagnostics } => Err(EditError::ReadOnly {
            diagnostics: diagnostics.clone(),
        }),
    }
}

fn invalid(reason: &str) -> EditError {
    EditError::InvalidSet {
        reason: reason.to_string(),
    }
}

fn parse_mass(spec: &SetSpec) -> Result<Option<(f64, MassUnit)>, EditError> {
    if spec.bodyweight && (spec.weight.is_some() || spec.unit.is_some()) {
        return Err(invalid("a bodyweight set does not take a weight"));
    }
    match (spec.weight, &spec.unit) {
        (Some(w), Some(MassUnitSpec::Kg)) => Ok(Some((w, MassUnit::Kg))),
        (Some(w), Some(MassUnitSpec::Lbs)) => Ok(Some((w, MassUnit::Lbs))),
        (None, None) => Ok(None),
        _ => Err(invalid("weight and unit must be set together")),
    }
}

pub(crate) fn set_draft(spec: SetSpec) -> Result<SetDraft, EditError> {
    let mass = parse_mass(&spec)?;
    let dur = spec.duration.as_deref().filter(|v| !v.is_empty());
    let dist = spec.distance.as_deref().filter(|v| !v.is_empty());
    let kind = match (spec.bodyweight, mass, spec.reps, dist, dur) {
        (true, None, Some(reps), None, None) => SetDraftKind::Bodyweight { reps },
        (false, Some((weight, unit)), Some(reps), None, None) => {
            SetDraftKind::Loaded { weight, unit, reps }
        }
        (false, Some((weight, unit)), None, Some(d), Some(t)) => SetDraftKind::LoadedCardio {
            distance: d.to_string(),
            duration: t.to_string(),
            unit,
            weight,
        },
        (false, None, None, Some(d), Some(t)) => SetDraftKind::Cardio {
            distance: d.to_string(),
            duration: t.to_string(),
        },
        (false, None, None, Some(d), None) => SetDraftKind::Distance(d.to_string()),
        (false, None, None, None, Some(t)) => SetDraftKind::Duration(t.to_string()),
        (false, Some(_), None, Some(_), None) | (false, Some(_), None, None, Some(_)) => {
            return Err(invalid(
                "a loaded distance set needs both a distance and a duration",
            ));
        }
        (true, _, None, _, _) | (false, Some(_), None, None, None) => {
            return Err(invalid("a loaded set requires reps"));
        }
        (false, None, Some(_), _, _) => {
            return Err(invalid("reps without a load are not written by AddSet"));
        }
        (true, _, Some(_), _, _) | (false, Some(_), Some(_), _, _) => {
            return Err(invalid(
                "AddSet does not combine a loaded set with distance or duration",
            ));
        }
        (false, None, None, None, None) => {
            return Err(invalid(
                "set needs a load and reps, a duration, or a distance",
            ));
        }
    };
    Ok(SetDraft {
        kind,
        rpe: spec.rpe,
        warmup: spec.warmup,
        note: spec.note,
    })
}
