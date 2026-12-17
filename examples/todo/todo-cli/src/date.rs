//! Dates for `--due`. A day is its midnight in UTC, as in `index.html`
//! (`JJJJ-MM-TTT00:00:00Z`); a `timestamp` is microseconds since 1970.

const MICROS_PER_DAY: i64 = 86_400_000_000;

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar
/// (H. Hinnant, `days_from_civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day since 1970-01-01 (H. Hinnant, `civil_from_days`).
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `JJJJ-MM-TT`, years 0001 to 9999, as midnight UTC.
pub fn parse_date(s: &str) -> Result<i64, String> {
    let bad = || format!("`{s}` ist kein Datum wie 2026-12-24");
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return Err(bad());
    }
    let num = |r: std::ops::Range<usize>| -> Result<i64, String> {
        let part = &s[r];
        if part.bytes().all(|c| c.is_ascii_digit()) {
            part.parse().map_err(|_| bad())
        } else {
            Err(bad())
        }
    };
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if y < 1 || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return Err(bad());
    }
    Ok(days_from_civil(y, m, d) * MICROS_PER_DAY)
}

/// The UTC date of a timestamp, `JJJJ-MM-TT`, with ` hh:mm` if it is not
/// midnight.
pub fn format_due(us: i64) -> String {
    let (y, m, d) = civil_from_days(us.div_euclid(MICROS_PER_DAY));
    let rest = us.rem_euclid(MICROS_PER_DAY) / 60_000_000;
    if rest == 0 {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rest / 60, rest % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_dates() {
        assert_eq!(parse_date("1970-01-01"), Ok(0));
        assert_eq!(parse_date("2026-12-24"), Ok(1_798_070_400_000_000));
        assert_eq!(parse_date("9999-12-31"), Ok(253_402_214_400_000_000));
        assert_eq!(
            parse_date("2024-02-29").map(format_due).unwrap(),
            "2024-02-29"
        );
        assert_eq!(format_due(-1), "1969-12-31 23:59");
        assert_eq!(
            format_due(1_798_070_400_000_000 + 90 * 60_000_000),
            "2026-12-24 01:30"
        );
    }

    #[test]
    fn invalid_dates() {
        for s in [
            "",
            "2026-1-24",
            "2026-12-32",
            "2026-13-01",
            "2026-00-10",
            "2023-02-29",
            "1900-02-29",
            "0000-01-01",
            "2026/12/24",
            "+026-12-24",
            "2026-12-2x",
            "24.12.2026",
        ] {
            assert!(parse_date(s).is_err(), "{s}");
        }
        assert!(parse_date("2000-02-29").is_ok());
    }

    /// Every day from 0001-01-01 to 9999-12-31 reads back as itself, one
    /// day after the other.
    #[test]
    fn every_day_round_trips() {
        let mut previous = None;
        for y in 1..=9999 {
            for m in 1..=12 {
                for d in 1..=days_in_month(y, m) {
                    let text = format!("{y:04}-{m:02}-{d:02}");
                    let us = parse_date(&text).unwrap();
                    assert_eq!(format_due(us), text);
                    if let Some(p) = previous {
                        assert_eq!(us - p, MICROS_PER_DAY, "{text}");
                    }
                    previous = Some(us);
                }
            }
        }
    }
}
