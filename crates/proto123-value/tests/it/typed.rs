use chrono::NaiveDate;
use proto123_value::{
    CurrencyCode, ErrorKind, MAX_TEXT, NumKind, TypedNumber, Value, date_to_serial,
    format_clock_time, format_iso_datetime, format_iso_duration, parse_clock_time, parse_iso_date,
    parse_iso_datetime, parse_iso_duration, serial_to_date,
};

fn typed(kind: NumKind, value: f64) -> TypedNumber {
    TypedNumber::new(kind, value).expect("finite")
}

/// Serial for 2026-11-26, computed from the calendar rather than hard-coded.
fn serial_2026_11_26() -> f64 {
    let date = NaiveDate::from_ymd_opt(2026, 11, 26).expect("valid date");
    date_to_serial(date).expect("in range")
}

#[test]
fn date_serial_counts_days_from_the_null_date() {
    assert_eq!(
        date_to_serial(NaiveDate::from_ymd_opt(1899, 12, 30).unwrap()),
        Some(0.0)
    );
    assert_eq!(parse_iso_date("1900-01-01"), Some(2.0));
    assert_eq!(serial_to_date(0.0), NaiveDate::from_ymd_opt(1899, 12, 30));
    assert_eq!(serial_to_date(2.0), NaiveDate::from_ymd_opt(1900, 1, 1));
}

#[test]
fn fr034_display_table_for_a_date() {
    let date = typed(NumKind::Date, serial_2026_11_26());
    assert_eq!(date.grid_text(9), "26-Nov-26");
    assert_eq!(date.formula_text(), "2026-11-26");
    assert_eq!(date.tag(), "(D)");
}

#[test]
fn overflowing_date_fills_with_hashes() {
    let date = typed(NumKind::Date, serial_2026_11_26());
    assert_eq!(date.grid_text(5), "#####");
}

#[test]
fn fr034_display_table_for_a_date_time() {
    let value = serial_2026_11_26() + 14.5 / 24.0;
    let dt = typed(NumKind::DateTime, value);
    assert_eq!(dt.grid_text(9), "26-Nov-26");
    assert_eq!(dt.formula_text(), "2026-11-26T14:30:00");
    assert_eq!(dt.tag(), "(D)");
}

#[test]
fn fr034_display_table_for_a_time_including_durations_and_negatives() {
    let time = typed(NumKind::Time, 1.5);
    assert_eq!(time.grid_text(8), "36:00:00");
    assert_eq!(time.formula_text(), "36:00:00");
    assert_eq!(time.tag(), "(T)");
    assert_eq!(typed(NumKind::Time, -1.0 / 24.0).grid_text(9), "-01:00:00");
}

#[test]
fn fr034_display_table_for_a_percent() {
    let pct = typed(NumKind::Percent, 0.25);
    assert_eq!(pct.grid_text(9), "25%");
    assert_eq!(pct.formula_text(), "0.25");
    assert_eq!(pct.tag(), "(P)");
}

#[test]
fn fr034_display_table_for_currency() {
    let plain = typed(NumKind::Currency(None), 1234.5);
    assert_eq!(plain.grid_text(9), "1234.50");
    assert_eq!(plain.formula_text(), "1234.5");
    assert_eq!(plain.tag(), "(C)");

    let eur = typed(NumKind::Currency(CurrencyCode::new("EUR")), 0.125);
    assert_eq!(eur.grid_text(9), "0.13");
    assert_eq!(eur.tag(), "(C EUR)");
}

#[test]
fn iso_date_and_date_time_round_trip_with_microseconds() {
    assert_eq!(
        parse_iso_date("2026-11-26").map(|s| serial_2026_11_26() == s),
        Some(true)
    );
    let text = "2026-11-26T14:30:00.123456";
    let serial = parse_iso_datetime(text).expect("parses");
    assert_eq!(format_iso_datetime(serial).as_deref(), Some(text));
    let spaced = parse_iso_datetime("2026-11-26 14:30:00").expect("space separator");
    assert_eq!(
        format_iso_datetime(spaced).as_deref(),
        Some("2026-11-26T14:30:00")
    );
}

#[test]
fn clock_times_parse_and_print() {
    let short = parse_clock_time("9:05").expect("H:MM");
    assert_eq!(format_clock_time(short), "09:05:00");
    let frac = parse_clock_time("12:34:56.789").expect("HH:MM:SS.fff");
    assert_eq!(format_clock_time(frac), "12:34:57");
    assert!((frac - (12.0 * 3600.0 + 34.0 * 60.0 + 56.789) / 86_400.0).abs() < 1e-12);
}

#[test]
fn durations_follow_the_iso_rules() {
    let pt = parse_iso_duration("PT12H30M00S").expect("12h30m");
    assert_eq!(format_clock_time(pt), "12:30:00");
    assert_eq!(format_iso_duration(pt), "PT12H30M00S");

    let negative = parse_iso_duration("-PT1H").expect("negative");
    assert_eq!(format_clock_time(negative), "-01:00:00");

    assert_eq!(
        format_clock_time(parse_iso_duration("PT36H").unwrap()),
        "36:00:00"
    );
    assert_eq!(
        format_clock_time(parse_iso_duration("P1DT2H").unwrap()),
        "26:00:00"
    );
}

#[test]
fn year_and_month_durations_are_rejected() {
    assert_eq!(parse_iso_duration("P1M"), None);
    assert_eq!(parse_iso_duration("P1Y"), None);
    assert_eq!(parse_iso_duration("P1MT1H"), None);
}

#[test]
fn text_limit_is_exact_at_32767_code_points() {
    let at_limit = "a".repeat(MAX_TEXT);
    assert_eq!(Value::text(at_limit.clone()), Value::Text(at_limit));
    let over = "a".repeat(MAX_TEXT + 1);
    assert_eq!(Value::text(over), Value::Error(ErrorKind::Value));
    // Code points, not bytes: 32,767 two-byte characters are still within the limit.
    let accented = "é".repeat(MAX_TEXT);
    assert!(matches!(Value::text(accented), Value::Text(_)));
}

#[test]
fn non_finite_typed_numbers_are_refused() {
    assert!(TypedNumber::new(NumKind::Date, f64::NAN).is_none());
    assert!(TypedNumber::new(NumKind::Percent, f64::INFINITY).is_none());
    assert!(TypedNumber::new(NumKind::Time, f64::NEG_INFINITY).is_none());
}

#[test]
fn typed_values_act_as_their_number() {
    assert_eq!(
        Value::Typed(typed(NumKind::Percent, 0.5)).as_number(),
        Some(0.5)
    );
    assert_eq!(Value::Number(2.0).as_number(), Some(2.0));
    assert_eq!(Value::Text("x".into()).as_number(), None);
}

#[test]
fn currency_codes_must_be_three_upper_case_letters() {
    assert!(CurrencyCode::new("USD").is_some());
    assert!(CurrencyCode::new("usd").is_none());
    assert!(CurrencyCode::new("US").is_none());
    assert!(CurrencyCode::new("US1").is_none());
}
