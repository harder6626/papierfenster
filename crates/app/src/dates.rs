//! Kleine Helfer für Kalenderdaten im ISO-Format.

use std::time::{SystemTime, UNIX_EPOCH};

/// Jahr, Monat, Tag aus `2026-12-04` oder einem Zeitpunkt, der so beginnt.
pub fn parse(iso: &str) -> Option<(i64, u32, u32)> {
    let mut parts = iso.get(..10)?.splitn(3, '-');
    let (y, m, d) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    ((1..=12).contains(&m) && (1..=month_days(y, m)).contains(&d)).then_some((y, m, d))
}

pub fn iso(y: i64, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn month_days(y: i64, m: u32) -> u32 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// Tage seit 1970-01-01 (Algorithmus von Howard Hinnant).
pub fn to_days(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (i64::from(m) + if m > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(d) - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

/// Abstand der Ortszeit zu UTC in Sekunden.
fn offset(seconds: i64) -> i64 {
    // SAFETY: `tm` ist reiner Speicher, localtime_r füllt ihn vollständig aus.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&seconds, &raw mut tm);
        tm.tm_gmtoff
    }
}

fn format_seconds(seconds: i64) -> String {
    let (y, m, d) = from_days(seconds.div_euclid(86_400));
    let s = seconds.rem_euclid(86_400);
    format!("{}T{:02}:{:02}:{:02}", iso(y, m, d), s / 3600, s / 60 % 60, s % 60)
}

/// Zeitpunkt für den Server.
pub fn utc(seconds: i64) -> String {
    format_seconds(seconds) + "Z"
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn today() -> (i64, u32, u32) {
    let now = now();
    from_days((now + offset(now)).div_euclid(86_400))
}

/// Zeitpunkt in Sekunden seit 1970; ohne Zeitzone gilt UTC.
pub fn seconds(iso: &str) -> Option<i64> {
    let (y, m, d) = parse(iso)?;
    let part = |from: usize| iso.get(from..from + 2)?.parse::<i64>().ok();
    let time = part(11)? * 3600 + part(14)? * 60 + part(17).unwrap_or(0);
    let rest = iso.get(19..).unwrap_or("").trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let zone = match rest.as_bytes().first() {
        Some(sign @ (b'+' | b'-')) => {
            let digits: String = rest[1..].chars().filter(char::is_ascii_digit).collect();
            let value = digits.get(..2)?.parse::<i64>().ok()? * 3600
                + digits.get(2..4).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0) * 60;
            if *sign == b'+' { value } else { -value }
        }
        _ => 0,
    };
    Some(to_days(y, m, d) * 86_400 + time - zone)
}

/// Zeitpunkt des Servers in Ortszeit, ohne Zeitzone.
pub fn local(iso: &str) -> Option<String> {
    let seconds = seconds(iso)?;
    Some(format_seconds(seconds + offset(seconds)))
}

/// Wochentag, Montag = 0.
pub fn weekday(y: i64, m: u32, d: u32) -> u32 {
    (to_days(y, m, d) + 3).rem_euclid(7) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_round_trip() {
        for days in (-200_000..200_000).step_by(97) {
            let (y, m, d) = from_days(days);
            assert_eq!(to_days(y, m, d), days);
            assert_eq!(parse(&iso(y, m, d)), Some((y, m, d)));
        }
        assert_eq!(weekday(2027, 1, 1), 4);
        assert_eq!(parse("2026-02-30"), None);
    }

    #[test]
    fn time_zones() {
        assert_eq!(seconds("1970-01-01T01:00:00+01:00"), Some(0));
        assert_eq!(seconds("2027-01-01T16:08:44.912524Z"), seconds("2027-01-01T17:08:44+01:00"));
    }
}
