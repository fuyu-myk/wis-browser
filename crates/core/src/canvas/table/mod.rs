//! Spreadsheets opened as canvas tables: the cells a sheet keeps and the
//! limits that bound them. A confined reader fills them from the file; the
//! app checks what it sends before the page sees it.

pub mod csv;
mod dates;
pub mod format;
pub mod grid;

use serde::{Deserialize, Serialize};

pub const MAX_ROWS: usize = 20_000;
pub const MAX_COLUMNS: usize = 256;
pub const MAX_CELL_CHARS: usize = 1_000;
pub const MAX_SHEETS: usize = 32;
pub const MAX_SHEET_NAME: usize = 64;
/// What a table's cells may come to as JSON, shared between its sheets.
pub const MAX_TABLE_BYTES: usize = 1_500_000;
pub const SHEET_ROWS: u32 = 1_048_576;
pub const SHEET_COLUMNS: u32 = 16_384;

/// A cell as the page keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cell {
    Empty,
    Number(f64),
    Text(String),
    Shown(f64, String),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sheet {
    pub name: String,
    /// The row and column of its first cell, A1 being `[0, 0]`.
    pub at: [u32; 2],
    /// Its rows from the first, each without the empty cells at its end.
    pub rows: Vec<Vec<Cell>>,
    /// The rows and columns it has from its first, kept or not.
    pub size: [u32; 2],
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Outcome {
    Opened {
        sheets: Vec<Sheet>,
        /// Sheets left out past [`MAX_SHEETS`].
        skipped: usize,
    },
    Locked,
    Empty,
    Unreadable,
}

/// Text as a cell keeps it: line ends made plain, other controls gone, within [`MAX_CELL_CHARS`].
pub fn tidy_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len().min(MAX_CELL_CHARS * 4));
    let mut chars = text.chars().peekable();
    let mut kept = 0;
    while let Some(c) = chars.next() {
        let c = match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                '\n'
            }
            '\n' | '\t' => c,
            c if c.is_control() => continue,
            c => c,
        };
        if kept + 1 == MAX_CELL_CHARS && chars.peek().is_some() {
            out.push('…');
            break;
        }
        out.push(c);
        kept += 1;
    }
    out
}

pub fn number(value: f64, shown: Option<String>) -> Cell {
    if !value.is_finite() {
        return shown.map_or(Cell::Empty, |s| Cell::Text(tidy_text(&s)));
    }
    let value = if value == 0.0 { 0.0 } else { value };
    let shown = shown.map_or_else(|| format::general(value), |s| tidy_text(&s));
    if plain(value).is_some_and(|p| p == shown) {
        Cell::Number(value)
    } else {
        Cell::Shown(value, shown)
    }
}

/// How a number reads in JavaScript, when Rust writes it the same way.
fn plain(value: f64) -> Option<String> {
    let size = value.abs();
    (size == 0.0 || (1e-6..1e15).contains(&size)).then(|| format!("{value}"))
}

/// What a cell comes to as JSON.
pub fn cell_bytes(cell: &Cell) -> usize {
    serde_json::to_string(cell).map_or(0, |json| json.len())
}

/// A row as JSON with the comma after it.
fn row_bytes(row: &[Cell]) -> usize {
    row.iter().map(cell_bytes).sum::<usize>() + row.len().saturating_sub(1) + 3
}

/// A sheet as JSON without its rows.
fn frame_bytes(sheet: &Sheet) -> usize {
    let bare = Sheet {
        name: sheet.name.clone(),
        at: sheet.at,
        rows: Vec::new(),
        size: sheet.size,
    };
    serde_json::to_string(&bare).map_or(0, |json| json.len()) + 1
}

/// Room shared out so no sheet takes more than its part while another goes short.
pub fn share(sizes: &[usize], room: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| sizes[i]);
    let mut left = room;
    let mut out = vec![0; sizes.len()];
    for (k, &i) in order.iter().enumerate() {
        let take = sizes[i].min(left / (sizes.len() - k));
        out[i] = take;
        left -= take;
    }
    out
}

fn is_empty(sheet: &Sheet) -> bool {
    sheet
        .rows
        .iter()
        .all(|row| row.iter().all(|cell| *cell == Cell::Empty))
}

/// Sheets cut to the rows that fit [`MAX_TABLE_BYTES`] between them; empty ones left out.
pub fn fit(sheets: Vec<Sheet>, skipped: usize) -> Outcome {
    let mut sheets: Vec<Sheet> = sheets
        .into_iter()
        .filter(|sheet| !is_empty(sheet))
        .collect();
    if sheets.is_empty() {
        return Outcome::Empty;
    }

    let frames: usize = sheets.iter().map(frame_bytes).sum::<usize>() + 64;
    let sizes: Vec<Vec<usize>> = sheets
        .iter()
        .map(|sheet| sheet.rows.iter().map(|row| row_bytes(row)).collect())
        .collect();
    let totals: Vec<usize> = sizes.iter().map(|rows| rows.iter().sum()).collect();
    let parts = share(&totals, MAX_TABLE_BYTES.saturating_sub(frames));
    for ((sheet, rows), part) in sheets.iter_mut().zip(&sizes).zip(parts) {
        let mut used = 0;
        let kept = rows
            .iter()
            .take_while(|&&bytes| {
                used += bytes;
                used <= part
            })
            .count();
        sheet.rows.truncate(kept);
    }

    Outcome::Opened { sheets, skipped }
}

fn tidy_name(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .take(MAX_SHEET_NAME)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn tidy_cell(cell: Cell) -> Cell {
    match cell {
        Cell::Text(text) => Cell::Text(tidy_text(&text)),
        Cell::Shown(value, text) => Cell::Shown(value, tidy_text(&text)),
        Cell::Number(value) if !value.is_finite() => Cell::Empty,
        cell => cell,
    }
}

/// One sheet as the reader may send it, tidied; `None` when it breaks a limit.
fn checked_sheet(sheet: Sheet) -> Option<Sheet> {
    if sheet.rows.len() > MAX_ROWS || sheet.rows.iter().any(|row| row.len() > MAX_COLUMNS) {
        return None;
    }

    let inside = sheet.at[0] < SHEET_ROWS && sheet.at[1] < SHEET_COLUMNS;
    let rows: Vec<Vec<Cell>> = sheet
        .rows
        .into_iter()
        .map(|row| row.into_iter().map(tidy_cell).collect())
        .collect();
    let kept = [rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0)];
    let size = [0, 1].map(|i| {
        let bound = [SHEET_ROWS, SHEET_COLUMNS][i];
        sheet.size[i]
            .min(bound)
            .max(u32::try_from(kept[i]).unwrap_or(bound))
    });

    Some(Sheet {
        name: tidy_name(&sheet.name),
        at: if inside { sheet.at } else { [0, 0] },
        rows,
        size,
    })
}

/// What the reader sent, bounded and tidied again, and cut to
/// [`MAX_TABLE_BYTES`] as [`fit`] cuts.
pub fn checked(outcome: Outcome) -> Outcome {
    let Outcome::Opened { sheets, skipped } = outcome else {
        return outcome;
    };
    if sheets.len() > MAX_SHEETS {
        return Outcome::Unreadable;
    }
    let Some(sheets) = sheets
        .into_iter()
        .map(checked_sheet)
        .collect::<Option<Vec<_>>>()
    else {
        return Outcome::Unreadable;
    };
    fit(sheets, skipped.min(u16::MAX.into()))
}

#[cfg(test)]
mod tests;
