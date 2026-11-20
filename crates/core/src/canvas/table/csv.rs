//! Comma, semicolon, tab or bar separated text as a one-sheet table.

use super::{fit, number, tidy_text, Cell, Outcome, Sheet, MAX_CELL_CHARS, MAX_COLUMNS, MAX_ROWS};

/// In the order a tie goes.
const SEPARATORS: [char; 4] = ['\t', ';', '|', ','];
/// Lines looked at to find the separator.
const SNIFFED: usize = 20;
const MAX_DIGITS: usize = 15;
/// What a field keeps of its text before tidying cuts it to a cell's.
const MAX_FIELD_CHARS: usize = 4 * MAX_CELL_CHARS;
/// Windows-1252 at 0x80..=0x9F, where it differs from Latin-1.
const CP1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}',
    '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
];

/// The table in `bytes`; `partial` when the page sent only the file's start.
pub fn read(bytes: &[u8], partial: bool) -> Outcome {
    let Some(text) = decode(bytes, partial) else {
        return Outcome::Unreadable;
    };
    let (separator, body) = separator(&text);
    let mut records = Records::new(body, separator);
    let mut rows = Vec::new();
    let (mut total, mut filled, mut widest) = (0usize, 0usize, 0usize);
    let mut take = |record: Record| {
        total += 1;
        widest = widest.max(record.count);
        if record.filled {
            filled = total;
        }
        if rows.len() < MAX_ROWS {
            rows.push(row(&record.fields));
        }
    };

    let mut held = None;
    while let Some(record) = records.next_record() {
        if let Some(before) = held.replace(record) {
            take(before);
        }
    }

    if let Some(last) = held.filter(|_| !partial) {
        take(last);
    }

    rows.truncate(filled);
    let total = filled;
    let sheet = Sheet {
        name: String::new(),
        at: [0, 0],
        size: [
            u32::try_from(total).unwrap_or(u32::MAX),
            u32::try_from(widest).unwrap_or(u32::MAX),
        ],
        rows,
    };

    fit(vec![sheet], 0)
}

/// A record's fields as cells, without the empty ones at its end.
fn row(fields: &[String]) -> Vec<Cell> {
    let mut cells: Vec<Cell> = fields.iter().take(MAX_COLUMNS).map(|f| cell(f)).collect();
    while cells.last() == Some(&Cell::Empty) {
        cells.pop();
    }
    cells
}

fn cell(field: &str) -> Cell {
    if field.is_empty() {
        return Cell::Empty;
    }
    let trimmed = field.trim_matches(' ');
    let body = trimmed.strip_prefix('-').unwrap_or(trimmed);
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let numeric = digits(int)
        && (frac.is_empty() || digits(frac))
        && !body.ends_with('.')
        && int.len() + frac.len() <= MAX_DIGITS
        && !(int.len() > 1 && int.starts_with('0'));
    match trimmed.parse::<f64>() {
        Ok(value) if numeric => number(value, Some(trimmed.to_owned())),
        _ => Cell::Text(tidy_text(field)),
    }
}

/// The file's text: by its byte order mark, else UTF-8, else Windows-1252.
/// `None` for a binary file.
fn decode(bytes: &[u8], partial: bool) -> Option<String> {
    let text = if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        utf8(rest, partial)?
    } else if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        utf16(rest, u16::from_le_bytes)
    } else if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        utf16(rest, u16::from_be_bytes)
    } else {
        utf8(bytes, partial).unwrap_or_else(|| {
            bytes
                .iter()
                .map(|&b| match b {
                    0x80..=0x9F => CP1252[usize::from(b - 0x80)],
                    b => char::from(b),
                })
                .collect()
        })
    };
    (!text.contains('\0')).then_some(text)
}

fn utf8(bytes: &[u8], partial: bool) -> Option<String> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text.to_owned()),
        Err(err) if partial && err.error_len().is_none() => {
            Some(String::from_utf8_lossy(&bytes[..err.valid_up_to()]).into_owned())
        }
        Err(_) => None,
    }
}

fn utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let units = bytes.chunks_exact(2).map(|pair| unit([pair[0], pair[1]]));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// The separator a `sep=` first line names, else the one that splits the most of the
/// first lines as the first, then the first line most; and the text after any `sep=` line.
fn separator(text: &str) -> (char, &str) {
    if let Some(rest) = text.strip_prefix("sep=") {
        let mut chars = rest.chars();
        if let (Some(sep), Some('\r' | '\n')) = (chars.next(), chars.next()) {
            let body = chars.as_str();
            return (sep, body.strip_prefix('\n').unwrap_or(body));
        }
    }

    let lines: Vec<&str> = text
        .split(['\r', '\n'])
        .filter(|l| !l.is_empty())
        .take(SNIFFED)
        .collect();
    let score = |sep: char| {
        let counts: Vec<usize> = lines.iter().map(|line| outside_quotes(line, sep)).collect();
        let first = counts.first().copied().unwrap_or(0);
        let even = counts.iter().filter(|&&n| n == first).count();
        if first == 0 {
            (0, 0)
        } else {
            (even, first)
        }
    };
    let best =
        SEPARATORS
            .into_iter()
            .map(|sep| (score(sep), sep))
            .fold(
                ((0, 0), ','),
                |best, next| if next.0 > best.0 { next } else { best },
            );

    (best.1, text)
}

/// How often `sep` splits a line outside quotes.
fn outside_quotes(line: &str, sep: char) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut quoted = false;
    let digit = |i: Option<usize>| {
        i.and_then(|i| chars.get(i))
            .is_some_and(char::is_ascii_digit)
    };
    (0..chars.len())
        .filter(|&i| {
            if chars[i] == '"' {
                quoted = !quoted;
            }
            let decimal = sep == ',' && digit(i.checked_sub(1)) && digit(Some(i + 1));
            chars[i] == sep && !quoted && !decimal
        })
        .count()
}

/// RFC 4180 records: quoted fields may hold separators, doubled quotes and line ends.
struct Records<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    separator: char,
}

impl<'a> Records<'a> {
    fn new(text: &'a str, separator: char) -> Self {
        Self {
            chars: text.chars().peekable(),
            separator,
        }
    }

    fn next_record(&mut self) -> Option<Record> {
        self.chars.peek()?;

        let mut record = Record::default();
        let mut field = Field::default();
        let mut quoted = false;
        while let Some(c) = self.chars.next() {
            match c {
                '"' if quoted && self.chars.peek() == Some(&'"') => {
                    self.chars.next();
                    field.push('"', &record);
                }
                '"' if quoted => quoted = false,
                '"' if field.fresh => {
                    quoted = true;
                    field.fresh = false;
                }
                c if quoted => field.push(c, &record),
                c if c == self.separator => record.close(std::mem::take(&mut field)),
                '\r' | '\n' => {
                    if c == '\r' && self.chars.peek() == Some(&'\n') {
                        self.chars.next();
                    }
                    break;
                }
                c => field.push(c, &record),
            }
        }

        record.close(field);
        if record.count == 1 && !record.filled {
            record = Record::default();
        }

        Some(record)
    }
}

/// A record's first [`MAX_COLUMNS`] fields.
#[derive(Default)]
struct Record {
    fields: Vec<String>,
    count: usize,
    filled: bool,
}

impl Record {
    fn close(&mut self, field: Field) {
        self.count += 1;
        self.filled |= field.chars > 0;
        if self.fields.len() < MAX_COLUMNS {
            self.fields.push(field.text);
        }
    }
}

struct Field {
    text: String,
    chars: usize,
    fresh: bool,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            text: String::new(),
            chars: 0,
            fresh: true,
        }
    }
}

impl Field {
    fn push(&mut self, c: char, record: &Record) {
        self.fresh = false;
        if self.chars < MAX_FIELD_CHARS && record.fields.len() < MAX_COLUMNS {
            self.text.push(c);
        }
        self.chars += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Sheet, MAX_COLUMNS, MAX_ROWS};
    use super::*;

    fn sheet(bytes: &[u8]) -> Sheet {
        match read(bytes, false) {
            Outcome::Opened { mut sheets, .. } => sheets.remove(0),
            other => panic!("not opened: {other:?}"),
        }
    }

    fn text(s: &str) -> Cell {
        Cell::Text(s.to_owned())
    }

    #[test]
    fn quoted_fields_keep_their_commas_quotes_and_lines() {
        let got = sheet(b"name,note\r\n\"Ada, L\",\"said \"\"hi\"\"\nthen left\"\r\nBen,\r\n");
        assert_eq!(
            got.rows,
            vec![
                vec![text("name"), text("note")],
                vec![text("Ada, L"), text("said \"hi\"\nthen left")],
                vec![text("Ben")],
            ]
        );
        assert_eq!(got.size, [3, 2]);
        assert_eq!(got.name, "");
    }

    #[test]
    fn the_separator_is_found() {
        assert_eq!(
            sheet(b"a;b;c\n1;2;3\n").rows[1],
            vec![Cell::Number(1.0), Cell::Number(2.0), Cell::Number(3.0)]
        );
        assert_eq!(
            sheet(b"a\tb\n1,5\t2\n").rows[1],
            vec![text("1,5"), Cell::Number(2.0)]
        );
        assert_eq!(sheet(b"a|b\nx|y\n").rows[1], vec![text("x"), text("y")]);
        assert_eq!(
            sheet(b"sep=;\na,b;c\n").rows,
            vec![vec![text("a,b"), text("c")]]
        );
        assert_eq!(
            sheet(b"just one column\nhere\n").rows[1],
            vec![text("here")]
        );
    }

    #[test]
    fn commas_win_ties_they_split_more_and_decimal_commas_do_not_count() {
        assert_eq!(
            sheet(b"Name,Address;Suite,City\n").rows[0],
            vec![text("Name"), text("Address;Suite"), text("City")]
        );
        assert_eq!(
            sheet(b"id,name,notes;x,date\n1,Ann\n2,Bob,hi\n").rows[0],
            vec![text("id"), text("name"), text("notes;x"), text("date")]
        );
    }

    #[test]
    fn old_mac_line_ends_find_the_separator_too() {
        assert_eq!(
            sheet(b"1,5;2,5\r3,5;4,5\r").rows,
            vec![
                vec![text("1,5"), text("2,5")],
                vec![text("3,5"), text("4,5")]
            ]
        );
    }

    #[test]
    fn a_line_of_countless_fields_keeps_the_first_and_counts_them_all() {
        let line = "x".to_owned() + &",".repeat(2_000_000) + "\n";
        let got = sheet(line.as_bytes());
        assert_eq!(got.size, [1, 2_000_001]);
        assert!(got.rows.is_empty() || got.rows[0].len() <= MAX_COLUMNS);
    }

    #[test]
    fn text_encodings_are_told_apart() {
        assert_eq!(
            sheet(b"\xEF\xBB\xBFcaf\xC3\xA9\n").rows[0],
            vec![text("café")]
        );
        assert_eq!(
            sheet(b"caf\xE9,\x80 5\n").rows[0],
            vec![text("café"), text("€ 5")]
        );
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("é,b\n".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(sheet(&utf16).rows[0], vec![text("é"), text("b")]);
        let utf16be: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("x\ty\n".encode_utf16().flat_map(u16::to_be_bytes))
            .collect();
        assert_eq!(sheet(&utf16be).rows[0], vec![text("x"), text("y")]);
        assert_eq!(read(b"PK\x03\x04\0\0binary", false), Outcome::Unreadable);
    }

    #[test]
    fn plain_numbers_become_numbers() {
        let row = sheet(b"12,12.50,007,-3.5, 4 ,\"1,234\",12345678901234567890,0.5,.5,1e5,+2\n")
            .rows
            .remove(0);
        assert_eq!(
            row,
            vec![
                Cell::Number(12.0),
                Cell::Shown(12.5, "12.50".into()),
                text("007"),
                Cell::Number(-3.5),
                Cell::Number(4.0),
                text("1,234"),
                text("12345678901234567890"),
                Cell::Number(0.5),
                text(".5"),
                text("1e5"),
                text("+2"),
            ]
        );
    }

    #[test]
    fn empty_cells_and_rows_keep_their_places() {
        let got = sheet(b"a,,c,,\n\n,,\nd\n\n\n");
        assert_eq!(
            got.rows,
            vec![
                vec![text("a"), Cell::Empty, text("c")],
                vec![],
                vec![],
                vec![text("d")]
            ]
        );
        assert_eq!(got.size, [4, 5]);
    }

    #[test]
    fn rows_and_columns_past_the_limits_are_counted_not_kept() {
        let long: String = (0..MAX_ROWS + 5).map(|i| format!("{i}\n")).collect();
        let got = sheet(long.as_bytes());
        assert_eq!(got.rows.len(), MAX_ROWS);
        assert_eq!(got.size[0] as usize, MAX_ROWS + 5);
        let wide = vec!["x"; 300].join(",");
        let got = sheet(wide.as_bytes());
        assert_eq!(got.rows[0].len(), MAX_COLUMNS);
        assert_eq!(got.size[1], 300);
    }

    #[test]
    fn a_partial_file_drops_its_cut_row_and_character() {
        let got = match read(b"a,b\nc,d\ne,caf\xC3", true) {
            Outcome::Opened { mut sheets, .. } => sheets.remove(0),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            got.rows,
            vec![vec![text("a"), text("b")], vec![text("c"), text("d")]]
        );
    }

    #[test]
    fn nothing_to_show_is_empty() {
        assert_eq!(read(b"", false), Outcome::Empty);
        assert_eq!(read(b"\n\n,,\n", false), Outcome::Empty);
    }
}
