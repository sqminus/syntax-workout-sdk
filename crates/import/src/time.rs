use jiff::Zoned;
use jiff::civil::DateTime;
use jiff::tz::{Disambiguation, TimeZone};

use crate::error::ImportError;
use crate::model::TzWarning;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedTime {
    pub started_at: String,
    pub utc: String,
    pub warning: Option<TzWarning>,
}

pub(crate) fn require_timezone(name: &str) -> Result<TimeZone, ImportError> {
    if name.trim().is_empty() {
        return Err(ImportError::TimezoneRequired);
    }
    TimeZone::get(name).map_err(|_| ImportError::InvalidTimezone {
        name: name.to_string(),
    })
}

/// Strong wall times are `YYYY-MM-DD HH:MM:SS` with no `T` and no zone.
pub(crate) fn parse_wall(raw: &str) -> Option<DateTime> {
    let bytes = raw.as_bytes();
    if bytes.len() != 19 {
        return None;
    }
    let shape = bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b' '
        && bytes[13] == b':'
        && bytes[16] == b':';
    let digits = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18]
        .into_iter()
        .all(|index| bytes[index].is_ascii_digit());
    if !shape || !digits {
        return None;
    }
    raw.parse().ok()
}

pub(crate) fn resolve(wall: &str, zone: &TimeZone) -> Result<ResolvedTime, ImportError> {
    let civil = parse_wall(wall).ok_or_else(|| ImportError::Inconsistent {
        message: format!("wall time {wall} is not YYYY-MM-DD HH:MM:SS"),
    })?;
    let ambiguous = zone.to_ambiguous_zoned(civil);
    let zoned = ambiguous
        .clone()
        .disambiguate(Disambiguation::Compatible)
        .map_err(|err| ImportError::Inconsistent {
            message: format!("could not resolve {wall}: {err}"),
        })?;
    let warning = match ambiguous.disambiguate(Disambiguation::Reject) {
        Ok(_) => None,
        Err(_) if zoned.datetime() == civil => Some(TzWarning::RepeatedHour {
            offset: offset_of(&zoned),
        }),
        Err(_) => Some(TzWarning::SkippedHour {
            shifted_to: format_local(&zoned),
        }),
    };
    Ok(ResolvedTime {
        started_at: format_local(&zoned),
        utc: zoned.timestamp().to_string(),
        warning,
    })
}

fn format_local(zoned: &Zoned) -> String {
    zoned.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn offset_of(zoned: &Zoned) -> String {
    let local = format_local(zoned);
    local[local.len() - 6..].to_string()
}
