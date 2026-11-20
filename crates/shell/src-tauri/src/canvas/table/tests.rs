use wis_core::canvas::table::{Cell, Outcome, Sheet};

use super::*;

fn text(s: &str) -> Cell {
    Cell::Text(s.to_owned())
}

fn sheets(outcome: Outcome) -> Vec<Sheet> {
    match outcome {
        Outcome::Opened { sheets, skipped } => {
            assert_eq!(skipped, 0);
            sheets
        }
        other => panic!("not opened: {other:?}"),
    }
}

#[test]
fn table_requests_are_told_apart_by_their_op() {
    assert!(is_table_request(
        r#"{"id":3,"op":"openTable","kind":"csv","data":""}"#
    ));
    assert!(!is_table_request(r#"{"id":3,"op":"openTables"}"#));
    assert!(!is_table_request(
        r#"{"id":3,"op":"save","doc":"openTable"}"#
    ));
}

#[test]
fn workbooks_must_be_zips_or_compound_files() {
    assert!(TableKind::Csv.fits(b"a,b"));
    assert!(TableKind::Xlsx.fits(b"PK\x03\x04rest"));
    assert!(TableKind::Xlsx.fits(OLE));
    assert!(!TableKind::Xls.fits(b"<html>"));
    for kind in TableKind::ALL {
        assert_eq!(TableKind::from_arg(kind.arg()), Some(kind));
    }
}

#[test]
fn separated_text_reads_without_a_workbook_reader() {
    let read = sheets(read::table(TableKind::Csv, b"a,b\n1,2\n", false));
    assert_eq!(read[0].rows[1], vec![Cell::Number(1.0), Cell::Number(2.0)]);
}

#[cfg(target_os = "macos")]
mod workbooks {
    use std::io::Write;

    use super::*;

    const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="&quot;$&quot;#,##0.00"/></numFmts><cellXfs count="5"><xf numFmtId="0"/><xf numFmtId="10" applyNumberFormat="1"/><xf numFmtId="14" applyNumberFormat="1"/><xf numFmtId="164" applyNumberFormat="1"/><xf numFmtId="46" applyNumberFormat="1"/></cellXfs></styleSheet>"#;

    /// An .xlsx of `sheets` (name, state, the cells of `sheetData`), with
    /// shared `strings` and the styles above.
    fn workbook(sheets: &[(&str, &str, String)], strings: &[&str], date1904: bool) -> Vec<u8> {
        const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let listed: String = sheets
            .iter()
            .enumerate()
            .map(|(i, (name, state, _))| {
                format!(
                    r#"<sheet name="{name}" sheetId="{}" state="{state}" r:id="rId{}"/>"#,
                    i + 1,
                    i + 1
                )
            })
            .collect();
        let rels: String = sheets
            .iter()
            .enumerate()
            .map(|(i, _)| {
                format!(r#"<Relationship Id="rId{}" Type="{REL}/worksheet" Target="worksheets/sheet{}.xml"/>"#, i + 1, i + 1)
            })
            .collect();
        let shared: String = strings
            .iter()
            .map(|s| format!("<si><t>{s}</t></si>"))
            .collect();
        let mut parts = vec![
            (
                "[Content_Types].xml".to_owned(),
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#.to_owned(),
            ),
            (
                "_rels/.rels".to_owned(),
                format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{REL}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
            ),
            (
                "xl/workbook.xml".to_owned(),
                format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{REL}"><workbookPr date1904="{}"/><sheets>{listed}</sheets></workbook>"#, u8::from(date1904)),
            ),
            (
                "xl/_rels/workbook.xml.rels".to_owned(),
                format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{rels}<Relationship Id="rS" Type="{REL}/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rT" Type="{REL}/styles" Target="styles.xml"/></Relationships>"#),
            ),
            ("xl/sharedStrings.xml".to_owned(), format!(r#"<sst xmlns="{MAIN}">{shared}</sst>"#)),
            ("xl/styles.xml".to_owned(), STYLES.to_owned()),
        ];
        for (i, (_, _, cells)) in sheets.iter().enumerate() {
            parts.push((
                format!("xl/worksheets/sheet{}.xml", i + 1),
                format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{cells}</sheetData></worksheet>"#),
            ));
        }
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in parts {
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(body.as_bytes()).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn a_workbook_reads_as_excel_shows_it() {
        let data = concat!(
            r#"<row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row>"#,
            r#"<row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2" s="1"><v>0.915</v></c><c r="C2" s="2"><v>45000</v></c><c r="D2" s="3"><v>1234.5</v></c><c r="E2" s="4"><v>1.5</v></c></row>"#,
            r#"<row r="3"><c r="A3" t="b"><v>1</v></c><c r="B3" t="e"><v>#DIV/0!</v></c><c r="C3"><v>12</v></c><c r="D3" t="str"><v>inline</v></c><c r="E3" t="inlineStr"><is><t>rich</t></is></c><c r="F3" s="2"/></row>"#,
        );
        let notes = r#"<row r="5"><c r="C5" t="s"><v>3</v></c></row>"#;
        let file = workbook(
            &[
                ("Data", "visible", data.to_owned()),
                ("Lookup", "hidden", notes.to_owned()),
                ("Notes", "visible", notes.to_owned()),
            ],
            &["Name", "Score", "Ada", "see C5"],
            false,
        );
        let read = sheets(read::table(TableKind::Xlsx, &file, false));
        assert_eq!(read.len(), 2, "hidden sheets stay hidden");
        assert_eq!(read[0].name, "Data");
        assert_eq!(
            read[0].rows,
            vec![
                vec![text("Name"), text("Score")],
                vec![
                    text("Ada"),
                    Cell::Shown(0.915, "91.50%".into()),
                    Cell::Shown(45000.0, "2023-03-15".into()),
                    Cell::Shown(1234.5, "$1,234.50".into()),
                    Cell::Shown(1.5, "36:00:00".into()),
                ],
                vec![
                    text("TRUE"),
                    text("#DIV/0!"),
                    Cell::Number(12.0),
                    text("inline"),
                    text("rich")
                ],
            ]
        );
        assert_eq!(read[0].size, [3, 5], "a styled empty cell widens nothing");
        assert_eq!(
            (read[1].name.as_str(), read[1].at, read[1].size),
            ("Notes", [4, 2], [1, 1])
        );
    }

    #[test]
    fn a_1904_workbook_counts_its_days_from_1904() {
        let cells = r#"<row r="1"><c r="A1" s="2"><v>0</v></c></row>"#.to_owned();
        let file = workbook(&[("S", "visible", cells)], &[], true);
        let read = sheets(read::table(TableKind::Xlsx, &file, false));
        assert_eq!(read[0].rows[0], vec![Cell::Shown(0.0, "1904-01-01".into())]);
    }

    #[test]
    fn a_long_sheet_keeps_its_first_rows_and_counts_the_rest() {
        let cells: String = (1..=MAX_ROWS + 5)
            .map(|r| format!(r#"<row r="{r}"><c r="A{r}"><v>{r}</v></c></row>"#))
            .collect();
        let file = workbook(&[("Long", "visible", cells)], &[], false);
        let read = sheets(read::table(TableKind::Xlsx, &file, false));
        assert_eq!(read[0].rows.len(), MAX_ROWS);
        assert_eq!(read[0].size, [MAX_ROWS as u32 + 5, 1]);
        assert_eq!(
            read[0].rows[MAX_ROWS - 1],
            vec![Cell::Number(MAX_ROWS as f64)]
        );
    }

    #[test]
    fn broken_and_blank_workbooks_say_so() {
        let mut ole = OLE.to_vec();
        ole.resize(4096, 0);
        assert_eq!(
            read::table(TableKind::Xls, &ole, false),
            Outcome::Unreadable
        );
        assert_eq!(
            read::table(TableKind::Xlsx, b"PK\x03\x04broken", false),
            Outcome::Unreadable
        );
        assert_eq!(
            read::table(TableKind::Ods, b"PK\x03\x04broken", false),
            Outcome::Unreadable
        );
        let blank = workbook(&[("Empty", "visible", String::new())], &[], false);
        assert_eq!(read::table(TableKind::Xlsx, &blank, false), Outcome::Empty);
    }

    use wis_core::canvas::table::MAX_ROWS;

    /// Reads every spreadsheet in `WIS_TABLES_LIVE` (a folder) and prints what came of each.
    #[test]
    fn spreadsheets_in_a_folder_open() {
        let Some(folder) = std::env::var_os("WIS_TABLES_LIVE") else {
            return;
        };
        let mut entries: Vec<_> = std::fs::read_dir(folder).unwrap().flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            let kind = match ext.as_str() {
                "xlsx" | "xlsm" => TableKind::Xlsx,
                "tsv" | "txt" => TableKind::Csv,
                other => match TableKind::from_arg(other) {
                    Some(kind) => kind,
                    None => continue,
                },
            };
            let bytes = std::fs::read(&path).unwrap();
            let read = std::panic::catch_unwind(|| checked(read::table(kind, &bytes, false)));
            let said = match read {
                Ok(Outcome::Opened { sheets, skipped }) => format!(
                    "{} sheets (+{skipped}): {}",
                    sheets.len(),
                    sheets
                        .iter()
                        .map(|s| format!(
                            "{}x{} of {:?}",
                            s.rows.len(),
                            s.rows.iter().map(Vec::len).max().unwrap_or(0),
                            s.size
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                Ok(other) => format!("{other:?}"),
                Err(_) => "panicked".to_owned(),
            };
            println!("{}: {said}", entry.file_name().to_string_lossy());
        }
    }
}
