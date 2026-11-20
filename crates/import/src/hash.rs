use sha2::{Digest, Sha256};

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes), 64)
}

pub(crate) fn hex_prefix(digest: &[u8], chars: usize) -> String {
    hex_encode(digest, chars)
}

fn hex_encode(bytes: &[u8], chars: usize) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(chars);
    for byte in bytes {
        if out.len() >= chars {
            break;
        }
        out.push(HEX[(byte >> 4) as usize] as char);
        if out.len() >= chars {
            break;
        }
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// `<source>-` plus the first 16 hex chars of sha256(source ‖ wall time ‖ name).
/// A later non-adjacent copy of the same key appends `#2`, `#3`, … to the input.
pub(crate) fn import_id(
    source: &str,
    wall_time: &str,
    workout_name: &str,
    occurrence: u32,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(source.as_bytes());
    hasher.update(wall_time.as_bytes());
    hasher.update(workout_name.as_bytes());
    if occurrence > 1 {
        hasher.update(format!("#{occurrence}").as_bytes());
    }
    format!("{source}-{}", hex_prefix(&hasher.finalize(), 16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_id_concatenates_without_a_separator_and_suffixes_duplicates() {
        let first = import_id("strong", "2024-01-08 06:45:00", "Morning Strength", 1);
        let mut hasher = Sha256::new();
        hasher.update(b"strong");
        hasher.update(b"2024-01-08 06:45:00");
        hasher.update(b"Morning Strength");
        assert_eq!(
            first,
            format!("strong-{}", hex_prefix(&hasher.finalize(), 16))
        );
        assert_ne!(
            first,
            import_id("strong", "2024-01-08 06:45:00", "Morning Strength", 2)
        );
        assert_ne!(
            first,
            import_id("hevy", "2024-01-08 06:45:00", "Morning Strength", 1)
        );
        assert_eq!(first.len(), "strong-".len() + 16);
    }
}
