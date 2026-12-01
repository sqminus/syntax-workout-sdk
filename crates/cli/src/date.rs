//! CLI date and clock helpers.

use std::time::{SystemTime, UNIX_EPOCH};

pub use syntax_workout_markdown::date::{format_date, parse_date};

/// Environment override for "today", so tests and agents get stable windows.
pub const TODAY_ENV: &str = "SYNTAX_TODAY";

/// Today in UTC, or `SYNTAX_TODAY` when it holds a valid date.
pub fn today() -> i64 {
    if let Ok(value) = std::env::var(TODAY_ENV)
        && let Some(days) = parse_date(value.trim())
    {
        return days;
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    (secs / 86_400) as i64
}
