//! Excel number formats: how a cell's number reads, as Excel shows it.

use super::dates;

/// Excel's limit on a format code.
const MAX_CODE: usize = 255;
const MAX_PLACES: usize = 30;
/// The characters General fits a number in, as in a standard column.
const GENERAL_WIDTH: usize = 11;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Token {
    Lit(String),
    /// `0`, `#` or `?`.
    Digit(char),
    Point,
    Comma,
    Percent,
    /// Whether the exponent always shows its sign.
    Exp(bool),
    Slash,
    General,
    Text,
    /// `y`, `m`, `d`, `h` or `s`, and how many in a row.
    Date(char, usize),
    /// `[h]`, `[m]` or `[s]`: time counted past its day.
    Elapsed(char, usize),
    AmPm(String, String),
}

/// What `value` reads as under the format `code`; `None` leaves it to [`general`].
pub fn shown(value: f64, code: &str, date1904: bool) -> Option<String> {
    if !value.is_finite() || code.chars().count() > MAX_CODE {
        return None;
    }

    let mut sections = split(code);
    if sections.iter().any(|s| conditional(s)) {
        return None;
    }

    let texts = |s: &str| tokens(s).contains(&Token::Text);
    if (2..4).contains(&sections.len()) && sections.last().is_some_and(|s| texts(s)) {
        sections.pop();
    }

    let (section, value) = if value < 0.0 && sections.len() >= 2 {
        (sections[1], -value)
    } else if value == 0.0 && sections.len() >= 3 {
        (sections[2], 0.0)
    } else {
        (sections[0], value)
    };
    let tokens = tokens(section);
    if tokens
        .iter()
        .any(|t| matches!(t, Token::Date(..) | Token::Elapsed(..) | Token::AmPm(..)))
    {
        return dates::shown(value, &tokens, date1904);
    }

    number(value, &tokens)
}

/// A format's sections, split at semicolons outside quotes and brackets.
fn split(code: &str) -> Vec<&str> {
    let mut sections = Vec::new();
    let (mut start, mut quoted, mut bracket, mut escaped) = (0, false, false, false);
    for (i, c) in code.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' if !quoted => escaped = true,
            '"' => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted => bracket = false,
            ';' if !quoted && !bracket => {
                sections.push(&code[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    sections.push(&code[start..]);
    sections
}

fn conditional(section: &str) -> bool {
    section
        .match_indices('[')
        .any(|(i, _)| matches!(section[i + 1..].chars().next(), Some('<' | '>' | '=')))
}

fn starts_with_any_case(chars: &[char], word: &str) -> bool {
    chars.len() >= word.len()
        && chars
            .iter()
            .zip(word.chars())
            .all(|(a, b)| a.eq_ignore_ascii_case(&b))
}

pub(super) fn tokens(section: &str) -> Vec<Token> {
    let chars: Vec<char> = section.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let rest = &chars[i..];
        let (token, used) = match c {
            '"' => {
                let close = rest[1..]
                    .iter()
                    .position(|&c| c == '"')
                    .map_or(rest.len(), |p| p + 1);
                (Some(Token::Lit(rest[1..close].iter().collect())), close + 1)
            }
            '\\' => (rest.get(1).map(|c| Token::Lit(c.to_string())), 2),
            '_' => (Some(Token::Lit(" ".into())), 2),
            '*' => (None, 2),
            '[' => {
                let close = rest.iter().position(|&c| c == ']').unwrap_or(rest.len());
                (
                    bracket(&rest[1..close.max(1)].iter().collect::<String>()),
                    close + 1,
                )
            }
            '0' | '#' | '?' => (Some(Token::Digit(c)), 1),
            '.' => (Some(Token::Point), 1),
            ',' => (Some(Token::Comma), 1),
            '%' => (Some(Token::Percent), 1),
            'E' | 'e' if matches!(rest.get(1), Some('+' | '-')) => {
                (Some(Token::Exp(rest[1] == '+')), 2)
            }
            '/' => (Some(Token::Slash), 1),
            '@' => (Some(Token::Text), 1),
            _ if starts_with_any_case(rest, "general") => (Some(Token::General), 7),
            _ if starts_with_any_case(rest, "am/pm") => {
                let lower = c.is_ascii_lowercase();
                let pick = |s: &str| {
                    if lower {
                        s.to_lowercase()
                    } else {
                        s.to_owned()
                    }
                };
                (Some(Token::AmPm(pick("AM"), pick("PM"))), 5)
            }
            _ if starts_with_any_case(rest, "a/p") => {
                let (am, pm) = if c.is_ascii_lowercase() {
                    ("a", "p")
                } else {
                    ("A", "P")
                };
                (Some(Token::AmPm(am.into(), pm.into())), 3)
            }
            'y' | 'Y' | 'e' | 'E' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' => {
                let run = rest
                    .iter()
                    .take_while(|r| r.eq_ignore_ascii_case(&c))
                    .count();
                let letter = match c.to_ascii_lowercase() {
                    'e' => 'y',
                    other => other,
                };
                (Some(Token::Date(letter, run)), run)
            }
            other => (Some(Token::Lit(other.to_string())), 1),
        };
        out.extend(token);
        i += used;
    }

    out
}

/// A bracket's meaning: a currency symbol, an elapsed time, or nothing (a colour or a locale).
fn bracket(inner: &str) -> Option<Token> {
    if let Some(currency) = inner.strip_prefix('$') {
        let symbol = currency.split('-').next().unwrap_or("");
        return (!symbol.is_empty()).then(|| Token::Lit(symbol.to_owned()));
    }
    let first = inner.chars().next()?.to_ascii_lowercase();
    let same = inner.chars().all(|c| c.eq_ignore_ascii_case(&first));
    (same && matches!(first, 'h' | 'm' | 's')).then(|| Token::Elapsed(first, inner.chars().count()))
}

/// The digits of `x` rounded half away from zero to `places`, as Excel rounds
/// its 15 significant digits.
pub(super) fn decimal(x: f64, places: usize) -> (String, String) {
    let places = places.min(MAX_PLACES);
    let written = format!("{:.14e}", x.abs());
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let point = exponent.parse::<i64>().unwrap_or(0) + 1;
    let (int, rest) = match usize::try_from(point) {
        Err(_) | Ok(0) => {
            let lead = usize::try_from(-point).unwrap_or(0).min(MAX_PLACES + 1);
            ("0".to_owned(), format!("{}{digits}", "0".repeat(lead)))
        }
        Ok(n) if n >= digits.len() => (format!("{digits:0<n$}"), String::new()),
        Ok(n) => (digits[..n].to_owned(), digits[n..].to_owned()),
    };
    let up = rest.as_bytes().get(places).is_some_and(|&d| d >= b'5');
    let mut kept: Vec<u8> = int
        .bytes()
        .chain(rest.bytes().chain(std::iter::repeat(b'0')).take(places))
        .collect();
    if up {
        let carried = kept.iter_mut().rev().try_for_each(|d| {
            if *d == b'9' {
                *d = b'0';
                Ok(())
            } else {
                *d += 1;
                Err(())
            }
        });
        if carried.is_ok() {
            kept.insert(0, b'1');
        }
    }

    let split = kept.len() - places;
    let int = String::from_utf8_lossy(&kept[..split])
        .trim_start_matches('0')
        .to_owned();
    let frac = String::from_utf8_lossy(&kept[split..]).into_owned();

    (if int.is_empty() { "0".to_owned() } else { int }, frac)
}

/// A number as Excel's General format shows it in a standard column.
pub fn general(value: f64) -> String {
    if value == 0.0 || !value.is_finite() {
        return "0".to_owned();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let x = value.abs();
    let (int, _) = decimal(x, 0);
    if int.len() <= GENERAL_WIDTH {
        let (int, frac) = decimal(x, GENERAL_WIDTH.saturating_sub(int.len() + 1));
        let frac = frac.trim_end_matches('0');
        if int.len() <= GENERAL_WIDTH && (int != "0" || !frac.is_empty()) {
            let point = if frac.is_empty() { "" } else { "." };
            return format!("{sign}{int}{point}{frac}");
        }
    }
    format!("{sign}{}", scientific(x))
}

fn scientific(x: f64) -> String {
    let mut exponent = exponent_of(x);
    let (mut int, mut frac) = decimal(x / 10f64.powi(exponent), 5);
    if int.len() > 1 {
        exponent += 1;
        (int, frac) = decimal(x / 10f64.powi(exponent), 5);
    }
    let frac = frac.trim_end_matches('0');
    let point = if frac.is_empty() { "" } else { "." };
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{int}{point}{frac}E{sign}{:02}", exponent.unsigned_abs())
}

fn exponent_of(x: f64) -> i32 {
    format!("{x:e}")
        .split_once('e')
        .and_then(|(_, e)| e.parse().ok())
        .unwrap_or(0)
}

/// Where a number format's parts sit among its tokens.
struct Layout {
    int: Vec<usize>,
    frac: Vec<usize>,
    exp: Vec<usize>,
    point: Option<usize>,
    exp_at: Option<usize>,
    grouped: bool,
    /// Commas that divide by a thousand, by position.
    scaling: Vec<usize>,
}

fn layout(tokens: &[Token]) -> Layout {
    let exp_at = tokens.iter().position(|t| matches!(t, Token::Exp(_)));
    let end = exp_at.unwrap_or(tokens.len());
    let point = tokens[..end].iter().position(|t| *t == Token::Point);
    let digits = |from: usize, to: usize| -> Vec<usize> {
        (from..to)
            .filter(|&i| matches!(tokens[i], Token::Digit(_)))
            .collect()
    };

    let int = digits(0, point.unwrap_or(end));
    let frac = point.map_or_else(Vec::new, |p| digits(p + 1, end));
    let exp = exp_at.map_or_else(Vec::new, |e| digits(e + 1, tokens.len()));
    let last_digit = frac.last().or(int.last()).copied();
    let mut grouped = false;
    let mut scaling = Vec::new();
    for (i, token) in tokens[..end].iter().enumerate() {
        if *token != Token::Comma {
            continue;
        }

        let before = int.first().is_some_and(|&d| d < i);
        if before && int.last().is_some_and(|&d| d > i) {
            grouped = true;
        } else if last_digit.is_some_and(|d| d < i) {
            scaling.push(i);
        }
    }

    Layout {
        int,
        frac,
        exp,
        point,
        exp_at,
        grouped,
        scaling,
    }
}

fn group(digits: &str) -> String {
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn number(value: f64, tokens: &[Token]) -> Option<String> {
    if tokens.contains(&Token::Slash) {
        return None;
    }

    let negative = value < 0.0;
    let percents = tokens.iter().filter(|t| **t == Token::Percent).count();
    let mut x = value.abs() * 100f64.powi(i32::try_from(percents).ok()?);
    let layout = layout(tokens);
    x /= 1000f64.powi(i32::try_from(layout.scaling.len()).ok()?);
    let kind = |i: usize| match tokens[i] {
        Token::Digit(c) => c,
        _ => '#',
    };

    let mut exponent = 0i32;
    if layout.exp_at.is_some() && x != 0.0 {
        let n = i32::try_from(layout.int.len().max(1)).ok()?;
        let engineering = n > 1 && layout.int.iter().any(|&i| kind(i) == '#');
        exponent = if engineering {
            exponent_of(x).div_euclid(n) * n
        } else {
            exponent_of(x) - (n - 1)
        };

        let (int, _) = decimal(x / 10f64.powi(exponent), layout.frac.len());
        let digits = i32::try_from(int.len()).ok()?;
        if digits > n {
            exponent += if engineering { n } else { 1 };
        }

        x /= 10f64.powi(exponent);
    }

    let (int, frac) = decimal(x, layout.frac.len());
    let zeros = layout.int.iter().filter(|&&i| kind(i) == '0').count();
    let spaced = zeros + layout.int.iter().filter(|&&i| kind(i) == '?').count();
    let int = if int == "0" { String::new() } else { int };
    let interleaved = layout
        .int
        .windows(2)
        .any(|w| tokens[w[0] + 1..w[1]].iter().any(|t| *t != Token::Comma));
    let int_text = {
        let padded = format!("{int:0>zeros$}");
        let padded = if layout.grouped {
            group(&padded)
        } else {
            padded
        };
        format!("{padded:>spaced$}")
    };
    let mut frac_chars: Vec<char> = frac.chars().collect();
    let mut end = frac_chars.len();
    for (n, &i) in layout.frac.iter().enumerate().rev() {
        if n + 1 != end || frac_chars.get(n) != Some(&'0') {
            break;
        }

        match kind(i) {
            '#' => {
                frac_chars.remove(n);
            }
            '?' => frac_chars[n] = ' ',
            _ => break,
        }

        end -= 1;
    }

    let frac_text: String = frac_chars.into_iter().collect();

    let int_digits: Vec<char> = int.chars().collect();
    let mut out = String::new();
    if negative {
        out.push('-');
    }

    for (i, token) in tokens.iter().enumerate() {
        match token {
            Token::Digit(c) if interleaved && layout.int.contains(&i) => {
                let from_right = layout.int.len() - 1 - layout.int.iter().position(|&d| d == i)?;
                let first = layout.int.first() == Some(&i);
                let at = int_digits.len().checked_sub(from_right + 1);
                match at {
                    Some(at) if first => out.extend(&int_digits[..=at]),
                    Some(at) => out.push(int_digits[at]),
                    None if *c == '0' => out.push('0'),
                    None if *c == '?' => out.push(' '),
                    None => {}
                }
            }
            Token::Digit(_) if layout.int.first() == Some(&i) => out.push_str(&int_text),
            Token::Digit(_) if layout.frac.first() == Some(&i) => out.push_str(&frac_text),
            Token::Digit(_) if layout.exp.first() == Some(&i) => {
                let width = layout.exp.iter().filter(|&&d| kind(d) == '0').count();
                out.push_str(&format!("{:0>width$}", exponent.unsigned_abs()));
            }
            Token::Digit(_) => {}
            Token::Point => {
                if layout.int.is_empty() && layout.point == Some(i) {
                    out.push_str(&int);
                }
                out.push('.');
            }
            Token::Comma if layout.grouped || layout.scaling.contains(&i) => {}
            Token::Comma => out.push(','),
            Token::Percent => out.push('%'),
            Token::Exp(plus) => {
                out.push('E');
                if exponent < 0 {
                    out.push('-');
                } else if *plus {
                    out.push('+');
                }
            }
            Token::General | Token::Text => out.push_str(&general(x)),
            Token::Lit(text) => out.push_str(text),
            Token::Slash | Token::Date(..) | Token::Elapsed(..) | Token::AmPm(..) => {}
        }
    }

    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fmt(value: f64, code: &str) -> Option<String> {
        shown(value, code, false)
    }

    #[test]
    fn general_reads_like_a_standard_column() {
        for (value, want) in [
            (0.0, "0"),
            (12.0, "12"),
            (-3.5, "-3.5"),
            (0.1 + 0.2, "0.3"),
            (1.0 / 3.0, "0.333333333"),
            (123.456_789_012_345, "123.456789"),
            (0.000_01, "0.00001"),
            (12_345_678_901.0, "12345678901"),
            (123_456_789_012.0, "1.23457E+11"),
            (1e-20, "1E-20"),
            (-0.0, "0"),
        ] {
            assert_eq!(general(value), want, "{value}");
        }
    }

    #[test]
    fn numbers_round_half_away_as_excel_does() {
        assert_eq!(fmt(2.675, "0.00").as_deref(), Some("2.68"));
        assert_eq!(fmt(-1.005, "0.00").as_deref(), Some("-1.01"));
        assert_eq!(fmt(0.0, "0.00").as_deref(), Some("0.00"));
        assert_eq!(fmt(3.25, "0.0\" kg\"").as_deref(), Some("3.3 kg"));
        assert_eq!(fmt(0.5, "#.00").as_deref(), Some(".50"));
        assert_eq!(fmt(7.0, "0.##").as_deref(), Some("7."));
        assert_eq!(fmt(7.25, "0.0#").as_deref(), Some("7.25"));
        assert_eq!(fmt(7.2, "0.0#").as_deref(), Some("7.2"));
    }

    #[test]
    fn thousands_percent_and_scale() {
        assert_eq!(fmt(1_234_567.4, "#,##0").as_deref(), Some("1,234,567"));
        assert_eq!(fmt(-1234.5, "#,##0.00").as_deref(), Some("-1,234.50"));
        assert_eq!(fmt(999.0, "#,##0").as_deref(), Some("999"));
        assert_eq!(fmt(0.125, "0%").as_deref(), Some("13%"));
        assert_eq!(fmt(0.125, "0.00%").as_deref(), Some("12.50%"));
        assert_eq!(fmt(1_234_567.0, "0.0,,").as_deref(), Some("1.2"));
        assert_eq!(fmt(1_234_567.0, "#,##0,\"K\"").as_deref(), Some("1,235K"));
        assert_eq!(fmt(123.0, "00000").as_deref(), Some("00123"));
    }

    #[test]
    fn scientific_keeps_its_exponent_digits() {
        assert_eq!(fmt(12345.0, "0.00E+00").as_deref(), Some("1.23E+04"));
        assert_eq!(fmt(0.00012, "0.00E+00").as_deref(), Some("1.20E-04"));
        assert_eq!(fmt(12345.0, "0.0E-0").as_deref(), Some("1.2E4"));
        assert_eq!(fmt(12345.0, "##0.0E+0").as_deref(), Some("12.3E+3"));
        assert_eq!(fmt(0.0, "0.00E+00").as_deref(), Some("0.00E+00"));
    }

    #[test]
    fn currency_literals_and_sections() {
        assert_eq!(fmt(1234.5, "\"$\"#,##0.00").as_deref(), Some("$1,234.50"));
        assert_eq!(
            fmt(1234.5, "[$€-407] #,##0.00").as_deref(),
            Some("€ 1,234.50")
        );
        assert_eq!(
            fmt(1234.5, "#,##0.00 [$€-407]").as_deref(),
            Some("1,234.50 €")
        );
        assert_eq!(fmt(1234.5, "\\£#,##0").as_deref(), Some("£1,235"));
        assert_eq!(fmt(-1234.0, "#,##0;(#,##0)").as_deref(), Some("(1,234)"));
        assert_eq!(fmt(-2.0, "0.00;[Red]-0.00").as_deref(), Some("-2.00"));
        assert_eq!(fmt(0.0, "0;-0;\"zero\"").as_deref(), Some("zero"));
        assert_eq!(fmt(-5.0, "0;").as_deref(), Some(""));
        assert_eq!(fmt(1.0, "\"Yes\";\"Yes\";\"No\"").as_deref(), Some("Yes"));
        assert_eq!(fmt(0.0, "\"Yes\";\"Yes\";\"No\"").as_deref(), Some("No"));
        assert_eq!(
            fmt(
                1234.5,
                "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)"
            )
            .as_deref(),
            Some(" $1,234.50 ")
        );
        assert_eq!(
            fmt(
                -1234.5,
                "_($* #,##0.00_);_($* (#,##0.00);_($* \"-\"??_);_(@_)"
            )
            .as_deref(),
            Some(" $(1,234.50)")
        );
        assert_eq!(fmt(-4.0, "General;[Red]-General").as_deref(), Some("-4"));
        assert_eq!(fmt(5.5, "\"$\"General").as_deref(), Some("$5.5"));
    }

    #[test]
    fn literals_between_digits_take_their_place() {
        assert_eq!(
            fmt(5_551_234_567.0, "000-000-0000").as_deref(),
            Some("555-123-4567")
        );
        assert_eq!(
            fmt(5_551_234_567.0, "(###) ###-####").as_deref(),
            Some("(555) 123-4567")
        );
    }

    #[test]
    fn what_it_cannot_draw_is_left_to_general() {
        assert_eq!(fmt(1.5, "[<1]0.00;0"), None);
        assert_eq!(fmt(1.5, "# ?/?"), None);
        assert_eq!(fmt(f64::NAN, "0.00"), None);
        assert_eq!(fmt(1.0, &"0".repeat(300)), None);
    }

    #[test]
    fn a_text_section_never_takes_a_number() {
        assert_eq!(fmt(-5.0, "0.00;@").as_deref(), Some("-5.00"));
        assert_eq!(fmt(0.0, "0.00;-0.00;@").as_deref(), Some("0.00"));
        assert_eq!(fmt(-0.25, "h:mm;@"), None);
        assert_eq!(fmt(-2.0, "0;(0);\"zero\";@").as_deref(), Some("(2)"));
    }

    #[test]
    fn trailing_question_marks_pad_with_spaces() {
        assert_eq!(fmt(1.5, "0.0??").as_deref(), Some("1.5  "));
        assert_eq!(fmt(1.0, "0.???").as_deref(), Some("1.   "));
        assert_eq!(fmt(1.0, "0.#?").as_deref(), Some("1. "));
    }

    #[test]
    fn engineering_notation_carries_when_rounding() {
        assert_eq!(fmt(999_999.0, "##0.0E+0").as_deref(), Some("1.0E+6"));
    }

    #[test]
    fn dates_read_from_the_serial() {
        assert_eq!(fmt(45000.0, "yyyy-mm-dd").as_deref(), Some("2023-03-15"));
        assert_eq!(fmt(45000.0, "d mmm yyyy").as_deref(), Some("15 Mar 2023"));
        assert_eq!(
            fmt(45000.0, "dddd, mmmm d, yyyy").as_deref(),
            Some("Wednesday, March 15, 2023")
        );
        assert_eq!(fmt(45000.0, "mm-dd-yy").as_deref(), Some("03-15-23"));
        assert_eq!(fmt(45000.0, "mmmmm").as_deref(), Some("M"));
        assert_eq!(fmt(45000.0, "ddd").as_deref(), Some("Wed"));
        assert_eq!(
            fmt(45000.25, "m/d/yyyy h:mm").as_deref(),
            Some("3/15/2023 6:00")
        );
        assert_eq!(fmt(1.0, "yyyy-mm-dd").as_deref(), Some("1900-01-01"));
        assert_eq!(fmt(59.0, "yyyy-mm-dd").as_deref(), Some("1900-02-28"));
        assert_eq!(fmt(61.0, "yyyy-mm-dd").as_deref(), Some("1900-03-01"));
        assert_eq!(fmt(60.0, "yyyy-mm-dd"), None);
        assert_eq!(fmt(-1.0, "yyyy-mm-dd"), None);
        assert_eq!(
            shown(0.0, "yyyy-mm-dd", true).as_deref(),
            Some("1904-01-01")
        );
        assert_eq!(
            shown(45000.0, "yyyy-mm-dd", true).as_deref(),
            Some("2027-03-16")
        );
        assert_eq!(shown(2_958_000.0, "yyyy-mm-dd", true), None, "past 9999");
    }

    #[test]
    fn times_and_elapsed() {
        assert_eq!(fmt(45000.5, "h:mm AM/PM").as_deref(), Some("12:00 PM"));
        assert_eq!(fmt(0.25, "h:mm am/pm").as_deref(), Some("6:00 am"));
        assert_eq!(fmt(0.75, "h A/P").as_deref(), Some("6 P"));
        assert_eq!(fmt(0.75, "hh:mm:ss").as_deref(), Some("18:00:00"));
        assert_eq!(fmt(1.5, "[h]:mm").as_deref(), Some("36:00"));
        assert_eq!(fmt(0.0001, "mm:ss.0").as_deref(), Some("00:08.6"));
        assert_eq!(fmt(0.0001, "[s]").as_deref(), Some("9"));
        assert_eq!(fmt(0.999_999_9, "hh:mm:ss").as_deref(), Some("00:00:00"));
        assert_eq!(fmt(0.5, "yyyy-mm-dd hh:mm"), None);
        assert_eq!(
            fmt(0.999_999_9, "yyyy-mm-dd hh:mm:ss").as_deref(),
            Some("1900-01-01 00:00:00")
        );
        assert_eq!(
            fmt(1.999_999_9, "yyyy-mm-dd hh:mm:ss").as_deref(),
            Some("1900-01-02 00:00:00")
        );
    }
}
