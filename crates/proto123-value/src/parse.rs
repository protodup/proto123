//! Parsing helpers shared by the engine's entry classifier and the CSV importer.

/// Parses a plain decimal number: `^[+-]?(\d+\.?\d*|\.\d+)([eE][+-]?\d+)?$` (Spec 001 FR-004).
///
/// Returns `None` when the text is not plain-number syntax. Returns `Some` for syntax that
/// parses, including out-of-range magnitudes that become infinite (e.g. `1e400`); callers
/// decide how to treat non-finite values.
pub fn parse_plain_number(s: &str) -> Option<f64> {
    if !is_plain_number(s) {
        return None;
    }
    s.parse::<f64>().ok()
}

/// Checked byte by byte, so no regex or extra dependency is needed.
fn is_plain_number(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(b.first(), Some(b'+' | b'-')) {
        i += 1;
    }
    let int_start = i;
    while b.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    let int_digits = i - int_start;
    let mut frac_digits = 0;
    if b.get(i) == Some(&b'.') {
        i += 1;
        let frac_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        frac_digits = i - frac_start;
    }
    if int_digits == 0 && frac_digits == 0 {
        return false;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(b.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        let exp_start = i;
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
        if i == exp_start {
            return false;
        }
    }
    i == b.len()
}

#[cfg(test)]
mod tests {
    use super::parse_plain_number;

    #[test]
    fn accepts_plain_forms_with_exact_values() {
        assert_eq!(parse_plain_number("12"), Some(12.0));
        assert_eq!(parse_plain_number("-3.5"), Some(-3.5));
        assert_eq!(parse_plain_number(".5"), Some(0.5));
        assert_eq!(parse_plain_number("5."), Some(5.0));
        assert_eq!(parse_plain_number("+2E-2"), Some(0.02));
    }

    #[test]
    fn rejects_non_plain_syntax() {
        for s in [
            "", "+", ".", "e5", "1e", "1e+", "1_000", "0x1F", " 1", "1 ", "inf", "NaN",
        ] {
            assert_eq!(parse_plain_number(s), None, "{s:?}");
        }
    }

    #[test]
    fn out_of_range_plain_syntax_is_infinite_not_none() {
        assert_eq!(parse_plain_number("1e400"), Some(f64::INFINITY));
    }
}
