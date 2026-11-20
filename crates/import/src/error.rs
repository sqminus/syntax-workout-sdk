use std::fmt;

use crate::Layout;

/// One cell the importer refused. Import is atomic: any fault rejects the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldFault {
    pub line: usize,
    pub column: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    NotUtf8,
    Empty,
    /// The file has a recognized header and no data rows.
    NoWorkoutRows,
    /// A quote opened and never closed. `line` is the line where the record started.
    UnclosedQuote {
        line: usize,
    },
    Csv {
        line: usize,
        message: String,
    },
    UnknownLayout {
        header: String,
        delimiter: char,
    },
    /// A header we recognize and deliberately do not map in this slice.
    UnsupportedLayout {
        layout: &'static str,
        reason: &'static str,
    },
    TimezoneRequired,
    InvalidTimezone {
        name: String,
    },
    WeightUnitRequired {
        layout: Layout,
    },
    WeightUnitUnexpected {
        layout: Layout,
    },
    DistanceUnitRequired {
        layout: Layout,
    },
    DistanceUnitUnexpected {
        layout: Layout,
    },
    InvalidFields {
        faults: Vec<FieldFault>,
    },
    /// Generated markdown was not `Editable`. This is a writer bug, not user data.
    NotEditable {
        diagnostics: String,
    },
    Inconsistent {
        message: String,
    },
}

impl ImportError {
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
