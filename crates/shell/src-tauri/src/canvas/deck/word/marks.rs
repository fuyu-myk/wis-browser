//! Where Word last began pages: the `lastRenderedPageBreak` marks Word
//! saves in a paragraph's runs, and the table rows they start.

use serde::Serialize;

use super::super::pptx::{unwrapped, Node};
use super::body::unseen;

/// Marks one paragraph keeps.
const MAX_IN_PARAGRAPH: usize = 16;
/// Rows of one table that may start a page.
const MAX_ROWS: usize = 64;
/// Letters after a mark kept to find it by.
const AFTER: usize = 16;

/// A place in a paragraph where Word began a page.
#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Mark {
    /// Letters of the paragraph before it, without spaces or zero-width
    /// characters.
    pub at: usize,
    /// The letters after it, as many as [`AFTER`].
    pub after: String,
    /// Which of Word's pages it began, counted through the body.
    pub page: usize,
    /// Whether a picture comes before it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lead: bool,
    /// Whether a picture comes right after it, before any letter.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub picture: bool,
    /// Pictures of the paragraph before it.
    #[serde(skip_serializing_if = "is_zero")]
    pub pictures: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A paragraph's marks.
pub(super) struct Paragraph {
    pub marks: Vec<Mark>,
    pub seen: usize,
    pub letters: usize,
}

/// A table row holding marks.
#[derive(Debug, PartialEq)]
pub(super) struct RowMark {
    pub row: usize,
    pub starts: bool,
}

/// A table's rows holding marks.
pub(super) struct Table {
    pub rows: Vec<RowMark>,
    pub seen: usize,
    pub count: usize,
}

pub(super) fn paragraph(p: &Node) -> Paragraph {
    let mut scan = Scan {
        context: true,
        ..Scan::default()
    };
    scan.visit(p);
    Paragraph {
        marks: scan.marks,
        seen: scan.seen,
        letters: scan.letters,
    }
}

/// The rows of a table holding marks, each one page Word began, those in
/// content controls too.
pub(super) fn table(tbl: &Node) -> Table {
    let mut rows = Vec::new();
    within(&tbl.kids, "tr", &mut rows);

    let mut kept = Vec::new();
    let mut seen = 0;
    for (row, tr) in rows.iter().enumerate() {
        let mut cells = Vec::new();
        within(&tr.kids, "tc", &mut cells);

        let mut marked = false;
        let mut starts = true;
        for cell in cells {
            let mut scan = Scan::default();
            scan.visit(cell);
            marked |= scan.seen + scan.nested > 0;
            starts &= scan.nested == 0 && scan.marks.iter().all(|m| m.at == 0 && !m.lead);
        }

        if marked {
            seen += 1;
            if kept.len() < MAX_ROWS {
                kept.push(RowMark { row, starts });
            }
        }
    }

    Table {
        rows: kept,
        seen,
        count: rows.len(),
    }
}

/// The `name` elements among `kids`, and among those of content controls
/// and custom XML wrapping them.
fn within<'a>(kids: &'a [Node], name: &str, out: &mut Vec<&'a Node>) {
    for kid in unwrapped(kids) {
        if kid.name == name {
            out.push(kid);
        } else if kid.name == "sdt" {
            if let Some(content) = kid.kid("sdtContent") {
                within(&content.kids, name, out);
            }
        } else if kid.name == "customXml" {
            within(&kid.kids, name, out);
        }
    }
}

#[derive(Default)]
struct Scan {
    letters: usize,
    pictures: usize,
    marks: Vec<Mark>,
    /// Marks met, kept or not.
    seen: usize,
    /// Marks in tables within.
    nested: usize,
    /// Whether to keep the letters after each mark, and the first mark
    /// still taking them.
    context: bool,
    open: usize,
    /// Paragraphs ended so far.
    ended: usize,
}

impl Scan {
    fn visit(&mut self, node: &Node) {
        for kid in unwrapped(&node.kids) {
            match kid.name.as_str() {
                "t" => self.letters(&kid.text),
                "lastRenderedPageBreak" => self.mark(),
                "drawing" | "pict" | "object" => {
                    self.pictures += 1;
                    for mark in self.marks.iter_mut().skip(self.open) {
                        mark.picture |= mark.after.is_empty();
                    }
                }
                "p" => {
                    self.visit(kid);
                    self.ended += 1;
                }
                "tbl" => {
                    self.nested += kid.all(&|n| n.name == "lastRenderedPageBreak").len();
                }
                "txbxContent" => {}
                _ => self.visit(kid),
            }
        }
    }

    fn mark(&mut self) {
        self.seen += 1;
        if self.marks.len() < MAX_IN_PARAGRAPH {
            self.marks.push(Mark {
                at: self.letters,
                after: String::new(),
                page: 0,
                lead: self.letters == 0 && (self.pictures > 0 || self.ended > 0),
                picture: false,
                pictures: self.pictures,
            });
        }
    }

    fn letters(&mut self, text: &str) {
        for c in text.chars().filter(|&c| !unseen(c)) {
            self.letters += 1;
            if !self.context {
                continue;
            }
            while self
                .marks
                .get(self.open)
                .is_some_and(|mark| mark.after.chars().count() >= AFTER)
            {
                self.open += 1;
            }
            for mark in self.marks.iter_mut().skip(self.open) {
                mark.after.push(c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::pptx::tree;
    use super::*;

    fn node(xml: &str) -> Node {
        let root = tree(&format!(r#"<w:x xmlns:w="w" xmlns:mc="mc">{xml}</w:x>"#)).expect("xml");
        root.kids.into_iter().next().expect("a root").kids.remove(0)
    }

    const MARK: &str = "<w:r><w:lastRenderedPageBreak/></w:r>";
    const PICTURE: &str = "<w:r><w:drawing/></w:r>";

    fn run(text: &str) -> String {
        format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
    }

    fn mark(at: usize, after: &str) -> Mark {
        Mark {
            at,
            after: after.into(),
            page: 0,
            lead: false,
            picture: false,
            pictures: 0,
        }
    }

    #[test]
    fn a_mark_is_found_by_the_letters_before_and_after_it() {
        let p = node(&format!(
            "<w:p>{}<w:r><w:t>first </w:t><w:lastRenderedPageBreak/><w:t>page two starts here and goes on</w:t></w:r></w:p>",
            run("A \u{200b}line on the ")
        ));
        let read = paragraph(&p);
        assert_eq!(read.marks, [mark(15, "pagetwostartsher")]);
        assert_eq!((read.seen, read.letters), (1, 41));
    }

    #[test]
    fn a_mark_before_any_text_starts_the_paragraph_s_page_and_boxes_are_left_out() {
        let p = node(&format!(
            "<w:p>{MARK}{}<w:r><w:drawing><w:txbxContent><w:p>{MARK}{}</w:p></w:txbxContent></w:drawing></w:r>{}</w:p>",
            run("Opening"),
            run("boxed"),
            run(" more")
        ));
        assert_eq!(paragraph(&p).marks, [mark(0, "Openingmore")]);
        assert!(paragraph(&node(&format!("<w:p>{}</w:p>", run("none"))))
            .marks
            .is_empty());
    }

    #[test]
    fn a_mark_after_a_picture_is_not_before_the_whole_paragraph() {
        let p = node(&format!("<w:p>{PICTURE}{MARK}{}</w:p>", run("caption")));
        let read = paragraph(&p);
        assert_eq!(
            (read.marks[0].at, read.marks[0].lead, read.marks[0].pictures),
            (0, true, 1)
        );
    }

    #[test]
    fn a_mark_right_before_a_picture_begins_the_page_at_the_picture() {
        let moved = node(&format!(
            r#"<w:p>{}<w:r><w:br/></w:r>{MARK}{PICTURE}</w:p>"#,
            run("Text before")
        ));
        let read = paragraph(&moved);
        assert_eq!(
            (read.marks[0].after.as_str(), read.marks[0].picture),
            ("", true)
        );
        let captioned = node(&format!(
            "<w:p>{}{MARK}{PICTURE}{}</w:p>",
            run("a"),
            run("caption")
        ));
        let read = paragraph(&captioned);
        assert_eq!(
            (read.marks[0].after.as_str(), read.marks[0].picture),
            ("caption", true)
        );
        let later = node(&format!("<w:p>{MARK}{}{PICTURE}</w:p>", run("text")));
        assert!(!paragraph(&later).marks[0].picture, "letters came first");
    }

    #[test]
    fn the_text_word_draws_from_a_compatibility_wrapper_counts() {
        let p = node(&format!(
            "<w:p><mc:AlternateContent><mc:Choice>{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>{MARK}{}</w:p>",
            run("one"),
            run("one"),
            run("two")
        ));
        assert_eq!(paragraph(&p).marks, [mark(3, "two")]);
    }

    #[test]
    fn a_paragraph_keeps_only_so_many_marks_but_counts_them_all() {
        let many = format!("{}{}", MARK.repeat(MAX_IN_PARAGRAPH + 5), run("x"));
        let read = paragraph(&node(&format!("<w:p>{many}</w:p>")));
        assert_eq!(
            (read.marks.len(), read.seen),
            (MAX_IN_PARAGRAPH, MAX_IN_PARAGRAPH + 5)
        );
        assert!(read.marks.iter().all(|m| m.after == "x"));
    }

    fn cell(inner: &str) -> String {
        format!("<w:tc><w:p>{inner}</w:p></w:tc>")
    }

    fn row(cells: &str) -> String {
        format!("<w:tr>{cells}</w:tr>")
    }

    fn rows(xml: &str) -> Vec<(usize, bool)> {
        table(&node(xml))
            .rows
            .iter()
            .map(|r| (r.row, r.starts))
            .collect()
    }

    #[test]
    fn a_row_starts_a_page_when_its_marks_come_before_its_cells_text() {
        let tbl = format!(
            "<w:tbl>{}{}{}{}</w:tbl>",
            row(&(cell(&run("one")) + &cell(&run("two")))),
            row(&(cell(&format!("{MARK}{}", run("three")))
                + &cell(&format!("{MARK}{}", run("four"))))),
            row(&cell(&format!("{}{MARK}{}", run("mid"), run("cell")))),
            row(&(cell(&run("five")) + &cell(&format!("{MARK}{}", run("six")))))
        );
        assert_eq!(rows(&tbl), [(1, true), (2, false), (3, true)]);
        assert_eq!(table(&node(&tbl)).count, 4);
    }

    #[test]
    fn rows_and_cells_in_content_controls_count_and_nested_tables_split_a_row() {
        let wrapped_rows = format!(
            "<w:tbl><w:sdt><w:sdtContent>{}{}</w:sdtContent></w:sdt><w:customXml>{}</w:customXml></w:tbl>",
            row(&cell(&run("a"))),
            row(&cell(&run("b"))),
            row(&format!(
                "<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>",
                cell(&format!("{MARK}{}", run("c")))
            ))
        );
        assert_eq!(rows(&wrapped_rows), [(2, true)]);
        assert_eq!(table(&node(&wrapped_rows)).count, 3);
        let nested = format!(
            "<w:tbl>{}</w:tbl>",
            row(&format!(
                "<w:tc><w:tbl>{}</w:tbl></w:tc>",
                row(&cell(&format!("{MARK}{}", run("inner"))))
            ))
        );
        assert_eq!(
            rows(&nested),
            [(0, false)],
            "a page begun within, not at the row"
        );
        let pictured = format!(
            "<w:tbl>{}</w:tbl>",
            row(&cell(&format!("{PICTURE}{MARK}{}", run("x"))))
        );
        assert_eq!(rows(&pictured), [(0, false)]);
        let emptied = format!(
            "<w:tbl>{}</w:tbl>",
            row(&format!("<w:tc><w:p/><w:p>{MARK}{}</w:p></w:tc>", run("y")))
        );
        assert_eq!(
            rows(&emptied),
            [(0, false)],
            "an empty paragraph stays behind"
        );
    }

    #[test]
    fn a_table_keeps_only_so_many_rows_but_counts_them_all() {
        let marked = row(&cell(&format!("{MARK}{}", run("r"))));
        let read = table(&node(&format!(
            "<w:tbl>{}</w:tbl>",
            marked.repeat(MAX_ROWS + 3)
        )));
        assert_eq!(
            (read.rows.len(), read.seen, read.count),
            (MAX_ROWS, MAX_ROWS + 3, MAX_ROWS + 3)
        );
    }
}
