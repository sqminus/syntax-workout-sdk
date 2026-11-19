use crate::model::{CardioLoad, MassUnit, ParsedSet, SetBody, SetLabel, SetUnit};

pub(crate) fn parse_set_body(input: &str) -> Option<ParsedSet> {
    let mut line = input.to_string();
    let note = match take_note(&mut line) {
        Take::Absent => None,
        Take::Present(note) => Some(note),
        Take::Invalid => return None,
    };
    let warmup = match take_warmup(&mut line) {
        Take::Absent => false,
        Take::Present(()) => true,
        Take::Invalid => return None,
    };
    let rpe = match take_rpe(&mut line) {
        Take::Absent => None,
        Take::Present(rpe) => Some(rpe),
        Take::Invalid => return None,
    };
    let body = parse_body(line.trim())?;
    Some(ParsedSet {
        warmup,
        note,
        rpe,
        body,
    })
}

enum Take<T> {
    Absent,
    Present(T),
    Invalid,
}

fn take_note(line: &mut String) -> Take<String> {
    let Some(start) = line.find('"') else {
        return Take::Absent;
    };
    let rest_from = start + 1;
    let Some(rel_end) = line[rest_from..].find('"') else {
        return Take::Invalid;
    };
    let end = rest_from + rel_end;
    let note = line[rest_from..end].to_string();
    if note.is_empty() || line[end + 1..].contains('"') {
        return Take::Invalid;
    }
    line.replace_range(start..end + 1, "");
    Take::Present(note)
}

fn take_warmup(line: &mut String) -> Take<()> {
    let Some(pos) = line.find("*warmup*") else {
        return Take::Absent;
    };
    let after = pos + "*warmup*".len();
    if line[after..].contains("*warmup*") {
        return Take::Invalid;
    }
    line.replace_range(pos..after, "");
    Take::Present(())
}

fn take_rpe(line: &mut String) -> Take<f64> {
    let lower = line.to_ascii_lowercase();
    let Some(pos) = lower.find("@rpe") else {
        return Take::Absent;
    };
    if lower[pos + 4..].contains("@rpe") {
        return Take::Invalid;
    }
    let bytes = line.as_bytes();
    let mut i = pos + 4;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let Some((value, consumed)) = parse_number_prefix(&line[i..]) else {
        return Take::Invalid;
    };
    if !value.is_finite() || value < 0.0 {
        return Take::Invalid;
    }
    line.replace_range(pos..i + consumed, "");
    Take::Present(value)
}

fn parse_body(line: &str) -> Option<SetBody> {
    if line.is_empty() {
        return None;
    }
    if let Some(body) = parse_labeled(line) {
        return Some(body);
    }
    if let Some(body) = parse_cardio(line) {
        return Some(body);
    }
    if let Some(distance) = canonical_distance(line) {
        return Some(SetBody::Distance { distance });
    }
    if is_duration_token(line) {
        return Some(SetBody::Timed {
            duration: line.to_string(),
        });
    }
    parse_load(line)
}

fn parse_labeled(line: &str) -> Option<SetBody> {
    let (name, value) = line.split_once(':')?;
    let name = name.trim();
    if name.is_empty() || name.chars().any(char::is_whitespace) {
        return None;
    }
    let label = match name {
        n if n.eq_ignore_ascii_case("distance") => SetLabel::Distance,
        n if n.eq_ignore_ascii_case("pace") => SetLabel::Pace,
        n if n.eq_ignore_ascii_case("target") => SetLabel::Target,
        n if n.eq_ignore_ascii_case("time") => SetLabel::Time,
        n if n.eq_ignore_ascii_case("duration") => SetLabel::Duration,
        _ => return None,
    };
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(SetBody::Labeled {
        label,
        value: value.to_string(),
    })
}

fn parse_cardio(line: &str) -> Option<SetBody> {
    let (left, right) = split_times(line)?;
    let distance = canonical_distance(left)?;
    let (duration, rest) = split_duration_prefix(right.trim())?;
    let rest = rest.trim();
    let load = if rest.is_empty() {
        None
    } else {
        Some(parse_cardio_load(rest)?)
    };
    Some(SetBody::Cardio {
        distance,
        duration: duration.to_string(),
        load,
    })
}

/// `@<number>kg|lbs` is a load only when it is the entire remainder of a
/// distance × time line. Anything else, including a missing unit, fails the
/// whole line so the text stays read-only.
fn parse_cardio_load(rest: &str) -> Option<CardioLoad> {
    let rest = rest.strip_prefix('@')?.trim_start();
    let (weight, after) = split_leading_number(rest)?;
    if !weight.is_finite() || weight < 0.0 {
        return None;
    }
    let unit = match after.trim() {
        unit if unit.eq_ignore_ascii_case("kg") => MassUnit::Kg,
        unit if unit.eq_ignore_ascii_case("lbs") => MassUnit::Lbs,
        _ => return None,
    };
    Some(CardioLoad { weight, unit })
}

fn split_duration_prefix(token: &str) -> Option<(&str, &str)> {
    let mut best = 0usize;
    for (offset, ch) in token.char_indices() {
        if ch.is_whitespace() {
            break;
        }
        let end = offset + ch.len_utf8();
        if is_duration_token(&token[..end]) {
            best = end;
        }
    }
    if best == 0 {
        return None;
    }
    Some((&token[..best], &token[best..]))
}

fn parse_load(line: &str) -> Option<SetBody> {
    let (left, right) = split_times(line)?;
    let reps = parse_u32_full(right.trim())?;
    let left = left.trim();
    if left.eq_ignore_ascii_case("bw") {
        return Some(SetBody::Load {
            weight: None,
            unit: SetUnit::Bodyweight,
            unit_explicit: true,
            reps,
        });
    }
    let (weight, rest) = split_leading_number(left)?;
    let unit_str = rest.trim();
    if !weight.is_finite() || weight < 0.0 {
        return None;
    }
    let (unit, unit_explicit) = if unit_str.is_empty() {
        (SetUnit::Kg, false)
    } else if unit_str.eq_ignore_ascii_case("kg") {
        (SetUnit::Kg, true)
    } else if unit_str.eq_ignore_ascii_case("lbs") {
        (SetUnit::Lbs, true)
    } else {
        return None;
    };
    Some(SetBody::Load {
        weight: Some(weight),
        unit,
        unit_explicit,
        reps,
    })
}

pub(crate) fn canonical_distance(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let (amount, rest) = split_leading_number(raw)?;
    if !amount.is_finite() || amount < 0.0 {
        return None;
    }
    let unit = match rest.trim().to_ascii_lowercase().as_str() {
        "km" => "km",
        "mi" | "mile" | "miles" => "mi",
        "m" | "meter" | "meters" => "m",
        _ => return None,
    };
    Some(format!("{}{unit}", format_num(amount)))
}

pub(crate) fn is_duration_token(token: &str) -> bool {
    if token.is_empty() || token.chars().any(char::is_whitespace) {
        return false;
    }
    let parts: Vec<&str> = token.split(':').collect();
    match parts.as_slice() {
        [one] => is_u32_suffix(one),
        [hours, minutes] => is_u32(hours) && is_mm_suffix(minutes),
        [hours, minutes, seconds] => is_u32(hours) && is_mm(minutes) && is_mm(seconds),
        _ => false,
    }
}

fn is_u32(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit())
}

fn is_mm(token: &str) -> bool {
    token.len() == 2 && is_u32(token)
}

fn is_mm_suffix(token: &str) -> bool {
    if is_mm(token) {
        return true;
    }
    let bytes = token.as_bytes();
    bytes.len() == 3 && is_mm(&token[..2]) && (bytes[2] == b's' || bytes[2] == b'm')
}

fn is_u32_suffix(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let digits = match bytes.last() {
        Some(b's' | b'm') if bytes.len() > 1 => &token[..token.len() - 1],
        _ => token,
    };
    is_u32(digits)
}

fn parse_u32_full(token: &str) -> Option<u32> {
    if !is_u32(token) {
        return None;
    }
    token.parse().ok()
}

pub(crate) fn split_leading_number(token: &str) -> Option<(f64, &str)> {
    let bytes = token.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return None;
    }
    let mut end = 0;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        let frac = end + 1;
        let mut cursor = frac;
        while cursor < bytes.len() && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        if cursor > frac {
            end = cursor;
        }
    }
    let value = token[..end].parse().ok()?;
    Some((value, &token[end..]))
}

fn parse_number_prefix(token: &str) -> Option<(f64, usize)> {
    let (value, rest) = split_leading_number(token)?;
    Some((value, token.len() - rest.len()))
}

fn split_times(line: &str) -> Option<(&str, &str)> {
    for (index, ch) in line.char_indices() {
        if ch == '×' || ch == 'x' || ch == 'X' {
            let next = index + ch.len_utf8();
            return Some((&line[..index], &line[next..]));
        }
    }
    None
}

pub(crate) fn format_num(value: f64) -> String {
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(set: &ParsedSet) -> (Option<f64>, SetUnit, bool, u32) {
        match set.body {
            SetBody::Load {
                weight,
                unit,
                unit_explicit,
                reps,
            } => (weight, unit, unit_explicit, reps),
            _ => panic!("expected a loaded set, got {:?}", set.body),
        }
    }

    #[test]
    fn parses_strength_annotations() {
        let set = parse_set_body(r#"80kg × 5 @RPE8 *warmup* "felt strong""#).unwrap();
        let (weight, unit, explicit, reps) = load(&set);
        assert_eq!(weight, Some(80.0));
        assert_eq!(unit, SetUnit::Kg);
        assert!(explicit);
        assert_eq!(reps, 5);
        assert_eq!(set.rpe, Some(8.0));
        assert!(set.warmup);
        assert_eq!(set.note.as_deref(), Some("felt strong"));
    }

    #[test]
    fn parses_ascii_x_lbs_bodyweight_and_implicit_kg() {
        let lbs = parse_set_body("185lbs x 5").unwrap();
        assert_eq!(load(&lbs).1, SetUnit::Lbs);
        let bw = parse_set_body("bw × 12").unwrap();
        assert_eq!(load(&bw).1, SetUnit::Bodyweight);
        assert_eq!(load(&bw).0, None);
        let implicit = parse_set_body("80 × 5").unwrap();
        assert!(!load(&implicit).2);
        assert_eq!(load(&implicit).1, SetUnit::Kg);
    }

    #[test]
    fn parses_time_distance_and_labels() {
        assert!(matches!(
            parse_set_body("60s").unwrap().body,
            SetBody::Timed { .. }
        ));
        assert!(matches!(
            parse_set_body("1:05:30").unwrap().body,
            SetBody::Timed { .. }
        ));
        match parse_set_body("5 km").unwrap().body {
            SetBody::Distance { distance } => assert_eq!(distance, "5km"),
            other => panic!("{other:?}"),
        }
        match parse_set_body("30m").unwrap().body {
            SetBody::Distance { distance } => assert_eq!(distance, "30m"),
            other => panic!("30m is meters, got {other:?}"),
        }
        match parse_set_body("5km × 25:00").unwrap().body {
            SetBody::Cardio {
                distance,
                duration,
                load: None,
            } => {
                assert_eq!(distance, "5km");
                assert_eq!(duration, "25:00");
            }
            other => panic!("{other:?}"),
        }
        match parse_set_body("Pace: 5:30/km").unwrap().body {
            SetBody::Labeled {
                label: SetLabel::Pace,
                value,
            } => assert_eq!(value, "5:30/km"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rejects_lines_that_would_drop_text() {
        for line in [
            "100kg × 5, 80kg × 8",
            "80kg × 8-12",
            "80kg × 5 @RIR2",
            "80% × 5",
            "5 reps",
            "52min",
            "1h30m",
            "[x] 80kg × 5",
            r#"80kg × 5 "open"#,
            "80kg × 5 @RPE8 extra",
            "*warmup* *warmup*",
            "152kg × 50m",
            "@152kg 50m × 2:40",
            "50m @152kg × 2:40",
            "50m × 2:40 @152",
            "50m × 2:40 @152kg extra",
            "50m × 2:40 @152kg @48kg",
            "80kg × 5 @152kg",
            "50m × 2:40 @-1kg",
        ] {
            assert!(parse_set_body(line).is_none(), "{line} should not parse");
        }
    }

    #[test]
    fn parses_load_only_after_distance_and_time() {
        let sled = parse_set_body("50m × 2:40 @152kg").unwrap();
        assert!(sled.note.is_none());
        assert_eq!(sled.rpe, None);
        assert!(!sled.warmup);
        match sled.body {
            SetBody::Cardio {
                distance,
                duration,
                load: Some(load),
            } => {
                assert_eq!(distance, "50m");
                assert_eq!(duration, "2:40");
                assert_eq!(load.weight, 152.0);
                assert_eq!(load.unit, MassUnit::Kg);
            }
            other => panic!("{other:?}"),
        }

        let carry = parse_set_body(r#"200m × 1:55 @48kg "2×24kg""#).unwrap();
        assert_eq!(carry.note.as_deref(), Some("2×24kg"));
        match carry.body {
            SetBody::Cardio {
                distance,
                duration,
                load: Some(load),
            } => {
                assert_eq!(distance, "200m");
                assert_eq!(duration, "1:55");
                assert_eq!(load.weight, 48.0);
                assert_eq!(load.unit, MassUnit::Kg);
            }
            other => panic!("{other:?}"),
        }

        let lbs = parse_set_body("25m × 0:45 @300lbs").unwrap();
        match lbs.body {
            SetBody::Cardio {
                load: Some(load), ..
            } => {
                assert_eq!(load.weight, 300.0);
                assert_eq!(load.unit, MassUnit::Lbs);
            }
            other => panic!("{other:?}"),
        }
        match parse_set_body("25m × 0:45 @300LBS").unwrap().body {
            SetBody::Cardio {
                load: Some(load), ..
            } => assert_eq!(load.unit, MassUnit::Lbs),
            other => panic!("{other:?}"),
        }

        let marked = parse_set_body(r#"*warmup* 50m × 2:40 @RPE 8 @152kg "opener""#).unwrap();
        assert!(marked.warmup);
        assert_eq!(marked.rpe, Some(8.0));
        assert_eq!(marked.note.as_deref(), Some("opener"));
        match marked.body {
            SetBody::Cardio {
                distance,
                duration,
                load: Some(load),
            } => {
                assert_eq!(distance, "50m");
                assert_eq!(duration, "2:40");
                assert_eq!(load.weight, 152.0);
                assert_eq!(load.unit, MassUnit::Kg);
            }
            other => panic!("{other:?}"),
        }

        let rpe_only = parse_set_body("50m × 2:40 @RPE8").unwrap();
        assert_eq!(rpe_only.rpe, Some(8.0));
        assert!(matches!(rpe_only.body, SetBody::Cardio { load: None, .. }));

        let spaced = parse_set_body("50 m × 2:40 @ 152 kg").unwrap();
        match spaced.body {
            SetBody::Cardio {
                distance,
                load: Some(load),
                ..
            } => {
                assert_eq!(distance, "50m");
                assert_eq!(load.weight, 152.0);
                assert_eq!(load.unit, MassUnit::Kg);
            }
            other => panic!("{other:?}"),
        }

        match parse_set_body("6kg × 100").unwrap().body {
            SetBody::Load {
                weight: Some(weight),
                unit: SetUnit::Kg,
                unit_explicit: true,
                reps: 100,
            } => assert_eq!(weight, 6.0),
            other => panic!("wall balls stay a loaded rep set, got {other:?}"),
        }
    }

    #[test]
    fn keeps_markers_inside_the_quoted_note() {
        let set = parse_set_body(r#"80kg × 5 "felt *warmup* strong""#).unwrap();
        assert!(!set.warmup);
        assert_eq!(set.note.as_deref(), Some("felt *warmup* strong"));
    }
}
