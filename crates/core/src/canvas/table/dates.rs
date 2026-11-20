//! Date and time formats: a serial day number read through a format's tokens.

use chrono::{Datelike, Days, NaiveDate};

use super::format::Token;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const DAY_SECONDS: i64 = 86_400;
const MAX_FRACTION: usize = 3;
/// Excel's last day, 9999-12-31.
const MAX_SERIAL: f64 = 2_958_466.0;
const MAX_YEAR: i32 = 9999;

/// The day a serial names.
fn day(serial: i64, date1904: bool) -> Option<NaiveDate> {
    let (start, days) = match (date1904, serial) {
        (true, n) => (NaiveDate::from_ymd_opt(1904, 1, 1)?, n),
        (false, 1..=59) => (NaiveDate::from_ymd_opt(1899, 12, 31)?, serial),
        (false, 61..) => (NaiveDate::from_ymd_opt(1899, 12, 30)?, serial),
        _ => return None,
    };
    start
        .checked_add_days(Days::new(u64::try_from(days).ok()?))
        .filter(|day| day.year() <= MAX_YEAR)
}

/// Which way each `m` run reads: minutes right after hours or right before
/// seconds, else the month.
fn minutes(tokens: &[Token]) -> Vec<bool> {
    let timed = |t: &Token| matches!(t, Token::Date(..) | Token::Elapsed(..));
    let letter = |t: &Token| match t {
        Token::Date(c, _) | Token::Elapsed(c, _) => Some(*c),
        _ => None,
    };
    tokens
        .iter()
        .enumerate()
        .map(|(i, t)| {
            if !matches!(t, Token::Date('m', n) if *n <= 2) {
                return false;
            }
            let before = tokens[..i].iter().rev().find(|t| timed(t)).and_then(letter);
            let after = tokens[i + 1..].iter().find(|t| timed(t)).and_then(letter);
            before == Some('h') || after == Some('s')
        })
        .collect()
}

/// How many digits of a second the format shows: zeros right after a point that follows seconds.
fn fraction(tokens: &[Token]) -> (Option<usize>, usize) {
    for (i, t) in tokens.iter().enumerate() {
        let seconds = matches!(t, Token::Date('s', _) | Token::Elapsed('s', _));
        if seconds && tokens.get(i + 1) == Some(&Token::Point) {
            let zeros = tokens[i + 2..]
                .iter()
                .take_while(|t| **t == Token::Digit('0'))
                .count();
            if zeros > 0 {
                return (Some(i + 1), zeros.min(MAX_FRACTION));
            }
        }
    }
    (None, 0)
}

fn pad(n: i64, width: usize) -> String {
    format!("{n:0width$}")
}

/// What a serial reads as through a date or time format; `None` when Excel would
/// show hashes or the day cannot be named.
pub(super) fn shown(serial: f64, tokens: &[Token], date1904: bool) -> Option<String> {
    if !(0.0..MAX_SERIAL).contains(&serial) {
        return None;
    }

    let (point, places) = fraction(tokens);
    let scale = 10i64.pow(u32::try_from(places).ok()?);
    let ticks = (serial * (DAY_SECONDS * scale) as f64).round() as i64;
    let seconds = ticks / scale;
    let (days, of_day) = (seconds / DAY_SECONDS, seconds % DAY_SECONDS);
    let (hour, minute, second) = (of_day / 3600, of_day / 60 % 60, of_day % 60);
    let twelve = tokens.iter().any(|t| matches!(t, Token::AmPm(..)));
    let as_minutes = minutes(tokens);
    let dated = tokens.iter().zip(&as_minutes).any(|(t, m)| {
        matches!(t, Token::Date('y' | 'd', _)) || (matches!(t, Token::Date('m', _)) && !m)
    });
    let date = if dated {
        Some(day(days, date1904)?)
    } else {
        None
    };

    let mut out = String::new();
    let mut skip = 0;
    for (i, token) in tokens.iter().enumerate() {
        if skip > 0 {
            skip -= 1;
            continue;
        }

        match token {
            Token::Date('y', n) => {
                let year = i64::from(date?.year());
                out.push_str(&if *n <= 2 {
                    pad(year % 100, 2)
                } else {
                    pad(year, 4)
                });
            }
            Token::Date('m', n) if !as_minutes[i] => {
                let month = date?.month0() as usize;
                match n {
                    1 => out.push_str(&(month + 1).to_string()),
                    2 => out.push_str(&pad(month as i64 + 1, 2)),
                    3 => out.push_str(&MONTHS[month][..3]),
                    5 => out.push_str(&MONTHS[month][..1]),
                    _ => out.push_str(MONTHS[month]),
                }
            }
            Token::Date('d', n) => {
                let date = date?;
                let weekday = date.weekday().num_days_from_monday() as usize;
                match n {
                    1 => out.push_str(&date.day().to_string()),
                    2 => out.push_str(&pad(i64::from(date.day()), 2)),
                    3 => out.push_str(&WEEKDAYS[weekday][..3]),
                    _ => out.push_str(WEEKDAYS[weekday]),
                }
            }
            Token::Date('h', n) => {
                let hour = if twelve { (hour + 11) % 12 + 1 } else { hour };
                out.push_str(&pad(hour, (*n).min(2)));
            }
            Token::Date('m', n) => out.push_str(&pad(minute, (*n).min(2))),
            Token::Date('s', n) => out.push_str(&pad(second, (*n).min(2))),
            Token::Date(_, _) => {}
            Token::Elapsed(c, n) => {
                let total = match c {
                    'h' => seconds / 3600,
                    'm' => seconds / 60,
                    _ => seconds,
                };
                out.push_str(&pad(total, *n));
            }
            Token::AmPm(am, pm) => out.push_str(if hour < 12 { am } else { pm }),
            Token::Point if point == Some(i) => {
                out.push('.');
                out.push_str(&pad(ticks % scale, places));
                skip = tokens[i + 1..]
                    .iter()
                    .take_while(|t| **t == Token::Digit('0'))
                    .count();
            }
            Token::Point => out.push('.'),
            Token::Comma => out.push(','),
            Token::Percent => out.push('%'),
            Token::Slash => out.push('/'),
            Token::Digit(c) => out.push(*c),
            Token::Lit(text) => out.push_str(text),
            Token::Exp(_) | Token::General | Token::Text => {}
        }
    }

    Some(out)
}
