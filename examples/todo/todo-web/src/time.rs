//! Timestamps in JSON: RFC 3339 in UTC, `JJJJ-MM-TTThh:mm:ss[.ffffff]Z`
//! (MVP concept, section 4.4). A `timestamp` is microseconds since 1970.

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

/// `2026-12-24T00:00:00Z`, with 1 to 6 fraction digits, years 0001 to
/// 9999. Only UTC (`Z`).
pub fn parse(s: &str) -> Result<i64, String> {
    let bad = || format!("`{s}` ist kein Zeitpunkt wie 2026-12-24T00:00:00Z");
    let b = s.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[b.len() - 1] != b'Z'
    {
        return Err(bad());
    }
    let num = |r: std::ops::Range<usize>| -> Result<i64, String> {
        let part = s.get(r).ok_or_else(bad)?;
        if !part.is_empty() && part.bytes().all(|c| c.is_ascii_digit()) {
            part.parse().map_err(|_| bad())
        } else {
            Err(bad())
        }
    };
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let micros = match &b[19..b.len() - 1] {
        [] => 0,
        [b'.', digits @ ..] if (1..=6).contains(&digits.len()) => {
            num(20..b.len() - 1)? * 10_i64.pow(6 - digits.len() as u32)
        }
        _ => return Err(bad()),
    };
    if y < 1
        || !(1..=12).contains(&mo)
        || d < 1
        || d > days_in_month(y, mo)
        || h > 23
        || mi > 59
        || sec > 59
    {
        return Err(bad());
    }
    Ok(
        days_from_civil(y, mo, d) * MICROS_PER_DAY
            + ((h * 60 + mi) * 60 + sec) * 1_000_000
            + micros,
    )
}

/// The RFC 3339 form in UTC; the fraction only if it is not zero.
pub fn format(us: i64) -> String {
    let (y, m, d) = civil_from_days(us.div_euclid(MICROS_PER_DAY));
    let rest = us.rem_euclid(MICROS_PER_DAY);
    let (secs, micros) = (rest / 1_000_000, rest % 1_000_000);
    let (h, mi, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if micros == 0 {
        format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
    } else {
        format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{micros:06}Z")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_times() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Ok(0));
        assert_eq!(parse("2026-12-24T00:00:00Z"), Ok(1_798_070_400_000_000));
        assert_eq!(parse("2026-12-24T00:00:00.5Z"), Ok(1_798_070_400_500_000));
        assert_eq!(parse("1969-12-31T23:59:59.999999Z"), Ok(-1));
        assert_eq!(format(-1), "1969-12-31T23:59:59.999999Z");
        assert_eq!(format(1_798_070_400_000_000), "2026-12-24T00:00:00Z");
        assert_eq!(format(1_798_070_400_000_010), "2026-12-24T00:00:00.000010Z");
        assert_eq!(parse("9999-12-31T23:59:59Z"), Ok(253_402_300_799_000_000));
    }

    #[test]
    fn invalid_times() {
        for s in [
            "",
            "2026-12-24",
            "2026-12-24T00:00:00",
            "2026-12-24T00:00:00+01:00",
            "2026-12-24 00:00:00Z",
            "2026-12-24T24:00:00Z",
            "2026-12-24T00:60:00Z",
            "2026-12-24T00:00:60Z",
            "2026-02-29T00:00:00Z",
            "0000-01-01T00:00:00Z",
            "2026-12-24T00:00:00.Z",
            "2026-12-24T00:00:00.1234567Z",
            "2026-12-24T00:00:00.12a4Z",
            "2026-12-24T00:00:00z",
            "+026-12-24T00:00:00Z",
            "2026-12-24T00:00:00ÄZ",
        ] {
            assert!(parse(s).is_err(), "{s}");
        }
    }

    /// Every day from 0001-01-01 to 9999-12-31, at a time with fraction,
    /// reads back as itself, one day after the other.
    #[test]
    fn every_day_round_trips() {
        let mut previous = None;
        for y in 1..=9999 {
            for m in 1..=12 {
                for d in 1..=days_in_month(y, m) {
                    let text = format!("{y:04}-{m:02}-{d:02}T13:07:42.000250Z");
                    let us = parse(&text).unwrap();
                    assert_eq!(format(us), text);
                    if let Some(p) = previous {
                        assert_eq!(us - p, MICROS_PER_DAY, "{text}");
                    }
                    previous = Some(us);
                }
            }
        }
    }
}
