use jiff::ZonedDateTime;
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

/// `YYYY-MM-DD HH:MM:SS` with seconds, for filenames and `resolve`.
pub(crate) fn canonical_wall(civil: DateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        civil.year(),
        civil.month(),
        civil.day(),
        civil.hour(),
        civil.minute(),
        civil.second()
    )
}

/// Hevy wall times are `d MMM yyyy, HH:mm`. The day is not zero-padded.
/// The month must be an English abbreviation (`Sep`, not `Sept`).
pub(crate) fn parse_hevy_wall(raw: &str) -> Option<DateTime> {
    let (date_part, time_part) = raw.split_once(", ")?;
    let mut parts = date_part.split(' ');
    let day = parts.next()?;
    let month = parts.next()?;
    let year = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if day.is_empty()
        || day.len() > 2
        || day.starts_with('0')
        || !day.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let day: i8 = day.parse().ok()?;
    let month = match month {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    if year.len() != 4 || !year.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year: i16 = year.parse().ok()?;
    let bytes = time_part.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 2 || byte.is_ascii_digit())
    {
        return None;
    }
    let hour: i8 = time_part[..2].parse().ok()?;
    let minute: i8 = time_part[3..].parse().ok()?;
    DateTime::new(year, month, day, hour, minute, 0, 0).ok()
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
    let ambiguous = zone.to_ambiguous_zoned_datetime(civil);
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

fn format_local(zoned: &ZonedDateTime) -> String {
    zoned.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

fn offset_of(zoned: &ZonedDateTime) -> String {
    let local = format_local(zoned);
    local[local.len() - 6..].to_string()
}
