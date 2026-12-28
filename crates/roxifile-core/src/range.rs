pub fn parse_byte_range(header: Option<&str>, size: u64) -> Option<(u64, u64, bool)> {
    let Some(value) = header else {
        return Some((0, size, false));
    };
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    if size == 0 || b.contains(',') {
        return None;
    }
    let number = |s: &str| {
        if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) {
            s.parse::<u64>().ok()
        } else {
            None
        }
    };
    if a.is_empty() {
        let n = number(b)?;
        if n == 0 {
            return None;
        }
        return Some((size.saturating_sub(n), size, true));
    }
    let start = number(a)?;
    if start >= size {
        return None;
    }
    let end = if b.is_empty() {
        size
    } else {
        number(b)?.saturating_add(1).min(size)
    };
    if end <= start {
        return None;
    }
    Some((start, end, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_bounded_and_support_suffixes() {
        assert_eq!(parse_byte_range(None, 10), Some((0, 10, false)));
        assert_eq!(parse_byte_range(Some("bytes=2-5"), 10), Some((2, 6, true)));
        assert_eq!(parse_byte_range(Some("bytes=8-"), 10), Some((8, 10, true)));
        assert_eq!(parse_byte_range(Some("bytes=-4"), 10), Some((6, 10, true)));
        assert_eq!(
            parse_byte_range(Some("bytes=8-18446744073709551615"), 10),
            Some((8, 10, true))
        );
        for value in [
            "bytes=10-",
            "bytes=5-3",
            "bytes=-0",
            "bytes=0-1,2-3",
            "bytes=+1-",
            "invalid",
        ] {
            assert_eq!(parse_byte_range(Some(value), 10), None);
        }
        assert_eq!(parse_byte_range(Some("bytes=0-"), 0), None);
    }
}
