/// Why a document cannot be edited yet.
///
/// The original text is still retained. These variants mean the semantic
/// reading is incomplete, so the document stays read-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unpreserved {
    Streams,
    Laps,
    OtherFence,
    UnclosedFence,
    UnparsedSet,
    UnattachedList,
    ExtraHeading,
    UnknownLine,
    MixedNewlines,
}

/// A construct this prototype does not yet preserve.
///
/// In-file cases stay in the source and make the document read-only.
/// The last entries are SDK-tree concepts that have no lossless `.workout.md`
/// mapping, so this crate does not convert into the workout tree at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnpreservedNote {
    pub id: &'static str,
    pub reason: &'static str,
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: usize,
    pub construct: Unpreserved,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Editability {
    Editable,
    ReadOnly { diagnostics: Vec<Diagnostic> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub date: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetaEntry {
    pub key: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExerciseRef(pub usize);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MassUnit {
    Kg,
    Lbs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetUnit {
    Kg,
    Lbs,
    Bodyweight,
}

/// Mass on a distance × time set. The unit is always written, so this is
/// never an implicit kilogram.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CardioLoad {
    pub weight: f64,
    pub unit: MassUnit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetLabel {
    Distance,
    Pace,
    Target,
    Time,
    Duration,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SetBody {
    Load {
        weight: Option<f64>,
        unit: SetUnit,
        /// False when the line omitted kg, which is read as kilograms.
        unit_explicit: bool,
        reps: u32,
    },
    Timed {
        duration: String,
    },
    Distance {
        distance: String,
    },
    /// Distance × time. `load` is set only when `@<number>kg` or `@<number>lbs`
    /// is the rest of the line after that pair.
    Cardio {
        distance: String,
        duration: String,
        load: Option<CardioLoad>,
    },
    Labeled {
        label: SetLabel,
        value: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedSet {
    pub warmup: bool,
    pub note: Option<String>,
    pub rpe: Option<f64>,
    pub body: SetBody,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SetView {
    pub index: usize,
    pub raw: String,
    pub parsed: ParsedSet,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExerciseView {
    pub index: usize,
    pub level: u8,
    pub raw_heading: String,
    pub name: String,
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
#[derive(Debug, Clone, PartialEq)]
pub struct MarkdownDocument {
    pub(crate) source: String,
    pub(crate) blocks: Vec<Block>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) editability: Editability,
}
