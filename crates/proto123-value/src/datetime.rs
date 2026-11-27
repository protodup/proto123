//! Dates, times, and ISO 8601 text (research R5). A date is a whole number of days from
//! the ODF null date `1899-12-30`; a time is a fraction of a day. Calendar steps go through
//! `chrono`; duration arithmetic is plain h/m/s integer arithmetic on microseconds.

use chrono::{Datelike, NaiveDate, TimeDelta};

const MICROS_PER_SECOND: i64 = 1_000_000;
const MICROS_PER_DAY: i64 = 86_400 * MICROS_PER_SECOND;
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn null_date() -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(1899, 12, 30)
}

/// Date for a serial. The fraction is ignored.
pub fn serial_to_date(serial: f64) -> Option<NaiveDate> {
    if !serial.is_finite() || serial.abs() > 3.0e9 {
        return None;
    }
    null_date()?.checked_add_signed(TimeDelta::try_days(serial.floor() as i64)?)
}

/// Whole-day serial for a date.
pub fn date_to_serial(date: NaiveDate) -> Option<f64> {
    let days = date.signed_duration_since(null_date()?).num_days();
    Some(days as f64)
}

/// `n` digits (`min..=max`) with no sign, as an integer.
fn digits(text: &str, min: usize, max: usize) -> Option<i64> {
    if text.len() < min || text.len() > max || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Seconds with an optional fraction of 1–6 digits, as `(seconds, microseconds)`.
fn seconds_micros(text: &str, whole: (usize, usize)) -> Option<(i64, i64)> {
    let (int_text, frac_text) = match text.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (text, None),
    };
    let sec = digits(int_text, whole.0, whole.1)?;
    let us = match frac_text {
        None => 0,
        Some(f) => digits(f, 1, 6)? * 10_i64.pow(6 - f.len() as u32),
    };
    Some((sec, us))
}

/// `HH:MM[:SS[.f{1,6}]]` as microseconds since midnight. The hour may run past 23, which
/// is how durations use it; minutes and seconds must be below 60.
fn clock_micros(text: &str) -> Option<i64> {
    let mut parts = text.split(':');
    let hours = digits(parts.next()?, 1, 6)?;
    let minutes = digits(parts.next()?, 2, 2)?;
    let (seconds, micros) = match parts.next() {
        None => (0, 0),
        Some(s) => seconds_micros(s, (2, 2))?,
    };
    if parts.next().is_some() || minutes > 59 || seconds > 59 {
        return None;
    }
    Some(((hours * 60 + minutes) * 60 + seconds) * MICROS_PER_SECOND + micros)
}

/// `YYYY-MM-DD`.
fn date_part(text: &str) -> Option<NaiveDate> {
    let mut parts = text.split('-');
    let year = digits(parts.next()?, 4, 4)?;
    let month = digits(parts.next()?, 2, 2)?;
    let day = digits(parts.next()?, 2, 2)?;
    if parts.next().is_some() {
        return None;
    }
    NaiveDate::from_ymd_opt(
        i32::try_from(year).ok()?,
        u32::try_from(month).ok()?,
        u32::try_from(day).ok()?,
    )
}

/// `YYYY-MM-DD` to a whole-day serial.
pub fn parse_iso_date(text: &str) -> Option<f64> {
    date_to_serial(date_part(text)?)
}

/// `YYYY-MM-DDTHH:MM[:SS[.f{1,6}]]`; a space may replace the `T`.
pub fn parse_iso_datetime(text: &str) -> Option<f64> {
    let (date_text, time_text) = text.split_once(['T', ' '])?;
    let days = date_to_serial(date_part(date_text)?)?;
    let micros = clock_micros(time_text)?;
    Some(days + micros as f64 / MICROS_PER_DAY as f64)
}

/// `HH:MM[:SS[.f{1,6}]]` as a fraction of a day.
pub fn parse_clock_time(text: &str) -> Option<f64> {
    Some(clock_micros(text)? as f64 / MICROS_PER_DAY as f64)
}

/// ISO 8601 duration `[-]PnD` / `[-]PTnH[nM][nS]` as a fraction of a day. A day counts as 24
/// hours. Year and month fields are rejected because their length depends on the calendar.
pub fn parse_iso_duration(text: &str) -> Option<f64> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let body = body.strip_prefix('P')?;
    let (date_text, time_text) = match body.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (body, None),
    };

    let mut total: i64 = 0;
    let mut any_field = false;
    if !date_text.is_empty() {
        let days = date_text.strip_suffix('D')?;
        total += digits(days, 1, 6)? * MICROS_PER_DAY;
        any_field = true;
    }
    if let Some(time_text) = time_text {
        let mut rest = time_text;
        for (unit, scale) in [
            ('H', 3_600 * MICROS_PER_SECOND),
            ('M', 60 * MICROS_PER_SECOND),
        ] {
            if let Some(index) = rest.find(unit) {
                total += digits(&rest[..index], 1, 6)? * scale;
                rest = &rest[index + 1..];
                any_field = true;
            }
        }
        if let Some(seconds) = rest.strip_suffix('S') {
            let (sec, micros) = seconds_micros(seconds, (1, 6))?;
            total += sec * MICROS_PER_SECOND + micros;
            rest = "";
            any_field = true;
        }
        if !rest.is_empty() {
            return None;
        }
    }
    if !any_field {
        return None;
    }
    let total = if negative { -total } else { total };
    Some(total as f64 / MICROS_PER_DAY as f64)
}

/// Splits a serial into `(whole days, microseconds into the day)`, rounding to the nearest
/// microsecond and carrying a rounded-up day.
fn split_serial(serial: f64) -> Option<(f64, i64)> {
    if !serial.is_finite() || serial.abs() > 3.0e9 {
        return None;
    }
    let days = serial.floor();
    let mut micros = ((serial - days) * MICROS_PER_DAY as f64).round() as i64;
    let mut days = days;
    if micros >= MICROS_PER_DAY {
        days += 1.0;
        micros -= MICROS_PER_DAY;
    }
    Some((days, micros))
}

/// Year must be printable as four digits.
fn iso_date_text(date: NaiveDate) -> Option<String> {
    if !(0..=9999).contains(&date.year()) {
        return None;
    }
    Some(format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month(),
        date.day()
    ))
}

/// `HH:MM:SS` with a fraction of up to six digits, trailing zeros removed, only when nonzero.
fn iso_time_text(micros: i64) -> String {
    let secs = micros / MICROS_PER_SECOND;
    let frac = micros % MICROS_PER_SECOND;
    let mut text = format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    );
    if frac > 0 {
        let frac_text = format!("{frac:06}");
        text.push('.');
        text.push_str(frac_text.trim_end_matches('0'));
    }
    text
}

/// `YYYY-MM-DD` for a serial.
pub fn format_iso_date(serial: f64) -> Option<String> {
    iso_date_text(serial_to_date(serial)?)
}

/// `YYYY-MM-DDTHH:MM:SS[.ffffff]` for a serial, rounded to the microsecond.
pub fn format_iso_datetime(serial: f64) -> Option<String> {
    let (days, micros) = split_serial(serial)?;
    let date = iso_date_text(serial_to_date(days)?)?;
    Some(format!("{date}T{}", iso_time_text(micros)))
}

/// `DD-MMM-YY` in English (`26-Nov-26`), the grid form of a date.
pub fn format_short_date(serial: f64) -> Option<String> {
    let date = serial_to_date(serial)?;
    if !(0..=9999).contains(&date.year()) {
        return None;
    }
    let month = MONTHS.get(date.month0() as usize)?;
    Some(format!(
        "{:02}-{month}-{:02}",
        date.day(),
        date.year() % 100
    ))
}

/// `HH:MM:SS` for a fraction of a day, rounded to the second. Hours may exceed 23; a
/// negative value gets a leading `-`.
pub fn format_clock_time(value: f64) -> String {
    let total = (value.abs() * MICROS_PER_DAY as f64).round() as i64;
    let secs = (total + MICROS_PER_SECOND / 2) / MICROS_PER_SECOND;
    let sign = if value < 0.0 && secs > 0 { "-" } else { "" };
    format!(
        "{sign}{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

/// ISO 8601 duration text (`PT12H30M00S`) for a fraction of a day.
pub fn format_iso_duration(value: f64) -> String {
    let total = (value.abs() * MICROS_PER_DAY as f64).round() as i64;
    let sign = if value < 0.0 && total > 0 { "-" } else { "" };
    let hours = total / (3_600 * MICROS_PER_SECOND);
    let minutes = (total / (60 * MICROS_PER_SECOND)) % 60;
    let secs = total % (60 * MICROS_PER_SECOND);
    let whole = secs / MICROS_PER_SECOND;
    let frac = secs % MICROS_PER_SECOND;
    let mut seconds = format!("{whole:02}");
    if frac > 0 {
        let frac_text = format!("{frac:06}");
        seconds.push('.');
        seconds.push_str(frac_text.trim_end_matches('0'));
    }
    format!("{sign}PT{hours}H{minutes:02}M{seconds}S")
}
