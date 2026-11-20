use super::*;

fn text(s: &str) -> Cell {
    Cell::Text(s.to_owned())
}

fn sheet(name: &str, rows: Vec<Vec<Cell>>) -> Sheet {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    Sheet {
        name: name.to_owned(),
        at: [0, 0],
        size: [rows.len() as u32, columns as u32],
        rows,
    }
}

fn opened(outcome: Outcome) -> Vec<Sheet> {
    match outcome {
        Outcome::Opened { sheets, .. } => sheets,
        other => panic!("not opened: {other:?}"),
    }
}

#[test]
fn cells_are_stored_compactly() {
    let row = vec![
        Cell::Empty,
        Cell::Number(12.0),
        text("a"),
        Cell::Shown(12.5, "12.50".into()),
    ];
    let json = serde_json::to_string(&row).unwrap();
    assert_eq!(json, r#"[null,12.0,"a",[12.5,"12.50"]]"#);
    assert_eq!(serde_json::from_str::<Vec<Cell>>(&json).unwrap(), row);
    assert_eq!(cell_bytes(&text("a\"b")), 6);
    assert_eq!(cell_bytes(&Cell::Empty), 4);
}

#[test]
fn numbers_keep_how_they_read_only_when_javascript_would_differ() {
    assert_eq!(number(12.0, None), Cell::Number(12.0));
    assert_eq!(number(0.25, None), Cell::Number(0.25));
    assert_eq!(number(-0.0, None), Cell::Number(0.0));
    assert_eq!(
        number(1.0 / 3.0, None),
        Cell::Shown(1.0 / 3.0, "0.333333333".into())
    );
    assert_eq!(number(1e20, None), Cell::Shown(1e20, "1E+20".into()));
    assert_eq!(number(1e-7, None), Cell::Shown(1e-7, "0.0000001".into()));
    assert_eq!(number(12.0, Some("12".into())), Cell::Number(12.0));
    assert_eq!(
        number(0.5, Some("50%".into())),
        Cell::Shown(0.5, "50%".into())
    );
    assert_eq!(number(f64::INFINITY, None), Cell::Empty);
}

#[test]
fn text_is_tidied_and_capped() {
    assert_eq!(tidy_text("a\r\nb\rc\u{0}d\te"), "a\nb\ncd\te");
    let long = "x".repeat(MAX_CELL_CHARS + 50);
    let kept = tidy_text(&long);
    assert_eq!(kept.chars().count(), MAX_CELL_CHARS);
    assert!(kept.ends_with('…'));
}

#[test]
fn room_is_shared_without_starving_small_sheets() {
    assert_eq!(share(&[10, 1000, 50], 300), vec![10, 240, 50]);
    assert_eq!(share(&[10, 20], 300), vec![10, 20]);
    assert_eq!(share(&[500, 500], 300), vec![150, 150]);
    assert_eq!(share(&[], 300), Vec::<usize>::new());
}

#[test]
fn a_table_too_large_keeps_the_rows_that_fit() {
    let wide = |n: usize| {
        (0..n)
            .map(|i| vec![text(&format!("{i:0>200}"))])
            .collect::<Vec<_>>()
    };
    let big = sheet("Data", wide(20_000));
    let small = sheet("Notes", vec![vec![text("hello")]]);
    let sheets = opened(fit(vec![big, sheet("Blank", vec![]), small], 0));
    assert_eq!(sheets.len(), 2, "the empty sheet is left out");
    assert_eq!(sheets[1].rows, vec![vec![text("hello")]]);
    assert_eq!(
        sheets[0].size[0], 20_000,
        "the size still says what the file had"
    );
    assert!(sheets[0].rows.len() < 20_000);
    let total = serde_json::to_string(&sheets).unwrap().len();
    assert!(total <= MAX_TABLE_BYTES, "{total}");
    assert!(total > MAX_TABLE_BYTES * 9 / 10, "{total}");
}

#[test]
fn nothing_but_empty_sheets_is_empty() {
    assert_eq!(
        fit(
            vec![
                sheet("A", vec![]),
                sheet("B", vec![vec![], vec![Cell::Empty]])
            ],
            0
        ),
        Outcome::Empty
    );
}

#[test]
fn checked_tidies_and_bounds_what_the_reader_sent() {
    let mut odd = sheet(
        "  Bad\u{7}name ",
        vec![vec![text("a\u{1}b"), Cell::Shown(1.0, "x\u{0}".into())]],
    );
    odd.size = [0, 0];
    odd.at = [SHEET_ROWS + 5, 3];
    let sheets = opened(checked(Outcome::Opened {
        sheets: vec![odd],
        skipped: 0,
    }));
    assert_eq!(sheets[0].name, "Badname");
    assert_eq!(
        sheets[0].rows[0],
        vec![text("ab"), Cell::Shown(1.0, "x".into())]
    );
    assert_eq!(
        sheets[0].size,
        [1, 2],
        "a size smaller than what was kept grows"
    );
    assert_eq!(sheets[0].at, [0, 0], "a start outside a sheet is dropped");
}

#[test]
fn checked_refuses_what_a_reader_never_sends() {
    let many = (0..=MAX_SHEETS)
        .map(|i| sheet(&i.to_string(), vec![vec![text("a")]]))
        .collect();
    assert_eq!(
        checked(Outcome::Opened {
            sheets: many,
            skipped: 0
        }),
        Outcome::Unreadable
    );
    let long = sheet("A", vec![vec![]; MAX_ROWS + 1]);
    assert_eq!(
        checked(Outcome::Opened {
            sheets: vec![long],
            skipped: 0
        }),
        Outcome::Unreadable
    );
    let wide = sheet("A", vec![vec![text("a"); MAX_COLUMNS + 1]]);
    assert_eq!(
        checked(Outcome::Opened {
            sheets: vec![wide],
            skipped: 0
        }),
        Outcome::Unreadable
    );
    assert_eq!(
        checked(Outcome::Opened {
            sheets: vec![sheet("A", vec![])],
            skipped: 0
        }),
        Outcome::Empty
    );
    assert_eq!(checked(Outcome::Locked), Outcome::Locked);
}

#[test]
fn checked_keeps_an_empty_name_for_the_page_to_fill() {
    let sheets = opened(checked(Outcome::Opened {
        sheets: vec![sheet("", vec![vec![text("a")]])],
        skipped: 3,
    }));
    assert_eq!(sheets[0].name, "");
}

#[test]
fn fitted_tables_with_empty_rows_stay_within_the_limit() {
    let rows: Vec<Vec<Cell>> = (0..MAX_ROWS)
        .map(|i| {
            if i % 2 == 0 {
                vec![text(&"x".repeat(146))]
            } else {
                vec![]
            }
        })
        .collect();
    let sheets = opened(fit(vec![sheet("A", rows)], 0));
    let json = serde_json::to_string(&sheets).unwrap().len();
    assert!(json <= MAX_TABLE_BYTES, "{json}");
    let again = opened(checked(Outcome::Opened {
        sheets: sheets.clone(),
        skipped: 0,
    }));
    assert_eq!(again, sheets);
}

#[test]
fn checked_trims_a_table_too_large_to_the_rows_that_fit() {
    let heavy = sheet("A", vec![vec![text(&"y".repeat(900)); 200]; 10]);
    let sheets = opened(checked(Outcome::Opened {
        sheets: vec![heavy],
        skipped: 0,
    }));
    assert!(sheets[0].rows.len() < 10);
    assert_eq!(sheets[0].size, [10, 200]);
    assert!(serde_json::to_string(&sheets).unwrap().len() <= MAX_TABLE_BYTES);
}
