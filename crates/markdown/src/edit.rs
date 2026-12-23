use crate::grammar::{canonical_distance, format_num, is_duration_token, parse_set_body};
use crate::model::{
    Block, BlockKind, Diagnostic, Editability, ExerciseRef, MarkdownDocument, MassUnit, ParsedSet,
    SetBody, SetUnit, Span,
};
use crate::parse::is_date;

/// One new set, addressed by the exercise index in this parse of this source.
#[derive(Debug, Clone, PartialEq)]
pub struct AddSet {
    /// Exercise to append the set to.
    pub exercise: ExerciseRef,
    /// The set to write.
    pub set: SetDraft,
}

/// A set to write as one canonical set line.
///
/// Use the constructors ([`SetDraft::kg`], [`SetDraft::cardio`], ...) and the
/// [`SetDraft::rpe`], [`SetDraft::warmup`], and [`SetDraft::note`] modifiers.
/// A combination that has no set-line form is rejected with
/// [`EditError::InvalidSet`] when written.
#[derive(Debug, Clone, PartialEq)]
pub struct SetDraft {
    /// Mass, with `unit`.
    pub weight: Option<f64>,
    /// Unit of `weight`.
    pub unit: Option<MassUnit>,
    /// Bodyweight set (`BW × reps`).
    pub bodyweight: bool,
    /// Repetitions.
    pub reps: Option<u32>,
    /// `@RPE` value.
    pub rpe: Option<f64>,
    /// Write `*warmup*`.
    pub warmup: bool,
    /// Quoted note text.
    pub note: Option<String>,
    /// Duration token, e.g. `60s` or `2:40`.
    pub duration: Option<String>,
    /// Distance token, e.g. `400m`.
    pub distance: Option<String>,
}

impl SetDraft {
    /// `weight kg × reps`.
    pub fn kg(weight: f64, reps: u32) -> Self {
        Self::load(MassUnit::Kg, weight, reps)
    }

    /// `weight lbs × reps`.
    pub fn lbs(weight: f64, reps: u32) -> Self {
        Self::load(MassUnit::Lbs, weight, reps)
    }

    /// `BW × reps`.
    pub fn bodyweight(reps: u32) -> Self {
        Self {
            bodyweight: true,
            reps: Some(reps),
            ..Self::empty()
        }
    }

    /// A duration-only set.
    pub fn duration(duration: impl Into<String>) -> Self {
        Self {
            duration: Some(duration.into()),
            ..Self::empty()
        }
    }

    /// A distance-only set.
    pub fn distance(distance: impl Into<String>) -> Self {
        Self {
            distance: Some(distance.into()),
            ..Self::empty()
        }
    }

    /// Distance × time.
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

    /// Adds `@RPE <rpe>`.
    pub fn rpe(mut self, rpe: f64) -> Self {
        self.rpe = Some(rpe);
        self
    }

    /// Marks the set `*warmup*`.
    pub fn warmup(mut self) -> Self {
        self.warmup = true;
        self
    }

    /// Adds a quoted note.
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

/// Why an edit command was rejected. The document is unchanged.
#[derive(Debug, Clone, PartialEq)]
pub enum EditError {
    /// The document contains an unpreserved construct.
    ReadOnly {
        /// The constructs that made the document read-only.
        diagnostics: Vec<Diagnostic>,
    },
    /// The [`ExerciseRef`] is out of range.
    UnknownExercise {
        /// Requested exercise index.
        index: usize,
        /// Number of exercises in the document.
        exercise_count: usize,
    },
    /// `set_index` is not a set of that exercise in this parse.
    UnknownSet {
        /// Exercise that was addressed.
        exercise_index: usize,
        /// Requested set index.
        set_index: usize,
        /// Number of sets in that exercise.
        set_count: usize,
    },
    /// The set has no supported set-line form.
    InvalidSet {
        /// What is wrong with the set.
        reason: String,
    },
    /// The heading date, title, or exercise name is not writable.
    InvalidHeading {
        /// What is wrong with the heading.
        reason: String,
    },
    /// `FinishWorkout` on a document with no heading and no exercise.
    NotStarted,
    /// `StartWorkout` when a heading is already present. The heading is not rewritten.
    AlreadyStarted,
    /// A metadata `status` whose value is `finished`, compared case-insensitively.
    AlreadyFinished,
    /// The write was built, then the reparse was read-only, so the source was left unchanged.
    Rejected {
        /// Why the reparse was read-only.
        reason: String,
    },
}

impl MarkdownDocument {
    /// Appends one canonical set line after the last set (or heading) of
    /// the addressed exercise. Every other line stays byte-identical.
    pub fn apply(&mut self, command: AddSet) -> Result<(), EditError> {
        apply_add_set(self, command)
    }

    /// Insert `# {date} {title}` at byte 0 when the document has no heading.
    ///
    /// One new line is inserted and the rest of the source is unchanged. An
    /// existing heading is `AlreadyStarted` and is not rewritten.
    pub fn start_workout(
        &mut self,
        title: Option<String>,
        date: Option<String>,
    ) -> Result<(), EditError> {
        ensure_editable(self)?;
        if self.heading().is_some() {
            return Err(EditError::AlreadyStarted);
        }
        let date = normalize_date(date)?;
        let title = normalize_title(title)?;
        if date.is_none() && title.is_none() {
            return Err(EditError::InvalidHeading {
                reason: "StartWorkout needs a date or a title".into(),
            });
        }
        let line = match (date.as_deref(), title.as_deref()) {
            (Some(date), Some(title)) => format!("# {date} {title}"),
            (Some(date), None) => format!("# {date}"),
            (None, Some(title)) => format!("# {title}"),
            (None, None) => unreachable!("date and title were both checked"),
        };
        let next = insert_line(&self.source, 0, &line);
        let parsed = parse_committed(&next)?;
        let written = parsed.heading().ok_or_else(|| EditError::InvalidHeading {
            reason: "StartWorkout did not produce a heading".into(),
        })?;
        let expected = MarkdownDocument::parse(&format!("{line}\n"))
            .heading()
            .ok_or_else(|| EditError::InvalidHeading {
                reason: "heading line does not parse".into(),
            })?;
        if written.date != expected.date || written.title != expected.title {
            return Err(EditError::InvalidHeading {
                reason: "written heading would not read back as requested".into(),
            });
        }
        *self = parsed;
        Ok(())
    }

    /// Replace the body of one set line. The `- ` marker, its indentation, and
    /// the line ending stay. Every other line stays byte-identical.
    pub fn edit_set(
        &mut self,
        exercise: ExerciseRef,
        set_index: usize,
        set: SetDraft,
    ) -> Result<(), EditError> {
        ensure_editable(self)?;
        let span = locate_set(self, exercise, set_index)?;
        let line = format_set(&set)?;
        let next = replace_set_body(&self.source, span, &line);
        *self = parse_set_write(&next)?;
        Ok(())
    }

    /// Remove one set line, including its line ending. The exercise heading
    /// stays. Every other line stays byte-identical.
    pub fn delete_set(&mut self, exercise: ExerciseRef, set_index: usize) -> Result<(), EditError> {
        ensure_editable(self)?;
        let span = locate_set(self, exercise, set_index)?;
        let next = delete_span(&self.source, span);
        *self = parse_committed(&next)?;
        Ok(())
    }

    /// Mark the workout finished by writing the metadata line `status: finished`.
    ///
    /// The line is inserted after the last metadata line, or after the heading
    /// when there is no metadata. An existing `status` line that is not already
    /// finished is replaced in full. A second finish is `AlreadyFinished`.
    /// Finishing does not make the document read-only.
    pub fn finish_workout(&mut self) -> Result<(), EditError> {
        ensure_editable(self)?;
        let next = match finish_plan(self)? {
            FinishPlan::Replace(span) => replace_line_text(&self.source, span, "status: finished"),
            FinishPlan::Insert(at) => insert_line(&self.source, at, "status: finished"),
        };
        let parsed = parse_committed(&next)?;
        if !status_is_finished(&parsed) {
            return Err(EditError::Rejected {
                reason: "FinishWorkout did not read back as status: finished".into(),
            });
        }
        *self = parsed;
        Ok(())
    }

    /// Append headings before any trailing footer, as one atomic edit.
    pub fn append_exercises(&mut self, names: Vec<String>) -> Result<(), EditError> {
        ensure_editable(self)?;
        let names: Vec<String> = names
            .into_iter()
            .map(heading_name)
            .collect::<Result<_, _>>()?;
        if names.is_empty() {
            return Ok(());
        }
        let original_count = self.exercises().len();
        let at = self
            .blocks
            .iter()
            .rev()
            .find(|block| {
                !matches!(
                    block.kind,
                    BlockKind::Blank | BlockKind::Rule | BlockKind::Watermark
                )
            })
            .map_or(0, |block| block.span.end);
        let newline = preferred_newline(&self.source);
        let mut headings = String::new();
        if at > 0 {
            headings.push_str(newline);
        }
        for (index, name) in names.iter().enumerate() {
            if index > 0 {
                headings.push_str(newline);
                headings.push_str(newline);
            }
            headings.push_str("## ");
            headings.push_str(name);
        }
        let parsed = parse_committed(&insert_line(&self.source, at, &headings))?;
        if !parsed
            .exercises()
            .iter()
            .skip(original_count)
            .map(|ex| &ex.name)
            .eq(&names)
        {
            return Err(invalid_heading("Exercise name would change when read back"));
        }
        *self = parsed;
        Ok(())
    }

    /// Rename by index, preserving heading level, numbering, and logged sets.
    pub fn rename_exercise(
        &mut self,
        exercise: ExerciseRef,
        name: String,
    ) -> Result<(), EditError> {
        ensure_editable(self)?;
        let name = heading_name(name)?;
        let block = exercise_block(self, exercise)?;
        let BlockKind::Exercise {
            level,
            raw_heading,
            name: former,
        } = &block.kind
        else {
            unreachable!()
        };
        let numbering = &raw_heading[..raw_heading.len() - former.len()];
        let line = format!("{} {numbering}{name}", "#".repeat(*level as usize));
        let parsed = parse_committed(&replace_line_text(&self.source, block.span, &line))?;
        if !parsed
            .exercises()
            .get(exercise.0)
            .is_some_and(|ex| ex.name == name)
        {
            return Err(invalid_heading("Exercise name would change when read back"));
        }
        *self = parsed;
        Ok(())
    }

    /// Remove just the heading when the exercise has no sets or notes.
    pub fn remove_empty_exercise(&mut self, exercise: ExerciseRef) -> Result<(), EditError> {
        ensure_editable(self)?;
        let block = exercise_block(self, exercise)?;
        let mut following = self
            .blocks
            .iter()
            .skip_while(|item| item.span != block.span)
            .skip(1)
            .take_while(|item| !matches!(item.kind, BlockKind::Exercise { .. }));
        if following.any(|item| matches!(item.kind, BlockKind::Set { .. } | BlockKind::Note { .. }))
        {
            return Err(invalid_heading(
                "Remove the exercise's logged sets and notes first",
            ));
        }
        *self = parse_committed(&delete_span(&self.source, block.span))?;
        Ok(())
    }

    /// Change the workout title while preserving its date.
    pub fn rename_workout(&mut self, title: String) -> Result<(), EditError> {
        ensure_editable(self)?;
        let title = heading_name(title)?;
        let block = self
            .blocks
            .iter()
            .find(|block| matches!(block.kind, BlockKind::Heading { .. }))
            .ok_or(EditError::NotStarted)?;
        let BlockKind::Heading { date, .. } = &block.kind else {
            unreachable!()
        };
        let line = match date {
            Some(date) => format!("# {date} {title}"),
            None => format!("# {title}"),
        };
        let parsed = parse_committed(&replace_line_text(&self.source, block.span, &line))?;
        if !parsed
            .heading()
            .is_some_and(|value| value.title == title && value.date == *date)
        {
            return Err(invalid_heading("Workout title would change when read back"));
        }
        *self = parsed;
        Ok(())
    }

    /// Add elapsed seconds when duration metadata is absent.
    pub fn set_duration(&mut self, seconds: u32) -> Result<(), EditError> {
        ensure_editable(self)?;
        if self
            .metadata()
            .iter()
            .any(|entry| entry.key.eq_ignore_ascii_case("duration"))
        {
            return Ok(());
        }
        let at = self
            .blocks
            .iter()
            .find(|block| matches!(block.kind, BlockKind::Heading { .. }))
            .ok_or(EditError::NotStarted)?
            .span
            .end;
        *self = parse_committed(&insert_line(
            &self.source,
            at,
            &format!("duration: {seconds}s"),
        ))?;
        Ok(())
    }
}

fn heading_name(name: String) -> Result<String, EditError> {
    normalize_title(Some(name))?.ok_or_else(|| invalid_heading("A name is required"))
}

fn invalid_heading(reason: &str) -> EditError {
    EditError::InvalidHeading {
        reason: reason.into(),
    }
}

fn exercise_block(doc: &MarkdownDocument, exercise: ExerciseRef) -> Result<&Block, EditError> {
    doc.blocks
        .iter()
        .filter(|block| matches!(block.kind, BlockKind::Exercise { .. }))
        .nth(exercise.0)
        .ok_or_else(|| EditError::UnknownExercise {
            index: exercise.0,
            exercise_count: doc.exercises().len(),
        })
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

fn ensure_editable(doc: &MarkdownDocument) -> Result<(), EditError> {
    if let Editability::ReadOnly { diagnostics } = &doc.editability {
        Err(EditError::ReadOnly {
            diagnostics: diagnostics.clone(),
        })
    } else {
        Ok(())
    }
}

fn locate_set(
    doc: &MarkdownDocument,
    exercise: ExerciseRef,
    set_index: usize,
) -> Result<Span, EditError> {
    let mut seen_exercises = 0usize;
    let mut in_target = false;
    let mut seen_sets = 0usize;
    for block in &doc.blocks {
        match &block.kind {
            BlockKind::Exercise { .. } => {
                if in_target {
                    return Err(unknown_set(exercise.0, set_index, seen_sets));
                }
                if seen_exercises == exercise.0 {
                    in_target = true;
                }
                seen_exercises += 1;
            }
            BlockKind::Set { .. } if in_target => {
                if seen_sets == set_index {
                    return Ok(block.span);
                }
                seen_sets += 1;
            }
            _ => {}
        }
    }
    if in_target {
        Err(unknown_set(exercise.0, set_index, seen_sets))
    } else {
        Err(EditError::UnknownExercise {
            index: exercise.0,
            exercise_count: seen_exercises,
        })
    }
}

fn unknown_set(exercise_index: usize, set_index: usize, set_count: usize) -> EditError {
    EditError::UnknownSet {
        exercise_index,
        set_index,
        set_count,
    }
}

enum FinishPlan {
    Replace(Span),
    Insert(usize),
}

fn finish_plan(doc: &MarkdownDocument) -> Result<FinishPlan, EditError> {
    let mut status: Option<(Span, String)> = None;
    let mut last_metadata_end: Option<usize> = None;
    let mut heading_end: Option<usize> = None;
    let mut saw_exercise = false;
    let mut saw_heading = false;
    for block in &doc.blocks {
        match &block.kind {
            BlockKind::Heading { .. } => {
                saw_heading = true;
                if heading_end.is_none() {
                    heading_end = Some(block.span.end);
                }
            }
            BlockKind::Metadata { key, value } if key.eq_ignore_ascii_case("status") => {
                if status.is_none() {
                    status = Some((block.span, value.clone()));
                }
                if !saw_exercise {
                    last_metadata_end = Some(block.span.end);
                }
            }
            BlockKind::Metadata { .. } if !saw_exercise => {
                last_metadata_end = Some(block.span.end);
            }
            BlockKind::Exercise { .. } => saw_exercise = true,
            _ => {}
        }
    }
    if let Some((span, value)) = status {
        if value.eq_ignore_ascii_case("finished") {
            return Err(EditError::AlreadyFinished);
        }
        if !saw_heading && !saw_exercise {
            return Err(EditError::NotStarted);
        }
        return Ok(FinishPlan::Replace(span));
    }
    if !saw_heading && !saw_exercise {
        return Err(EditError::NotStarted);
    }
    Ok(FinishPlan::Insert(
        last_metadata_end.or(heading_end).unwrap_or(0),
    ))
}

fn status_is_finished(doc: &MarkdownDocument) -> bool {
    doc.metadata().iter().any(|entry| {
        entry.key.eq_ignore_ascii_case("status") && entry.value.eq_ignore_ascii_case("finished")
    })
}

fn normalize_date(date: Option<String>) -> Result<Option<String>, EditError> {
    let Some(date) = date else {
        return Ok(None);
    };
    let date = date.trim();
    if date.is_empty() {
        return Ok(None);
    }
    // Same 10-character pattern as the heading parser, not a calendar check.
    if !is_date(date) {
        return Err(EditError::InvalidHeading {
            reason: "date must be YYYY-MM-DD".into(),
        });
    }
    Ok(Some(date.to_string()))
}

fn normalize_title(title: Option<String>) -> Result<Option<String>, EditError> {
    let Some(title) = title else {
        return Ok(None);
    };
    let title = title.trim();
    if title.is_empty() {
        return Ok(None);
    }
    if title.chars().any(char::is_control) {
        return Err(EditError::InvalidHeading {
            reason: "title must be a single line".into(),
        });
    }
    Ok(Some(title.to_string()))
}

fn insert_line(source: &str, at: usize, line: &str) -> String {
    let newline = preferred_newline(source);
    let mut next = String::with_capacity(source.len() + line.len() + newline.len() * 2);
    next.push_str(&source[..at]);
    if at > 0 && !source[..at].ends_with(['\n', '\r']) {
        next.push_str(newline);
    }
    next.push_str(line);
    next.push_str(newline);
    next.push_str(&source[at..]);
    next
}

fn replace_line_text(source: &str, span: Span, text: &str) -> String {
    let text_end = line_content_end(source, span);
    let mut next = String::with_capacity(source.len() + text.len());
    next.push_str(&source[..span.start]);
    next.push_str(text);
    next.push_str(&source[text_end..]);
    next
}

fn replace_set_body(source: &str, span: Span, body: &str) -> String {
    let text_end = line_content_end(source, span);
    let line = &source[span.start..text_end];
    let prefix = set_marker_prefix_len(line);
    let mut next = String::with_capacity(source.len() + body.len());
    next.push_str(&source[..span.start + prefix]);
    next.push_str(body);
    next.push_str(&source[text_end..]);
    next
}

fn set_marker_prefix_len(line: &str) -> usize {
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    debug_assert!(
        trimmed.starts_with("- "),
        "set line did not keep the '- ' marker"
    );
    indent + 2
}

fn line_content_end(source: &str, span: Span) -> usize {
    let bytes = source.as_bytes();
    let mut end = span.end;
    if end > span.start && bytes[end - 1] == b'\n' {
        end -= 1;
    }
    if end > span.start && bytes[end - 1] == b'\r' {
        end -= 1;
    }
    end
}

fn delete_span(source: &str, span: Span) -> String {
    let mut next = String::with_capacity(source.len() - (span.end - span.start));
    next.push_str(&source[..span.start]);
    next.push_str(&source[span.end..]);
    next
}

fn parse_committed(next: &str) -> Result<MarkdownDocument, EditError> {
    let parsed = MarkdownDocument::parse(next);
    if let Editability::ReadOnly { diagnostics } = &parsed.editability {
        return Err(EditError::Rejected {
            reason: format!(
                "edit did not leave the document editable: {}",
                diagnostics
                    .iter()
                    .map(|diagnostic| diagnostic.message.as_str())
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        });
    }
    Ok(parsed)
}

fn parse_set_write(next: &str) -> Result<MarkdownDocument, EditError> {
    let parsed = MarkdownDocument::parse(next);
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
    Ok(parsed)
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
        let reps = draft
            .reps
            .ok_or_else(|| invalid("bodyweight set requires reps"))?;
        parts.push("BW".to_string());
        parts.push("×".to_string());
        parts.push(reps.to_string());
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
        let reps = draft
            .reps
            .ok_or_else(|| invalid("loaded set requires reps"))?;
        let unit = match unit {
            MassUnit::Kg => "kg",
            MassUnit::Lbs => "lbs",
        };
        parts.push(format!("{}{unit}", format_num(weight)));
        parts.push("×".to_string());
        parts.push(reps.to_string());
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
    fn append_exercises_rejects_a_batch_that_would_change_a_name() {
        let source = "# Workout\n## Squat\n";
        let mut document = MarkdownDocument::parse(source);
        assert!(matches!(
            document.append_exercises(vec!["Row".into(), "2. Lunge".into()]),
            Err(EditError::InvalidHeading { .. })
        ));
        assert_eq!(document.format(), source);
    }

    #[test]
    fn remove_empty_exercise_keeps_a_heading_with_notes() {
        let source = "# Workout\n## Squat\n> Adjust stance\n";
        let mut document = MarkdownDocument::parse(source);
        assert!(matches!(
            document.remove_empty_exercise(ExerciseRef(0)),
            Err(EditError::InvalidHeading { .. })
        ));
        assert_eq!(document.format(), source);
    }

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
