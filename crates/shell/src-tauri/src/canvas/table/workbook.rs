//! Workbooks read with calamine, in the confined table reader. Excel's own
//! files stream their cells, so a long sheet stops being kept at the row limit;
//! old Excel and OpenDocument files come as whole sheets.

use std::collections::HashMap;
use std::io::Cursor;

use calamine::{
    Data, DataRef, Ods, OdsError, Reader, SheetType, SheetVisible, Style, Xls, XlsError, Xlsb,
    XlsbError, Xlsx, XlsxError,
};
use wis_core::canvas::table::grid::{iso_text, Grid};
use wis_core::canvas::table::{fit, format, number, tidy_text, Cell, Outcome, MAX_SHEETS};

use super::{TableKind, OLE};

type Bytes<'a> = Cursor<&'a [u8]>;

const SHORT_DATE: (u32, &str) = (14, "yyyy-mm-dd");
const SHORT_DATE_TIME: (u32, &str) = (22, "yyyy-mm-dd h:mm");

pub fn read(kind: TableKind, bytes: &[u8]) -> Outcome {
    let file = || Cursor::new(bytes);
    if bytes.starts_with(OLE) {
        return match Xls::new(file()) {
            Ok(book) => {
                let date1904 = book.has_1904_epoch();
                whole(book, date1904)
            }
            Err(XlsError::Password) => Outcome::Locked,
            Err(_) => match Xlsx::new(file()) {
                Err(XlsxError::Password) => Outcome::Locked,
                _ => Outcome::Unreadable,
            },
        };
    }
    match kind {
        TableKind::Ods => match Ods::new(file()) {
            Ok(book) => whole(book, false),
            Err(OdsError::Password) => Outcome::Locked,
            Err(_) => Outcome::Unreadable,
        },
        TableKind::Xlsb => match Xlsb::new(file()) {
            Ok(book) => xlsb(book),
            Err(XlsbError::Password) => Outcome::Locked,
            Err(_) => Outcome::Unreadable,
        },
        _ => match Xlsx::new(file()) {
            Ok(book) => xlsx(book),
            Err(XlsxError::Password) => Outcome::Locked,
            Err(_) => Outcome::Unreadable,
        },
    }
}

/// The sheets a reader sees: visible worksheets, the first [`MAX_SHEETS`],
/// and how many more there were.
fn shown<'a, R: Reader<Bytes<'a>>>(book: &R) -> (Vec<String>, usize) {
    let names: Vec<String> = book
        .sheets_metadata()
        .iter()
        .filter(|s| s.typ == SheetType::WorkSheet && s.visible == SheetVisible::Visible)
        .map(|s| s.name.clone())
        .collect();
    let skipped = names.len().saturating_sub(MAX_SHEETS);
    (names.into_iter().take(MAX_SHEETS).collect(), skipped)
}

/// Sheets that failed to read count only when nothing else did.
fn finish(sheets: Vec<wis_core::canvas::table::Sheet>, skipped: usize, broken: bool) -> Outcome {
    match fit(sheets, skipped) {
        Outcome::Empty if broken => Outcome::Unreadable,
        outcome => outcome,
    }
}

fn xlsx(mut book: Xlsx<Bytes<'_>>) -> Outcome {
    let date1904 = book.has_1904_epoch();
    let (names, skipped) = shown(&book);
    let mut sheets = Vec::with_capacity(names.len());
    let mut broken = false;
    for name in names {
        let mut grid = Grid::default();
        match book.worksheet_cells_reader(&name) {
            Ok(mut cells) => {
                let mut codes: HashMap<usize, Option<String>> = HashMap::new();
                loop {
                    match cells.next_cell_with_style_id() {
                        Ok(Some((cell, style))) => {
                            let value = cell.get_value();
                            if *value == DataRef::Empty {
                                continue;
                            }

                            let (row, column) = cell.get_position();
                            let code = codes
                                .entry(style)
                                .or_insert_with(|| code_of(cells.styles().get(style)));
                            grid.put(row, column, || from_ref(value, code.as_deref(), date1904));
                        }
                        Ok(None) => break,
                        Err(_) => {
                            broken = true;
                            break;
                        }
                    }
                }
            }
            Err(_) => broken = true,
        }

        sheets.push(grid.sheet(&name));
    }

    finish(sheets, skipped, broken)
}

fn xlsb(mut book: Xlsb<Bytes<'_>>) -> Outcome {
    let date1904 = book.has_1904_epoch();
    let (names, skipped) = shown(&book);
    let mut sheets = Vec::with_capacity(names.len());
    let mut broken = false;
    for name in names {
        let mut grid = Grid::default();
        match book.worksheet_cells_reader(&name) {
            Ok(mut cells) => loop {
                match cells.next_cell() {
                    Ok(Some(cell)) => {
                        let value = cell.get_value();
                        if *value != DataRef::Empty {
                            let (row, column) = cell.get_position();
                            grid.put(row, column, || from_ref(value, None, date1904));
                        }
                    }
                    Ok(None) => break,
                    Err(_) => {
                        broken = true;
                        break;
                    }
                }
            },
            Err(_) => broken = true,
        }

        sheets.push(grid.sheet(&name));
    }

    finish(sheets, skipped, broken)
}

/// Old Excel and OpenDocument workbooks, read a whole sheet at a time.
fn whole<'a, R: Reader<Bytes<'a>>>(mut book: R, date1904: bool) -> Outcome {
    let (names, skipped) = shown(&book);
    let mut sheets = Vec::with_capacity(names.len());
    let mut broken = false;
    for name in names {
        let mut grid = Grid::default();
        match book.worksheet_range(&name) {
            Ok(range) => {
                let (top, left) = range.start().unwrap_or_default();
                for (row, column, value) in range.used_cells() {
                    let (Ok(row), Ok(column)) = (u32::try_from(row), u32::try_from(column)) else {
                        continue;
                    };
                    grid.put(top + row, left + column, || from_data(value, date1904));
                }
            }
            Err(_) => broken = true,
        }

        sheets.push(grid.sheet(&name));
    }

    finish(sheets, skipped, broken)
}

/// A style's number format, when it is more than General.
fn code_of(style: Option<&Style>) -> Option<String> {
    let format = style?.number_format.as_ref()?;
    match format.format_id {
        Some(id) if id == SHORT_DATE.0 => Some(SHORT_DATE.1.to_owned()),
        Some(id) if id == SHORT_DATE_TIME.0 => Some(SHORT_DATE_TIME.1.to_owned()),
        _ if format.format_code.eq_ignore_ascii_case("general") => None,
        _ => Some(format.format_code.clone()),
    }
}

fn text(value: &str) -> Cell {
    let text = tidy_text(value);
    if text.is_empty() {
        Cell::Empty
    } else {
        Cell::Text(text)
    }
}

fn numbered(value: f64, code: Option<&str>, date1904: bool) -> Cell {
    number(
        value,
        code.and_then(|code| format::shown(value, code, date1904)),
    )
}

/// A date or time with the format its cell gave, else the plainest that shows all of it.
fn dated(serial: f64, duration: bool, code: Option<&str>, date1904: bool) -> Cell {
    let plain = if duration {
        "[h]:mm:ss"
    } else if serial < 1.0 {
        "h:mm:ss"
    } else if serial.fract() == 0.0 {
        "yyyy-mm-dd"
    } else {
        "yyyy-mm-dd h:mm"
    };
    let shown = code
        .and_then(|code| format::shown(serial, code, date1904))
        .or_else(|| format::shown(serial, plain, date1904));
    number(serial, shown)
}

fn from_ref(value: &DataRef<'_>, code: Option<&str>, date1904: bool) -> Cell {
    match value {
        DataRef::Empty => Cell::Empty,
        DataRef::String(s) => text(s),
        DataRef::SharedString(s) => text(s),
        DataRef::Float(f) => numbered(*f, code, date1904),
        DataRef::Int(i) => numbered(*i as f64, code, date1904),
        DataRef::Bool(b) => Cell::Text(if *b { "TRUE" } else { "FALSE" }.to_owned()),
        DataRef::DateTime(at) => dated(at.as_f64(), at.is_duration(), code, date1904),
        DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => text(&iso_text(s)),
        DataRef::Error(err) => Cell::Text(err.to_string()),
    }
}

fn from_data(value: &Data, date1904: bool) -> Cell {
    match value {
        Data::Empty => Cell::Empty,
        Data::String(s) => text(s),
        Data::Float(f) => numbered(*f, None, date1904),
        Data::Int(i) => numbered(*i as f64, None, date1904),
        Data::Bool(b) => Cell::Text(if *b { "TRUE" } else { "FALSE" }.to_owned()),
        Data::DateTime(at) => dated(at.as_f64(), at.is_duration(), None, date1904),
        Data::DateTimeIso(s) | Data::DurationIso(s) => text(&iso_text(s)),
        Data::Error(err) => Cell::Text(err.to_string()),
    }
}
