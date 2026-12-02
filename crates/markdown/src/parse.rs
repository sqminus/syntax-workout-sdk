use crate::grammar::parse_set_body;
use crate::model::{
    Block, BlockKind, Diagnostic, Editability, ExerciseView, Heading, MarkdownDocument, MetaEntry,
    SetView, Span, Unpreserved,
};

impl MarkdownDocument {
    /// Parses `source`. Never fails: constructs that are not preserved make
    /// the document [`Editability::ReadOnly`] and are reported as diagnostics.
    pub fn parse(source: &str) -> Self {
        let newline = newline_style(source);
        let lines = split_lines(source);
        let mut blocks = Vec::new();
        let mut diagnostics = Vec::new();
        if newline.is_err() {
            diagnostics.push(Diagnostic {
                line: 1,
                construct: Unpreserved::MixedNewlines,
                message: "mixed newline styles stay read-only so an edit cannot normalize unrelated lines".into(),
            });
        }

        let mut index = 0;
        let mut seen_heading = false;
        let mut seen_exercise = false;
        while index < lines.len() {
            let trimmed = lines[index].text.trim();
            if let Some(info) = open_fence(trimmed) {
                let start = lines[index].start;
                let start_line = lines[index].number;
                let mut cursor = index + 1;
                let mut closed = false;
                while cursor < lines.len() {
                    if lines[cursor].text.trim() == "```" {
                        closed = true;
                        break;
                    }
                    cursor += 1;
                }
                let end_index = if closed { cursor } else { lines.len() - 1 };
                let end = lines[end_index].end;
                let (construct, message) = if !closed {
                    (
                        Unpreserved::UnclosedFence,
                        format!(
                            "unclosed fence `{info}` stays read-only through the end of the file"
                        ),
                    )
                } else if info == "laps" {
                    (
                        Unpreserved::Laps,
                        "fenced laps table is kept verbatim and is not editable".into(),
                    )
                } else if info.starts_with("streams:") {
                    (
                        Unpreserved::Streams,
                        format!("fenced `{info}` block is kept verbatim and is not editable"),
                    )
                } else {
                    (
                        Unpreserved::OtherFence,
                        format!("fenced `{info}` block is kept verbatim and is not editable"),
                    )
                };
                diagnostics.push(Diagnostic {
                    line: start_line,
                    construct,
                    message: message.clone(),
                });
                blocks.push(Block {
                    span: Span { start, end },
                    kind: BlockKind::Opaque { construct, message },
                });
                index = end_index + 1;
                continue;
            }

            let start = lines[index].start;
            let end = lines[index].end;
            let line_number = lines[index].number;
            let kind = classify_line(trimmed, seen_heading, seen_exercise);
            if let BlockKind::Heading { .. } = &kind {
                seen_heading = true;
            }
            if let BlockKind::Exercise { .. } = &kind {
                seen_exercise = true;
            }
            if let BlockKind::Opaque { construct, message } = &kind {
                diagnostics.push(Diagnostic {
                    line: line_number,
                    construct: *construct,
                    message: message.clone(),
                });
            }
            blocks.push(Block {
                span: Span { start, end },
                kind,
            });
            index += 1;
        }

        debug_assert!(spans_cover(source, &blocks));
        let editability = if diagnostics.is_empty() {
            Editability::Editable
        } else {
            Editability::ReadOnly {
                diagnostics: diagnostics.clone(),
            }
        };
        Self {
            source: source.to_string(),
            blocks,
            diagnostics,
            editability,
        }
    }

    /// The current source text. Without an edit this is the parsed input,
    /// byte for byte.
    pub fn format(&self) -> &str {
        &self.source
    }

    /// Whether edit commands are accepted.
    pub fn editability(&self) -> &Editability {
        &self.editability
    }

    /// Every unpreserved construct, in source order.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The `#` workout heading, if present.
    pub fn heading(&self) -> Option<Heading> {
        self.blocks.iter().find_map(|block| match &block.kind {
            BlockKind::Heading { date, title } => Some(Heading {
                date: date.clone(),
                title: title.clone(),
            }),
            _ => None,
        })
    }

    /// `key: value` metadata lines, in source order.
    pub fn metadata(&self) -> Vec<MetaEntry> {
        self.blocks
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::Metadata { key, value } => Some(MetaEntry {
                    key: key.clone(),
                    value: value.clone(),
                }),
                _ => None,
            })
            .collect()
    }

    /// Blockquote notes, in source order. The text is the raw note, not a
    /// sanitized oracle field.
    pub fn notes(&self) -> Vec<String> {
        self.blocks
            .iter()
            .filter_map(|block| match &block.kind {
                BlockKind::Note { text } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// Exercise headings with their sets, in source order.
    pub fn exercises(&self) -> Vec<ExerciseView> {
        let mut exercises = Vec::new();
        for block in &self.blocks {
            match &block.kind {
                BlockKind::Exercise {
                    level,
                    raw_heading,
                    name,
                } => exercises.push(ExerciseView {
                    index: exercises.len(),
                    level: *level,
                    raw_heading: raw_heading.clone(),
                    name: name.clone(),
                    sets: Vec::new(),
                }),
                BlockKind::Set { raw, parsed } => {
                    if let Some(exercise) = exercises.last_mut() {
                        exercise.sets.push(SetView {
                            index: exercise.sets.len(),
                            raw: raw.clone(),
                            parsed: parsed.clone(),
                        });
                    }
                }
                _ => {}
            }
        }
        exercises
    }

    /// Every source byte belongs to exactly one block.
    pub fn covers_source(&self) -> bool {
        spans_cover(&self.source, &self.blocks)
    }
}

fn spans_cover(source: &str, blocks: &[Block]) -> bool {
    let mut cursor = 0;
    for block in blocks {
        if block.span.start != cursor || block.span.end < block.span.start {
            return false;
        }
        cursor = block.span.end;
    }
    cursor == source.len()
}

fn classify_line(trimmed: &str, seen_heading: bool, seen_exercise: bool) -> BlockKind {
    if trimmed.is_empty() {
        return BlockKind::Blank;
    }
    if let Some(heading) = trimmed.strip_prefix("# ") {
        if seen_heading {
            return opaque(
                Unpreserved::ExtraHeading,
                "an additional # heading stays read-only",
            );
        }
        let heading = heading.trim();
        let (date, title) = split_date(heading);
        return BlockKind::Heading { date, title };
    }
    if let Some(exercise) = exercise_heading(trimmed) {
        return exercise;
    }
    if let Some(text) = trimmed.strip_prefix("> ") {
        return BlockKind::Note {
            text: text.trim().to_string(),
        };
    }
    if let Some(body) = trimmed.strip_prefix("- ") {
        let raw = body.trim().to_string();
        if !seen_exercise {
            return opaque(
                Unpreserved::UnattachedList,
                "a list item before the first exercise stays read-only",
            );
        }
        return match parse_set_body(&raw) {
            Some(parsed) => BlockKind::Set { raw, parsed },
            None => opaque(
                Unpreserved::UnparsedSet,
                format!("set line is not a preserved construct and stays read-only: {raw}"),
            ),
        };
    }
    if !seen_exercise && let Some((key, value)) = metadata_pair(trimmed) {
        return BlockKind::Metadata { key, value };
    }
    if trimmed == "---" {
        return BlockKind::Rule;
    }
    if trimmed == "*syntax*" {
        return BlockKind::Watermark;
    }
    opaque(
        Unpreserved::UnknownLine,
        format!("line is not a preserved construct and stays read-only: {trimmed}"),
    )
}

fn opaque(construct: Unpreserved, message: impl Into<String>) -> BlockKind {
    BlockKind::Opaque {
        construct,
        message: message.into(),
    }
}

fn exercise_heading(trimmed: &str) -> Option<BlockKind> {
    let (level, rest) = if let Some(rest) = trimmed.strip_prefix("### ") {
        (3, rest)
    } else {
        let rest = trimmed.strip_prefix("## ")?;
        (2, rest)
    };
    let raw_heading = rest.trim().to_string();
    let name = strip_numbering(&raw_heading).to_string();
    Some(BlockKind::Exercise {
        level,
        raw_heading,
        name,
    })
}

fn strip_numbering(name: &str) -> &str {
    let bytes = name.as_bytes();
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == 0 || index >= bytes.len() {
        return name;
    }
    if !matches!(bytes[index], b'.' | b')' | b'-') {
        return name;
    }
    index += 1;
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    &name[index..]
}

fn split_date(heading: &str) -> (Option<String>, String) {
    if let Some((date, title)) = heading.split_at_checked(10)
        && is_date(date)
    {
        return (Some(date.to_string()), title.trim().to_string());
    }
    (None, heading.to_string())
}

pub(crate) fn is_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit)
}

fn metadata_pair(trimmed: &str) -> Option<(String, String)> {
    let (key, value) = trimmed.split_once(':')?;
    let key = key.trim();
    let value = value.trim();
    if key.is_empty() || value.is_empty() {
        return None;
    }
    Some((key.to_string(), value.to_string()))
}

fn open_fence(trimmed: &str) -> Option<&str> {
    let info = trimmed.strip_prefix("```")?;
    if info.is_empty() || info.chars().any(char::is_whitespace) {
        None
    } else {
        Some(info)
    }
}

struct RawLine<'a> {
    text: &'a str,
    start: usize,
    end: usize,
    number: usize,
}

fn split_lines(source: &str) -> Vec<RawLine<'_>> {
    let bytes = source.as_bytes();
    let mut lines = Vec::new();
    let mut index = 0;
    let mut number = 1;
    while index < bytes.len() {
        let start = index;
        while index < bytes.len() && bytes[index] != b'\n' && bytes[index] != b'\r' {
            index += 1;
        }
        let text_end = index;
        if index < bytes.len() && bytes[index] == b'\r' {
            index += 1;
            if index < bytes.len() && bytes[index] == b'\n' {
                index += 1;
            }
        } else if index < bytes.len() && bytes[index] == b'\n' {
            index += 1;
        }
        lines.push(RawLine {
            text: &source[start..text_end],
            start,
            end: index,
            number,
        });
        number += 1;
    }
    lines
}

fn newline_style(source: &str) -> Result<(), ()> {
    let bytes = source.as_bytes();
    let mut crlf = false;
    let mut lf = false;
    let mut cr = false;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\r' {
            if index + 1 < bytes.len() && bytes[index + 1] == b'\n' {
                crlf = true;
                index += 2;
            } else {
                cr = true;
                index += 1;
            }
        } else if bytes[index] == b'\n' {
            lf = true;
            index += 1;
        } else {
            index += 1;
        }
    }
    let styles = [crlf, lf, cr].into_iter().filter(|style| *style).count();
    if styles > 1 { Err(()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SetBody;

    #[test]
    fn undated_multibyte_titles_round_trip() {
        for title in ["全身力量訓練", "Morning 🏋️ session", "2026-12-🏃 intervals"] {
            assert!(!title.is_char_boundary(10));
            let source = format!("# {title}\n\n## Squat\n");
            let doc = MarkdownDocument::parse(&source);
            let heading = doc.heading().unwrap();
            assert_eq!(heading.date, None);
            assert_eq!(heading.title, title);
            assert_eq!(doc.format(), source);
        }
    }

    #[test]
    fn dated_multibyte_title_keeps_its_date() {
        let heading = MarkdownDocument::parse("# 2026-12-01 全身力量🏋️\n")
            .heading()
            .unwrap();
        assert_eq!(heading.date.as_deref(), Some("2026-12-01"));
        assert_eq!(heading.title, "全身力量🏋️");
    }

    #[test]
    fn empty_document_round_trips() {
        let doc = MarkdownDocument::parse("");
        assert_eq!(doc.format(), "");
        assert!(doc.covers_source());
        assert_eq!(doc.editability(), &Editability::Editable);
        assert!(doc.exercises().is_empty());
    }

    #[test]
    fn keeps_numbering_and_metadata_keys() {
        let src = "# 2026-02-19 Push\n\nheart_rate: 152avg\n\n## 1. Bench Press\n- 80 × 5\n";
        let doc = MarkdownDocument::parse(src);
        assert_eq!(doc.format(), src);
        assert!(doc.covers_source());
        assert_eq!(doc.editability(), &Editability::Editable);
        assert_eq!(doc.heading().unwrap().date.as_deref(), Some("2026-02-19"));
        assert_eq!(doc.metadata()[0].key, "heart_rate");
        let exercise = &doc.exercises()[0];
        assert_eq!(exercise.raw_heading, "1. Bench Press");
        assert_eq!(exercise.name, "Bench Press");
        match &exercise.sets[0].parsed.body {
            SetBody::Load {
                unit_explicit,
                weight,
                reps,
                ..
            } => {
                assert!(!unit_explicit);
                assert_eq!(*weight, Some(80.0));
                assert_eq!(*reps, 5);
            }
            other => panic!("{other:?}"),
        }
    }
}
