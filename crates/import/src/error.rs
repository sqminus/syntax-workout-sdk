//! [`ImportError`] and [`FieldFault`].

use std::fmt;

use crate::Layout;

/// One cell the importer refused. Import is atomic: any fault rejects the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldFault {
    /// 1-based CSV line number.
    pub line: usize,
    /// Header name of the column.
    pub column: String,
    /// Why the cell was refused.
    pub reason: String,
}

/// Why an import was rejected. A rejected import produces no files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The bytes are not valid UTF-8.
    NotUtf8,
    /// The file is empty.
    Empty,
    /// The file has a recognized header and no data rows.
    NoWorkoutRows,
    /// A quote opened and never closed. `line` is the line where the record started.
    UnclosedQuote {
        /// 1-based line number.
        line: usize,
    },
    /// The CSV reader failed.
    Csv {
        /// 1-based line number.
        line: usize,
        /// Reader error message.
        message: String,
    },
    /// The header matches no known layout.
    UnknownLayout {
        /// Header row as read.
        header: String,
        /// Detected delimiter.
        delimiter: char,
    },
    /// A recognized header this crate deliberately does not map (Strong A).
    UnsupportedLayout {
        /// Layout name, e.g. `strong-a`.
        layout: &'static str,
        /// Why it is not mapped.
        reason: &'static str,
    },
    /// [`ImportOptions::timezone`](crate::ImportOptions::timezone) is empty.
    TimezoneRequired,
    /// The timezone is not a known IANA name.
    InvalidTimezone {
        /// Name as passed.
        name: String,
    },
    /// The layout needs [`ImportOptions::weight_unit`](crate::ImportOptions::weight_unit).
    WeightUnitRequired {
        /// Detected layout.
        layout: Layout,
    },
    /// The layout names its weight unit, so none may be passed.
    WeightUnitUnexpected {
        /// Detected layout.
        layout: Layout,
    },
    /// The layout needs [`ImportOptions::distance_unit`](crate::ImportOptions::distance_unit).
    DistanceUnitRequired {
        /// Detected layout.
        layout: Layout,
    },
    /// The layout names its distance unit, so none may be passed.
    DistanceUnitUnexpected {
        /// Detected layout.
        layout: Layout,
    },
    /// One or more cells could not be read.
    InvalidFields {
        /// Every refused cell.
        faults: Vec<FieldFault>,
    },
    /// Generated markdown was not `Editable`. This is a writer bug, not user data.
    NotEditable {
        /// Parser diagnostics, joined.
        diagnostics: String,
    },
    /// Internal invariant failed, or [`crate::project`] found markdown and
    /// manifest that disagree.
    Inconsistent {
        /// What disagreed.
        message: String,
    },
}

impl ImportError {
    /// Always `true`: import is atomic, so any error means no file is written.
    pub fn produces_no_files(&self) -> bool {
        true
    }
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotUtf8 => write!(f, "CSV is not valid UTF-8"),
            Self::Empty => write!(f, "CSV is empty"),
            Self::NoWorkoutRows => write!(f, "CSV has a header but no workout rows"),
            Self::UnclosedQuote { line } => {
                write!(f, "unclosed quote starting at line {line}")
            }
            Self::Csv { line, message } => write!(f, "CSV parse error at line {line}: {message}"),
            Self::UnknownLayout { header, delimiter } => write!(
                f,
                "unrecognized CSV header with delimiter '{delimiter}': {header}. Export again with the app set to English"
            ),
            Self::UnsupportedLayout { layout, reason } => {
                write!(f, "unsupported layout {layout}: {reason}")
            }
            Self::TimezoneRequired => {
                write!(f, "timezone is required and has no default")
            }
            Self::InvalidTimezone { name } => {
                write!(f, "unknown IANA timezone '{name}'")
            }
            Self::WeightUnitRequired { layout } => write!(
                f,
                "{layout} has no weight unit column; pass weight_unit (kg or lbs)"
            ),
            Self::WeightUnitUnexpected { layout } => {
                write!(
                    f,
                    "{layout} already names its weight unit; do not pass weight_unit"
                )
            }
            Self::DistanceUnitRequired { layout } => write!(
                f,
                "{layout} has no distance unit column; pass distance_unit (km, mi, or m)"
            ),
            Self::DistanceUnitUnexpected { layout } => write!(
                f,
                "{layout} already names its distance unit; do not pass distance_unit"
            ),
            Self::InvalidFields { faults } => {
                write!(f, "rejected {} field(s):", faults.len())?;
                for fault in faults {
                    write!(
                        f,
                        "\n  line {}: {}: {}",
                        fault.line, fault.column, fault.reason
                    )?;
                }
                Ok(())
            }
            Self::NotEditable { diagnostics } => {
                write!(f, "generated markdown is not editable: {diagnostics}")
            }
            Self::Inconsistent { message } => write!(f, "import plan is inconsistent: {message}"),
        }
    }
}

impl std::error::Error for ImportError {}
