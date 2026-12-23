/// Why a document cannot be edited yet.
///
/// The original text is still retained. These variants mean the semantic
/// reading is incomplete, so the document stays read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unpreserved {
    /// A ```` ```streams:* ```` fenced block.
    Streams,
    /// A ```` ```laps ```` fenced block.
    Laps,
    /// Any other fenced block.
    OtherFence,
    /// A fence with no closing ```` ``` ````.
    UnclosedFence,
    /// A list item that is not a supported set form.
    UnparsedSet,
    /// A list item before the first exercise heading.
    UnattachedList,
    /// A second `#` heading.
    ExtraHeading,
    /// A line that matches no preserved construct.
    UnknownLine,
    /// The file mixes `\n` and `\r\n` line endings.
    MixedNewlines,
}

/// A construct this prototype does not yet preserve.
///
/// In-file cases stay in the source and make the document read-only.
/// The last entries are SDK-tree concepts that have no lossless `.workout.md`
/// mapping, so this crate does not convert into the workout tree at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnpreservedNote {
    /// Stable kebab-case identifier.
    pub id: &'static str,
    /// Why the construct is not preserved.
    pub reason: &'static str,
}

/// Every construct this crate does not preserve, with the reason.
pub static UNPRESERVED: &[UnpreservedNote] = &[
    UnpreservedNote {
        id: "fenced-streams",
        reason: "```streams:* blocks are copied verbatim. Samples, timestamps, position rows, and custom metrics are not modeled, so a rewrite could drop or reorder them.",
    },
    UnpreservedNote {
        id: "fenced-laps",
        reason: "```laps tables are copied verbatim. Column sets, pace cells, and trigger spellings are not modeled.",
    },
    UnpreservedNote {
        id: "other-fence",
        reason: "Any other fenced block is opaque. Its info string and body are not interpreted.",
    },
    UnpreservedNote {
        id: "unclosed-fence",
        reason: "A fence with no closing ``` is opaque through the end of the file.",
    },
    UnpreservedNote {
        id: "unparsed-set",
        reason: "A set line is preserved only when the whole line matches a supported form. A distance × time set may end with one @<number>kg or @<number>lbs. Drop sets, rest-pause, rep ranges, @RIR, percent-of-max, checkboxes, bare Nmin / NhNm, weight × distance, and trailing junk stay read-only.",
    },
    UnpreservedNote {
        id: "unattached-list",
        reason: "A list item before the first exercise heading is not a set.",
    },
    UnpreservedNote {
        id: "extra-heading",
        reason: "Only the first # title is the workout heading. Another # line stays read-only.",
    },
    UnpreservedNote {
        id: "unknown-line",
        reason: "Lines that are not a title, metadata pair, exercise heading, set, blockquote, --- rule, or *syntax* watermark stay read-only. That includes H4 headings, HTML, links, YAML front matter, tables outside a fence, and key: lines with an empty value.",
    },
    UnpreservedNote {
        id: "mixed-newlines",
        reason: "A file that mixes newline styles stays read-only so an edit cannot normalize unrelated lines.",
    },
    UnpreservedNote {
        id: "parallel-circuit",
        reason: "SDK execution modes Parallel, Circuit, and Custom are not in the .workout.md grammar. This crate does not convert a document into the SDK workout tree.",
    },
    UnpreservedNote {
        id: "sdk-measures",
        reason: "SDK measures other than the supported set-line forms (pace as a measure, heart-rate samples, calories, elevation, custom measures) are not written or converted.",
    },
    UnpreservedNote {
        id: "sdk-intensity",
        reason: "SDK intensity PercentOfMax, RIR, and Custom are not a supported set-line form. @RPE and bodyweight are.",
    },
    UnpreservedNote {
        id: "set-identity",
        reason: "The grammar has no set id. ExerciseRef is the exercise index in this parse of this source, and a set is the index within that exercise. StartWorkout, AddSet, EditSet, DeleteSet, and FinishWorkout do not invent an id.",
    },
    UnpreservedNote {
        id: "formatter-normalization",
        reason: "Format does not inject source: syntax, does not inject the *syntax* watermark, does not camelCase metadata keys, and does not strip exercise numbering. Those TypeScript formatter rewrites are not applied.",
    },
    UnpreservedNote {
        id: "minutes-suffix",
        reason: "A bare Nm token such as 30m is a distance in meters, matching the current TypeScript parser. Minute durations of that shape are not preserved as time. Use 60s or a clock time.",
    },
];

/// One unpreserved construct found while parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// 1-based line number.
    pub line: usize,
    /// What was found.
    pub construct: Unpreserved,
    /// Human-readable explanation.
    pub message: String,
}

/// Whether edit commands may change the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Editability {
    /// Every line was understood; edits are allowed.
    Editable,
    /// At least one construct is not preserved; edits are rejected.
    ReadOnly {
        /// The constructs that made the document read-only.
        diagnostics: Vec<Diagnostic>,
    },
}

/// The `# [YYYY-MM-DD] Title` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// Leading `YYYY-MM-DD`, if present.
    pub date: Option<String>,
    /// Title text after the date.
    pub title: String,
}

/// One `key: value` metadata line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaEntry {
    /// Key as written.
    pub key: String,
    /// Value as written, trimmed.
    pub value: String,
}

/// Index of an exercise in [`MarkdownDocument::exercises`] for this parse of
/// this source. It is not a stable id across edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExerciseRef(pub usize);

/// Unit of an explicit mass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MassUnit {
    /// Kilograms.
    Kg,
    /// Pounds.
    Lbs,
}

/// Unit of a [`SetBody::Load`] set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetUnit {
    /// Kilograms.
    Kg,
    /// Pounds.
    Lbs,
    /// Bodyweight (`BW`); no external load.
    Bodyweight,
}

/// Mass on a distance × time set. The unit is always written, so this is
/// never an implicit kilogram.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardioLoad {
    /// Mass in `unit`.
    pub weight: f64,
    /// Unit as written.
    pub unit: MassUnit,
}

/// Label of a `label: value` set line, matched case-insensitively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetLabel {
    /// `distance:`
    Distance,
    /// `pace:`
    Pace,
    /// `target:`
    Target,
    /// `time:`
    Time,
    /// `duration:`
    Duration,
}

/// The measured part of a set line.
#[derive(Debug, Clone, PartialEq)]
pub enum SetBody {
    /// `weight × reps`, e.g. `80kg × 5` or `BW × 10`.
    Load {
        /// Mass; `None` for bodyweight.
        weight: Option<f64>,
        /// Unit of `weight`.
        unit: SetUnit,
        /// False when the line omitted kg, which is read as kilograms.
        unit_explicit: bool,
        /// Repetitions.
        reps: u32,
    },
    /// A duration alone, e.g. `60s` or `1:30`.
    Timed {
        /// Duration token as written.
        duration: String,
    },
    /// A distance alone, e.g. `400m`.
    Distance {
        /// Distance token as written.
        distance: String,
    },
    /// Distance × time. `load` is set only when `@<number>kg` or `@<number>lbs`
    /// is the rest of the line after that pair.
    Cardio {
        /// Distance token as written.
        distance: String,
        /// Duration token as written.
        duration: String,
        /// Optional trailing mass.
        load: Option<CardioLoad>,
    },
    /// `label: value`, e.g. `pace: 5:30/km`.
    Labeled {
        /// Which label.
        label: SetLabel,
        /// Value text, trimmed.
        value: String,
    },
}

/// A set line read into its parts.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSet {
    /// Marked `*warmup*`.
    pub warmup: bool,
    /// Quoted note (`"..."`) without the quotes, if any.
    pub note: Option<String>,
    /// `@RPE` value, if any.
    pub rpe: Option<f64>,
    /// Measured part of the line.
    pub body: SetBody,
}

/// One set of an [`ExerciseView`].
#[derive(Debug, Clone, PartialEq)]
pub struct SetView {
    /// Position within the exercise, from 0.
    pub index: usize,
    /// Line text after the `- ` marker, trimmed.
    pub raw: String,
    /// Parsed reading of `raw`.
    pub parsed: ParsedSet,
}

/// One exercise heading and the sets under it.
#[derive(Debug, Clone, PartialEq)]
pub struct ExerciseView {
    /// Position in the document, from 0; see [`ExerciseRef`].
    pub index: usize,
    /// Heading level: 2 for `##`, 3 for `###`.
    pub level: u8,
    /// Heading text as written, including any `1.` numbering.
    pub raw_heading: String,
    /// Heading text with leading numbering removed.
    pub name: String,
    /// Sets in source order.
    pub sets: Vec<SetView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BlockKind {
    Heading {
        date: Option<String>,
        title: String,
    },
    Metadata {
        key: String,
        value: String,
    },
    Exercise {
        level: u8,
        raw_heading: String,
        name: String,
    },
    Set {
        raw: String,
        parsed: ParsedSet,
    },
    Note {
        text: String,
    },
    Blank,
    Rule,
    Watermark,
    Opaque {
        construct: Unpreserved,
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Block {
    pub span: Span,
    pub kind: BlockKind,
}

/// A `.workout.md` document that keeps the original text.
///
/// This is not the SDK workout tree. There is no conversion into `Workout`
/// or `Node`.
#[must_use]
#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownDocument {
    pub(crate) source: String,
    pub(crate) blocks: Vec<Block>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) editability: Editability,
}
