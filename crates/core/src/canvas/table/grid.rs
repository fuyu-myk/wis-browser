//! A sheet built from cells read one at a time.

use super::{cell_bytes, Cell, Sheet, MAX_COLUMNS, MAX_ROWS, MAX_TABLE_BYTES};

/// What an empty row (`[],`) and a padding cell (`null,`) come to as JSON.
const EMPTY_ROW_BYTES: usize = 3;
const PADDING_BYTES: usize = 5;

const WINDOW: [u32; 2] = [MAX_ROWS as u32, MAX_COLUMNS as u32];

/// Cells as they are read, the first rows and columns kept.
#[derive(Default)]
pub struct Grid {
    cells: Vec<(u32, u32, Cell)>,
    first: Option<[u32; 2]>,
    last: [u32; 2],
    bytes: usize,
}

impl Grid {
    /// Takes the cell at a row and column of the sheet; `make` runs only when
    /// it is kept. Callers leave out empty cells.
    pub fn put(&mut self, row: u32, column: u32, make: impl FnOnce() -> Cell) {
        let at = [row, column];
        let first = self.first.get_or_insert(at);
        *first = [first[0].min(row), first[1].min(column)];
        self.last = [self.last[0].max(row), self.last[1].max(column)];
        let inside = (0..2).all(|i| at[i] - first[i] < WINDOW[i]);
        if inside && self.bytes <= MAX_TABLE_BYTES {
            let cell = make();
            self.bytes += cell_bytes(&cell) + 1;
            self.cells.push((row, column, cell));
        }
    }

    pub fn sheet(mut self, name: &str) -> Sheet {
        let first = self.first.unwrap_or_default();
        let size = match self.first {
            Some(first) => [0, 1].map(|i| self.last[i].saturating_sub(first[i]).saturating_add(1)),
            None => [0, 0],
        };
        self.cells.retain(|&(row, column, _)| {
            row - first[0] < WINDOW[0] && column - first[1] < WINDOW[1]
        });
        self.cells.sort_by_key(|&(row, column, _)| (row, column));

        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let mut bytes = 0;
        for (row, column, cell) in self.cells {
            let (r, c) = ((row - first[0]) as usize, (column - first[1]) as usize);
            let had = rows.get(r).map_or(0, Vec::len);
            let cost = (r + 1).saturating_sub(rows.len()) * EMPTY_ROW_BYTES
                + c.saturating_sub(had) * PADDING_BYTES
                + cell_bytes(&cell)
                + 1;
            if bytes + cost > MAX_TABLE_BYTES {
                rows.truncate(r);
                break;
            }

            bytes += cost;
            if rows.len() <= r {
                rows.resize_with(r + 1, Vec::new);
            }
            let row = &mut rows[r];
            if row.len() <= c {
                row.resize(c + 1, Cell::Empty);
            }
            row[c] = cell;
        }
        for row in &mut rows {
            while row.last() == Some(&Cell::Empty) {
                row.pop();
            }
        }

        Sheet {
            name: name.to_owned(),
            at: first,
            rows,
            size,
        }
    }
}

/// An OpenDocument date or time as it reads: `2023-03-15`, `2023-03-15 08:30:00`.
pub fn iso_text(text: &str) -> String {
    match text.split_once('T') {
        Some((day, "00:00:00")) => day.to_owned(),
        Some((day, time)) if day.len() == 10 => format!("{day} {time}"),
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{MAX_COLUMNS, MAX_ROWS};
    use super::*;

    fn text(s: &str) -> Cell {
        Cell::Text(s.to_owned())
    }

    #[test]
    fn cells_land_where_the_sheet_starts() {
        let mut grid = Grid::default();
        grid.put(2, 1, || text("b3"));
        grid.put(2, 3, || Cell::Number(1.0));
        grid.put(4, 2, || text("c5"));
        let sheet = grid.sheet("S");
        assert_eq!(sheet.at, [2, 1]);
        assert_eq!(sheet.size, [3, 3]);
        assert_eq!(
            sheet.rows,
            vec![
                vec![text("b3"), Cell::Empty, Cell::Number(1.0)],
                vec![],
                vec![Cell::Empty, text("c5")]
            ]
        );
    }

    #[test]
    fn a_start_found_late_still_places_every_cell() {
        let mut grid = Grid::default();
        grid.put(0, 3, || text("d1"));
        grid.put(1, 0, || text("a2"));
        let sheet = grid.sheet("S");
        assert_eq!(sheet.at, [0, 0]);
        assert_eq!(
            sheet.rows,
            vec![
                vec![Cell::Empty, Cell::Empty, Cell::Empty, text("d1")],
                vec![text("a2")]
            ]
        );
    }

    #[test]
    fn rows_and_columns_past_the_limits_count_but_are_never_made() {
        let mut grid = Grid::default();
        let mut made = 0;
        for row in 0..(MAX_ROWS as u32 + 10) {
            grid.put(row + 5, 7, || {
                made += 1;
                Cell::Number(1.0)
            });
        }
        grid.put(5, 7 + MAX_COLUMNS as u32 + 3, || {
            made += 1;
            text("far")
        });
        assert_eq!(made, MAX_ROWS);
        let sheet = grid.sheet("S");
        assert_eq!(sheet.rows.len(), MAX_ROWS);
        assert_eq!(sheet.size, [MAX_ROWS as u32 + 10, MAX_COLUMNS as u32 + 4]);
        assert_eq!(sheet.rows[0].len(), 1);
    }

    #[test]
    fn padding_between_far_cells_counts_against_the_limit() {
        let mut grid = Grid::default();
        for row in 0..MAX_ROWS as u32 {
            grid.put(row, 0, || Cell::Number(1.0));
            grid.put(row, 255, || Cell::Number(2.0));
        }
        let sheet = grid.sheet("S");
        let json = serde_json::to_string(&sheet.rows).unwrap().len();
        assert!(json <= super::super::MAX_TABLE_BYTES, "{json}");
        assert!(sheet.rows.len() < MAX_ROWS);
        assert_eq!(sheet.size, [MAX_ROWS as u32, 256]);
    }

    #[test]
    fn the_furthest_cells_do_not_overflow_the_size() {
        let mut grid = Grid::default();
        grid.put(0, 0, || text("a"));
        grid.put(u32::MAX, u32::MAX, || text("z"));
        assert_eq!(grid.sheet("S").size, [u32::MAX, u32::MAX]);
    }

    #[test]
    fn an_empty_grid_is_an_empty_sheet() {
        let sheet = Grid::default().sheet("Blank");
        assert_eq!(
            (sheet.rows.len(), sheet.size, sheet.name.as_str()),
            (0, [0, 0], "Blank")
        );
    }

    #[test]
    fn opendocument_dates_read_plainly() {
        assert_eq!(iso_text("2023-03-15T00:00:00"), "2023-03-15");
        assert_eq!(iso_text("2023-03-15T08:30:00"), "2023-03-15 08:30:00");
        assert_eq!(iso_text("2023-03-15"), "2023-03-15");
        assert_eq!(iso_text("PT36H00M00S"), "PT36H00M00S");
    }
}
