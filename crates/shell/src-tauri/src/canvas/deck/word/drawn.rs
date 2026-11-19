//! A header or footer as Wis draws it on the pages Quick Look writes none
//! for: its paragraphs and simple tables, with their text, alignment, size,
//! tab stops and page number fields.

use serde::Serialize;

use super::super::pptx::{unwrapped, Node};
use super::furniture::{code_of, kind_of};
use super::styles::{align_of, size_of, stops_of, Stop, Styles};

const MAX_ITEMS: usize = 256;
/// Characters of a part's text drawn.
const MAX_TEXT: usize = 2000;
/// Columns of a table drawn.
const MAX_COLUMNS: usize = 32;
/// Fields within fields followed; text deeper in never shows.
const MAX_NESTING: usize = 32;

#[derive(Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(super) enum Drawn {
    Para(Para),
    Table(Table),
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub(super) struct Para {
    /// `center`, `right` or `justify`; left when none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<&'static str>,
    /// Points of its text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    /// Whether it sits in a frame, over the paragraphs after it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub framed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<Stop>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bits: Vec<Bit>,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub(super) enum Bit {
    Text(String),
    /// A page number field: `page` or `pages`.
    Field {
        field: &'static str,
    },
    /// To the next stop, or to the `left`, `center` or `right` of the
    /// margins.
    Tab {
        tab: Option<&'static str>,
    },
}

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Table {
    /// Points of each column.
    pub widths: Vec<f64>,
    pub rows: Vec<Vec<Cell>>,
}

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Cell {
    /// Columns it spans.
    #[serde(skip_serializing_if = "is_one")]
    pub span: usize,
    pub paras: Vec<Para>,
}

fn is_one(n: &usize) -> bool {
    *n == 1
}

/// A header or footer part's paragraphs and tables, as Wis draws them.
pub(super) fn drawn(root: &Node, styles: &Styles) -> Vec<Drawn> {
    let mut drawer = Drawer {
        styles,
        items: 0,
        text: 0,
    };
    let mut out = Vec::new();
    if let Some(top) = root.kids.first() {
        drawer.blocks(&top.kids, &mut out);
    }
    out
}

struct Drawer<'a> {
    styles: &'a Styles,
    /// Items and characters drawn so far.
    items: usize,
    text: usize,
}

/// A paragraph's text as it is read, and the fields it is within.
#[derive(Default)]
struct Line {
    bits: Vec<Bit>,
    /// The size of its first run with text, if given.
    first: Option<Option<f64>>,
    fields: Vec<Level>,
    /// Fields begun past [`MAX_NESTING`].
    deep: usize,
    /// Fields the text is in the code of, or in a page number's result of,
    /// or too deep in.
    hidden: usize,
}

/// A complex field the text is within.
#[derive(Default)]
struct Level {
    code: String,
    /// Whether its code has ended and its result begun.
    separated: bool,
    /// Whether it is a page number.
    page: bool,
}

impl Line {
    fn shows(&self) -> bool {
        self.hidden == 0
    }

    fn has_text(&self) -> bool {
        !self.bits.is_empty()
    }

    fn begin(&mut self) {
        self.hidden += 1;
        if self.fields.len() == MAX_NESTING {
            self.deep += 1;
        } else {
            self.fields.push(Level::default());
        }
    }

    /// Ends a field's code, giving a page number to write when its result
    /// would show.
    fn separate(&mut self) -> Option<&'static str> {
        if self.deep > 0 {
            return None;
        }
        let shown = self.hidden == 1;
        let top = self.fields.last_mut().filter(|top| !top.separated)?;
        top.separated = true;
        match kind_of(&top.code) {
            Some(field) => {
                top.page = true;
                shown.then_some(field)
            }
            None => {
                self.hidden -= 1;
                None
            }
        }
    }

    /// Ends a field, giving a page number to write when it had no result.
    fn end(&mut self) -> Option<&'static str> {
        if self.deep > 0 {
            self.deep -= 1;
            self.hidden -= 1;
            return None;
        }
        let level = self.fields.pop()?;
        if !level.separated || level.page {
            self.hidden -= 1;
        }
        if level.separated || !self.shows() {
            return None;
        }
        kind_of(&level.code)
    }

    fn code(&mut self, text: &str) {
        if self.deep > 0 {
            return;
        }
        if let Some(top) = self.fields.last_mut().filter(|top| !top.separated) {
            code_of(&mut top.code, text);
        }
    }
}

impl Drawer<'_> {
    /// Whether one more item may be drawn, counting it.
    fn take(&mut self) -> bool {
        let room = self.items < MAX_ITEMS;
        self.items += usize::from(room);
        room
    }

    /// Adds a tab or page number that shows, within the part's items.
    fn mark(&mut self, bit: Bit, line: &mut Line) {
        if line.shows() && self.take() {
            line.bits.push(bit);
        }
    }

    fn blocks(&mut self, kids: &[Node], out: &mut Vec<Drawn>) {
        for kid in unwrapped(kids) {
            match kid.name.as_str() {
                "p" | "tbl" if !self.take() => return,
                "p" => out.push(Drawn::Para(self.para(kid))),
                "tbl" => out.push(Drawn::Table(self.table(kid))),
                "sdt" => {
                    if let Some(content) = kid.kid("sdtContent") {
                        self.blocks(&content.kids, out);
                    }
                }
                "customXml" => self.blocks(&kid.kids, out),
                _ => {}
            }
        }
    }

    fn para(&mut self, p: &Node) -> Para {
        let props = p.kid("pPr");
        let style = props
            .and_then(|p| p.kid("pStyle"))
            .and_then(|s| s.attr("val"));
        let frame = props.and_then(|p| p.kid("framePr"));
        let align = frame
            .and_then(|f| {
                Some(match f.attr("xAlign")? {
                    "center" => "center",
                    "right" | "outside" => "right",
                    _ => "left",
                })
            })
            .or_else(|| props.and_then(align_of))
            .or_else(|| self.styles.align(style));
        let base = self.styles.stops(style);
        let stops = match props.and_then(|p| p.kid("tabs")) {
            Some(tabs) => stops_of(tabs, &base),
            None => base,
        };
        let mut line = Line::default();
        self.visit(p, &mut line);

        let mark = || props.and_then(|p| p.kid("rPr")).and_then(size_of);
        let size = match line.first {
            Some(size) => size,
            None => mark(),
        };
        let tabbed = line.bits.contains(&Bit::Tab { tab: None });

        Para {
            align: align.filter(|a| *a != "left"),
            size: size.or_else(|| self.styles.size(style)),
            framed: frame.is_some(),
            stops: if tabbed { stops } else { Vec::new() },
            bits: line.bits,
        }
    }

    fn visit(&mut self, node: &Node, line: &mut Line) {
        for kid in unwrapped(&node.kids) {
            match kid.name.as_str() {
                "pPr" | "rPr" | "sdtPr" | "del" | "moveFrom" | "delText" | "drawing" | "pict"
                | "object" | "txbxContent" => {}
                "r" => {
                    let had = line.has_text();
                    self.visit(kid, line);
                    if !had && line.has_text() && line.first.is_none() {
                        line.first = Some(kid.kid("rPr").and_then(size_of));
                    }
                }
                "t" => self.text(&kid.text, line),
                "br" | "cr" => self.text("\n", line),
                "noBreakHyphen" => self.text("-", line),
                "tab" => self.mark(Bit::Tab { tab: None }, line),
                "ptab" => {
                    let tab = Some(match kid.attr("alignment") {
                        Some("center") => "center",
                        Some("right") => "right",
                        _ => "left",
                    });
                    self.mark(Bit::Tab { tab }, line);
                }
                "fldSimple" => match kid.attr("instr").and_then(kind_of) {
                    Some(field) => self.mark(Bit::Field { field }, line),
                    None => self.visit(kid, line),
                },
                "fldChar" => {
                    let field = match kid.attr("fldCharType") {
                        Some("begin") => {
                            line.begin();
                            None
                        }
                        Some("separate") => line.separate(),
                        Some("end") => line.end(),
                        _ => None,
                    };
                    if let Some(field) = field {
                        if self.take() {
                            line.bits.push(Bit::Field { field });
                        }
                    }
                }
                "instrText" => line.code(&kid.text),
                _ => self.visit(kid, line),
            }
        }
    }

    /// Adds text that shows, up to what a part may hold.
    fn text(&mut self, text: &str, line: &mut Line) {
        if !line.shows() || self.text >= MAX_TEXT {
            return;
        }

        let kept: String = text.chars().take(MAX_TEXT - self.text).collect();
        self.text += kept.chars().count();
        if kept.is_empty() {
            return;
        }

        match line.bits.last_mut() {
            Some(Bit::Text(before)) => before.push_str(&kept),
            _ => line.bits.push(Bit::Text(kept)),
        }
    }

    fn table(&mut self, tbl: &Node) -> Table {
        let widths = tbl
            .kid("tblGrid")
            .map(|grid| {
                grid.named("gridCol")
                    .into_iter()
                    .take(MAX_COLUMNS)
                    .map(|col| {
                        let twips = col.attr("w").and_then(|w| w.parse::<f64>().ok());
                        twips.unwrap_or(0.0).clamp(0.0, 31_680.0) / 20.0
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut rows = Vec::new();
        for row in unwrapped(&tbl.kids) {
            if row.name != "tr" {
                continue;
            }
            if !self.take() {
                break;
            }

            let mut cells = Vec::new();
            for tc in unwrapped(&row.kids)
                .into_iter()
                .filter(|kid| kid.name == "tc")
                .take(MAX_COLUMNS)
            {
                if !self.take() {
                    break;
                }

                let span = tc
                    .kid("tcPr")
                    .and_then(|p| p.kid("gridSpan"))
                    .and_then(|g| g.attr("val")?.parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, MAX_COLUMNS);
                let mut paras = Vec::new();
                self.cell(&tc.kids, &mut paras);
                cells.push(Cell { span, paras });
            }

            rows.push(cells);
        }

        Table { widths, rows }
    }

    /// A cell's paragraphs, those of tables within it in order.
    fn cell(&mut self, kids: &[Node], paras: &mut Vec<Para>) {
        for kid in unwrapped(kids) {
            match kid.name.as_str() {
                "p" if !self.take() => return,
                "p" => paras.push(self.para(kid)),
                "tbl" | "tr" | "tc" | "customXml" => self.cell(&kid.kids, paras),
                "sdt" => {
                    if let Some(content) = kid.kid("sdtContent") {
                        self.cell(&content.kids, paras);
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::pptx::tree;
    use super::*;

    const STYLES: &str = r#"<w:styles xmlns:w="w"><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults>
        <w:style w:type="paragraph" w:styleId="Footer"><w:pPr><w:tabs><w:tab w:val="center" w:pos="4513"/><w:tab w:val="right" w:pos="9026"/></w:tabs></w:pPr><w:rPr><w:sz w:val="18"/></w:rPr></w:style></w:styles>"#;

    fn draw(xml: &str) -> Vec<Drawn> {
        let styles = Styles::of(tree(STYLES).as_ref());
        let root = tree(&format!(
            r#"<w:ftr xmlns:w="w" xmlns:mc="mc">{xml}</w:ftr>"#
        ))
        .expect("a part");
        drawn(&root, &styles)
    }

    fn paras(drawn: Vec<Drawn>) -> Vec<Para> {
        drawn
            .into_iter()
            .map(|d| match d {
                Drawn::Para(p) => p,
                Drawn::Table(_) => panic!("a table"),
            })
            .collect()
    }

    fn field(code: &str, result: &str) -> String {
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{code}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{result}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#
        )
    }

    fn run(text: &str) -> String {
        format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
    }

    fn text(s: &str) -> Bit {
        Bit::Text(s.into())
    }

    const PAGE: Bit = Bit::Field { field: "page" };

    #[test]
    fn a_framed_page_number_is_drawn_where_its_frame_sits_in_the_footer_s_size() {
        let framed = format!(
            r#"<w:sdt><w:sdtPr><w:docPartObj><w:docPartGallery w:val="Page Numbers (Bottom of Page)"/></w:docPartObj></w:sdtPr><w:sdtContent><w:p><w:pPr><w:pStyle w:val="Footer"/><w:framePr w:wrap="none" w:xAlign="center" w:y="1"/></w:pPr>{}</w:p></w:sdtContent></w:sdt><w:p><w:pPr><w:pStyle w:val="Footer"/></w:pPr></w:p>"#,
            field(" PAGE ", &run("2"))
        );
        let read = paras(draw(&framed));
        assert_eq!(read.len(), 2);
        assert_eq!(
            (read[0].align, read[0].size, read[0].framed),
            (Some("center"), Some(9.0), true)
        );
        assert_eq!(read[0].bits, [PAGE], "Wis writes the number");
        assert_eq!((read[1].bits.len(), read[1].size), (0, Some(9.0)));
        assert!(
            read[1].stops.is_empty(),
            "stops only with a tab to use them"
        );
    }

    #[test]
    fn text_tabs_and_fields_come_in_order_with_their_own_size() {
        let line = format!(
            r#"<w:p><w:pPr><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:sz w:val="16"/></w:rPr><w:t xml:space="preserve">Page </w:t></w:r>{}<w:r><w:t xml:space="preserve"> of </w:t></w:r><w:fldSimple w:instr=" NUMPAGES "><w:r><w:t>9</w:t></w:r></w:fldSimple><w:r><w:tab/><w:t>Left</w:t><w:ptab w:alignment="right" w:relativeTo="margin"/><w:br/><w:t>end</w:t></w:r></w:p>"#,
            field("PAGE", &run("4"))
        );
        let read = paras(draw(&line));
        assert_eq!(
            read[0].bits,
            [
                text("Page "),
                PAGE,
                text(" of "),
                Bit::Field { field: "pages" },
                Bit::Tab { tab: None },
                text("Left"),
                Bit::Tab { tab: Some("right") },
                text("\nend")
            ]
        );
        assert_eq!((read[0].align, read[0].size), (Some("right"), Some(8.0)));
    }

    #[test]
    fn other_fields_show_what_word_wrote_and_a_number_never_written_is_still_drawn() {
        let inner = field("PAGE", &run("3"));
        let outer = field("IF 1 = 1 x", &format!("{}{inner}", run("p. ")));
        let unwritten = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>NUMPAGES</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
        let empty = field(" PAGE ", "");
        let date = r#"<w:fldSimple w:instr="DATE"><w:r><w:t>1 May</w:t></w:r></w:fldSimple>"#;
        let read = paras(draw(&format!("<w:p>{outer}{unwritten}{empty}{date}</w:p>")));
        assert_eq!(
            read[0].bits,
            [
                text("p. "),
                PAGE,
                Bit::Field { field: "pages" },
                PAGE,
                text("1 May")
            ]
        );
    }

    #[test]
    fn deleted_text_drawings_and_one_side_of_a_wrapper_are_left_out() {
        let xml = format!(
            r#"<w:p><w:del><w:r><w:delText>gone</w:delText></w:r></w:del><w:ins>{}</w:ins><w:r><w:drawing><w:txbxContent><w:p>{}</w:p></w:txbxContent></w:drawing></w:r><mc:AlternateContent><mc:Choice>{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent></w:p>"#,
            run("kept"),
            run("boxed"),
            run(" once"),
            run(" once")
        );
        assert_eq!(paras(draw(&xml))[0].bits, [text("kept once")]);
    }

    #[test]
    fn a_table_keeps_its_columns_spans_and_cells() {
        let xml = format!(
            r#"<w:tbl><w:tblGrid><w:gridCol w:w="2880"/><w:gridCol w:w="1440"/><w:gridCol w:w="-5"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:gridSpan w:val="2"/></w:tcPr><w:p>{}</w:p></w:tc><w:tc><w:p><w:pPr><w:pStyle w:val="Footer"/></w:pPr>{}</w:p></w:tc></w:tr></w:tbl>"#,
            run("Wide"),
            field("PAGE", "")
        );
        let read = draw(&xml);
        let Drawn::Table(table) = &read[0] else {
            panic!("a table")
        };
        assert_eq!(table.widths, [144.0, 72.0, 0.0]);
        assert_eq!(table.rows.len(), 1);
        let cells = &table.rows[0];
        assert_eq!((cells[0].span, cells[1].span), (2, 1));
        assert_eq!(cells[0].paras[0].bits, [text("Wide")]);
        assert_eq!(cells[1].paras[0].bits, [PAGE]);
        assert_eq!(
            serde_json::to_value(&cells[1]).unwrap(),
            serde_json::json!({ "paras": [{ "size": 9.0, "bits": [{ "field": "page" }] }] })
        );
    }

    #[test]
    fn a_part_draws_only_so_many_paragraphs_and_letters() {
        let many: String = (0..MAX_ITEMS + 5).map(|_| "<w:p/>").collect();
        assert_eq!(draw(&many).len(), MAX_ITEMS);
        let long = run(&"x".repeat(MAX_TEXT + 50));
        let read = paras(draw(&format!(
            "<w:p>{long}</w:p><w:p>{}</w:p>",
            run("more")
        )));
        assert_eq!(read[0].bits, [text(&"x".repeat(MAX_TEXT))]);
        assert!(read[1].bits.is_empty());
    }

    #[test]
    fn tabs_fields_rows_and_cells_all_count_against_what_a_part_may_draw() {
        let tabs: String = (0..10_000).map(|_| "<w:tab/>").collect();
        let read = paras(draw(&format!("<w:p><w:r>{tabs}</w:r></w:p><w:p/>")));
        assert_eq!(read[0].bits.len(), MAX_ITEMS - 1);
        assert_eq!(read.len(), 1, "nothing left for the next paragraph");
        let fields: String = (0..10_000)
            .map(|_| r#"<w:fldSimple w:instr="PAGE"/>"#)
            .collect();
        assert_eq!(
            paras(draw(&format!("<w:p>{fields}</w:p>")))[0].bits.len(),
            MAX_ITEMS - 1
        );
        let rows: String = (0..10_000).map(|_| "<w:tr><w:tc/><w:tc/></w:tr>").collect();
        let wrapped = format!("<w:customXml><w:tbl>{rows}</w:tbl></w:customXml>");
        let Drawn::Table(table) = &draw(&wrapped)[0] else {
            panic!("a table")
        };
        let items = 1 + table.rows.len() + table.rows.iter().map(Vec::len).sum::<usize>();
        assert_eq!(items, MAX_ITEMS);
    }

    #[test]
    fn text_deep_in_fields_never_shows_and_the_line_goes_on_after_them() {
        let depth = MAX_NESTING + 10;
        let begin = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>IF 1 = 1</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#;
        let end = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
        let xml = format!(
            "<w:p>{}{}{}{}{}</w:p>",
            begin.repeat(MAX_NESTING),
            begin.repeat(depth - MAX_NESTING),
            run("deep"),
            end.repeat(depth),
            run("after")
        );
        assert_eq!(paras(draw(&xml))[0].bits, [text("after")]);
        let shallow = format!(
            "<w:p>{}{}{}</w:p>",
            begin.repeat(3),
            run("shown"),
            end.repeat(3)
        );
        assert_eq!(paras(draw(&shallow))[0].bits, [text("shown")]);
    }

    #[test]
    fn a_paragraph_drawn_reads_as_json_the_page_script_takes() {
        let xml = format!(
            r#"<w:p><w:pPr><w:jc w:val="center"/></w:pPr>{}<w:r><w:tab/></w:r>{}</w:p>"#,
            run("Page "),
            field("PAGE", "")
        );
        assert_eq!(
            serde_json::to_value(draw(&xml)).unwrap(),
            serde_json::json!([{ "align": "center", "size": 12.0, "bits": ["Page ", { "tab": null }, { "field": "page" }] }])
        );
    }
}
