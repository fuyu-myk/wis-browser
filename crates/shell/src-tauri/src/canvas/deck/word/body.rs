//! A Word file's body as Quick Look writes it: its paragraphs and tables in
//! order, with what Quick Look drops from them, and its sections.

use std::collections::HashMap;
use std::ops::ControlFlow;

use serde::Serialize;

use super::super::pptx::{unwrapped, Node};

/// Letters of a block's text.
const KEY_LETTERS: usize = 24;
const MAX_BLOCKS: usize = 20_000;
/// Styles a paragraph's style may be based on, one on another.
const MAX_BASED_ON: usize = 16;
/// Twips a header or footer may sit from the page's edge: ten inches.
const MAX_EDGE: f64 = 14_400.0;
/// Bytes a relation id may take.
const MAX_ID: usize = 255;

/// A paragraph or table as Quick Look writes it, and what it drops.
#[derive(Debug, Default, PartialEq, Serialize)]
pub(super) struct Block {
    /// Its first letters, without spaces.
    pub text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub table: bool,
    /// Starts a page: Word's "page break before".
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub before: bool,
    /// A table's place across the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<&'static str>,
    /// Ends a section the next of which runs on, on the same page.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub runs_on: bool,
    pub section: usize,
    #[serde(skip)]
    ends_section: bool,
}

/// A section's own settings.
#[derive(Debug, Default, PartialEq)]
pub(super) struct SectionProps {
    /// Whether it starts on the page before it ends
    pub continuous: bool,
    pub title_page: bool,
    pub headers: Refs,
    pub footers: Refs,
    /// Points from the page's top to the header.
    pub header_at: Option<f64>,
    /// Points from the page's bottom to the footer.
    pub footer_at: Option<f64>,
    /// Points of its pages' top margin.
    pub top: Option<f64>,
    /// Points of its pages' bottom margin.
    pub bottom: Option<f64>,
}

/// A section's header or footer parts by kind, as relation ids.
#[derive(Debug, Default, Clone, PartialEq)]
pub(super) struct Refs {
    pub default: Option<String>,
    pub first: Option<String>,
    pub even: Option<String>,
}

/// Paragraph styles: what each is based on, and whether it starts a page.
#[derive(Debug, Default)]
pub(super) struct Styles {
    styles: HashMap<String, (Option<String>, Option<bool>)>,
    default: Option<String>,
}

impl Styles {
    /// The paragraph styles of a styles part, if the file has one.
    pub fn of(root: Option<&Node>) -> Self {
        let mut read = Self::default();
        let Some(list) = root.and_then(|root| root.first(&|n| n.name == "styles")) else {
            return read;
        };
        for style in list.named("style") {
            if style.attr("type") != Some("paragraph") {
                continue;
            }
            let Some(id) = style.attr("styleId") else {
                continue;
            };
            if style.attr("default").is_some_and(on) {
                read.default = Some(id.to_owned());
            }
            let based_on = style
                .kid("basedOn")
                .and_then(|b| b.attr("val"))
                .map(str::to_owned);
            let before = style
                .kid("pPr")
                .and_then(|p| p.kid("pageBreakBefore"))
                .map(flag);
            read.styles.insert(id.to_owned(), (based_on, before));
        }
        read
    }

    /// Whether a paragraph of `style` (else the default style) starts a page.
    fn breaks_before(&self, style: Option<&str>) -> bool {
        let mut at = style.or(self.default.as_deref());
        for _ in 0..MAX_BASED_ON {
            let Some((based_on, before)) = at.and_then(|id| self.styles.get(id)) else {
                return false;
            };
            if let Some(before) = before {
                return *before;
            }
            at = based_on.as_deref();
        }
        false
    }
}

/// Whether an on/off value is on.
fn on(value: &str) -> bool {
    !matches!(value, "0" | "false" | "off")
}

fn flag(node: &Node) -> bool {
    node.attr("val").is_none_or(on)
}

/// A body as read: its blocks in order and its sections' settings.
#[derive(Debug)]
pub(super) struct Body {
    pub blocks: Vec<Block>,
    pub sections: Vec<SectionProps>,
    /// Whether the blocks stop short of the body's end, at [`MAX_BLOCKS`].
    pub cut: bool,
}

/// The body's blocks in order, and its sections' settings, the last that
/// of the section the last block read is in; `None` when the part has no
/// body.
pub(super) fn body(root: &Node, styles: &Styles) -> Option<Body> {
    let body = root.first(&|n| n.name == "body")?;
    let mut blocks = Vec::new();
    let mut sections = Vec::new();
    let cut = walk(&body.kids, styles, &mut blocks, &mut sections).is_break();
    let last = if cut {
        section_end(&body.kids, &mut sections.len())
    } else {
        None
    };
    sections.push(
        last.or_else(|| body.kid("sectPr"))
            .map(section_props)
            .unwrap_or_default(),
    );
    for block in &mut blocks {
        block.runs_on = block.ends_section
            && sections
                .get(block.section + 1)
                .is_some_and(|next| next.continuous);
    }
    Some(Body {
        blocks,
        sections,
        cut,
    })
}

fn section_end<'a>(kids: &'a [Node], skip: &mut usize) -> Option<&'a Node> {
    for kid in unwrapped(kids) {
        let found = match kid.name.as_str() {
            "p" => match kid.kid("pPr").and_then(|p| p.kid("sectPr")) {
                Some(ends) if *skip == 0 => Some(ends),
                Some(_) => {
                    *skip -= 1;
                    None
                }
                None => None,
            },
            "sdt" => kid
                .kid("sdtContent")
                .and_then(|content| section_end(&content.kids, skip)),
            "customXml" => section_end(&kid.kids, skip),
            _ => None,
        };
        if found.is_some() {
            return found;
        }
    }
    None
}

fn walk(
    kids: &[Node],
    styles: &Styles,
    blocks: &mut Vec<Block>,
    sections: &mut Vec<SectionProps>,
) -> ControlFlow<()> {
    for kid in unwrapped(kids) {
        match kid.name.as_str() {
            "p" | "tbl" if blocks.len() == MAX_BLOCKS => return ControlFlow::Break(()),
            "p" => {
                let props = kid.kid("pPr");
                let direct = props.and_then(|p| p.kid("pageBreakBefore")).map(flag);
                let style = props
                    .and_then(|p| p.kid("pStyle"))
                    .and_then(|s| s.attr("val"));
                let ends = props.and_then(|p| p.kid("sectPr"));
                blocks.push(Block {
                    text: key(kid),
                    before: direct.unwrap_or_else(|| styles.breaks_before(style)),
                    section: sections.len(),
                    ends_section: ends.is_some(),
                    ..Block::default()
                });
                if let Some(ends) = ends {
                    sections.push(section_props(ends));
                }
            }
            "tbl" => {
                let align = kid.kid("tblPr").and_then(|p| p.kid("jc")).and_then(|jc| {
                    match jc.attr("val")? {
                        "center" => Some("center"),
                        "right" | "end" => Some("right"),
                        _ => None,
                    }
                });
                blocks.push(Block {
                    text: key(kid),
                    table: true,
                    align,
                    section: sections.len(),
                    ..Block::default()
                });
            }
            "sdt" => {
                if let Some(content) = kid.kid("sdtContent") {
                    walk(&content.kids, styles, blocks, sections)?;
                }
            }
            "customXml" => walk(&kid.kids, styles, blocks, sections)?,
            _ => {}
        }
    }
    ControlFlow::Continue(())
}

/// A block's first letters: its runs' text without spaces or zero-width
/// characters, leaving out what Quick Look places apart.
pub(super) fn key(node: &Node) -> String {
    let mut out = String::new();
    letters(node, &mut out);
    out
}

fn letters(node: &Node, out: &mut String) {
    for kid in &node.kids {
        if out.chars().count() >= KEY_LETTERS {
            return;
        }
        match kid.name.as_str() {
            "t" => {
                let room = KEY_LETTERS - out.chars().count();
                out.extend(kid.text.chars().filter(|&c| !unseen(c)).take(room));
            }
            "txbxContent" | "drawing" | "pict" | "object" | "AlternateContent" => {}
            _ => letters(kid, out),
        }
    }
}

/// Whether a character is one the page's script leaves out too.
fn unseen(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{200b}'..='\u{200d}' | '\u{feff}')
}

fn section_props(sect: &Node) -> SectionProps {
    let mut props = SectionProps {
        continuous: sect.kid("type").and_then(|t| t.attr("val")) == Some("continuous"),
        title_page: sect.kid("titlePg").is_some_and(flag),
        ..SectionProps::default()
    };
    for kid in &sect.kids {
        let refs = match kid.name.as_str() {
            "headerReference" => &mut props.headers,
            "footerReference" => &mut props.footers,
            _ => continue,
        };
        let Some(id) = kid
            .attr("id")
            .filter(|id| id.len() <= MAX_ID)
            .map(str::to_owned)
        else {
            continue;
        };
        match kid.attr("type").unwrap_or("default") {
            "first" => refs.first = Some(id),
            "even" => refs.even = Some(id),
            _ => refs.default = Some(id),
        }
    }

    let edge = |name| {
        let twips = sect.kid("pgMar")?.attr(name)?.parse::<f64>().ok()?;
        (0.0..=MAX_EDGE).contains(&twips).then_some(twips / 20.0)
    };
    props.header_at = edge("header");
    props.footer_at = edge("footer");
    props.top = edge("top");
    props.bottom = edge("bottom");

    props
}

#[cfg(test)]
mod tests {
    use super::super::super::pptx::tree;
    use super::*;

    fn document(body: &str) -> Node {
        tree(&format!(
            r#"<w:document xmlns:w="w" xmlns:r="r"><w:body>{body}</w:body></w:document>"#
        ))
        .expect("a document")
    }

    fn styles(xml: &str) -> Styles {
        let root = tree(&format!(r#"<w:styles xmlns:w="w">{xml}</w:styles>"#)).expect("styles");
        Styles::of(Some(&root))
    }

    fn p(text: &str, props: &str) -> String {
        format!(
            r#"<w:p><w:pPr>{props}</w:pPr><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>"#
        )
    }

    fn read(body: &str, styles: &Styles) -> (Vec<Block>, Vec<SectionProps>) {
        let read = super::body(&document(body), styles).expect("a body");
        (read.blocks, read.sections)
    }

    #[test]
    fn blocks_come_in_order_by_their_first_letters() {
        let table = r#"<w:tbl><w:tblPr><w:jc w:val="center"/></w:tblPr><w:tr><w:tc><w:p><w:r><w:t>Cell one</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#;
        let boxed = r#"<w:p><w:r><w:t>Before </w:t></w:r><w:r><w:drawing><w:txbxContent><w:p><w:r><w:t>Inside a box</w:t></w:r></w:p></w:txbxContent></w:drawing></w:r><w:r><w:t>after</w:t></w:r></w:p>"#;
        let wrapped = format!(
            "<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>",
            p("In a control", "")
        );
        let body = p("A first paragraph with quite a long sentence", "") + table + boxed + &wrapped;
        let (blocks, sections) = read(&body, &Styles::default());
        let texts: Vec<&str> = blocks.iter().map(|b| b.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Afirstparagraphwithquite",
                "Cellone",
                "Beforeafter",
                "Inacontrol"
            ]
        );
        assert!(blocks[1].table && !blocks[0].table);
        assert_eq!(blocks[1].align, Some("center"));
        assert_eq!(sections.len(), 1, "the body's own section");
    }

    #[test]
    fn a_page_break_before_comes_from_the_paragraph_its_style_or_what_that_is_based_on() {
        let styles = styles(
            r#"<w:style w:type="paragraph" w:styleId="Heading1"><w:pPr><w:pageBreakBefore/></w:pPr></w:style>
               <w:style w:type="paragraph" w:styleId="Chapter"><w:basedOn w:val="Heading1"/></w:style>
               <w:style w:type="paragraph" w:styleId="Quiet"><w:basedOn w:val="Heading1"/><w:pPr><w:pageBreakBefore w:val="0"/></w:pPr></w:style>"#,
        );
        let body = p("direct", "<w:pageBreakBefore/>")
            + &p("styled", r#"<w:pStyle w:val="Heading1"/>"#)
            + &p("based", r#"<w:pStyle w:val="Chapter"/>"#)
            + &p("off", r#"<w:pStyle w:val="Quiet"/>"#)
            + &p(
                "overruled",
                r#"<w:pStyle w:val="Heading1"/><w:pageBreakBefore w:val="false"/>"#,
            )
            + &p("plain", "");
        let before: Vec<bool> = read(&body, &styles).0.iter().map(|b| b.before).collect();
        assert_eq!(before, [true, true, true, false, false, false]);
    }

    #[test]
    fn the_default_style_counts_and_a_loop_of_styles_ends() {
        let styles = styles(
            r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:pPr><w:pageBreakBefore/></w:pPr></w:style>
               <w:style w:type="paragraph" w:styleId="A"><w:basedOn w:val="B"/></w:style>
               <w:style w:type="paragraph" w:styleId="B"><w:basedOn w:val="A"/></w:style>"#,
        );
        let body = p("plain", "") + &p("looped", r#"<w:pStyle w:val="A"/>"#);
        let before: Vec<bool> = read(&body, &styles).0.iter().map(|b| b.before).collect();
        assert_eq!(before, [true, false]);
    }

    #[test]
    fn tables_sit_where_their_alignment_says() {
        let table = |jc: &str| format!(r#"<w:tbl><w:tblPr><w:jc w:val="{jc}"/></w:tblPr></w:tbl>"#);
        let body = table("right") + &table("end") + &table("left") + "<w:tbl/>";
        let align: Vec<Option<&str>> = read(&body, &Styles::default())
            .0
            .iter()
            .map(|b| b.align)
            .collect();
        assert_eq!(align, [Some("right"), Some("right"), None, None]);
    }

    fn sect(inner: &str) -> String {
        format!("<w:sectPr>{inner}</w:sectPr>")
    }

    #[test]
    fn sections_end_with_the_paragraph_that_holds_them_and_one_that_starts_continuous_runs_on() {
        // A section's own type says how it starts: the second runs on from the
        // first, the third starts a new page.
        let body = p("one", "")
            + &p("end of first", &sect(""))
            + &p("second", "")
            + &p("end of second", &sect(r#"<w:type w:val="continuous"/>"#))
            + &p("third", "")
            + &sect("");
        let (blocks, sections) = read(&body, &Styles::default());
        let placed: Vec<(usize, bool)> = blocks.iter().map(|b| (b.section, b.runs_on)).collect();
        assert_eq!(
            placed,
            [(0, false), (0, true), (1, false), (1, false), (2, false)]
        );
        assert_eq!(sections.len(), 3);
        assert!(sections[1].continuous && !sections[0].continuous);
    }

    #[test]
    fn a_part_named_by_an_overlong_id_is_not_named() {
        let long = "r".repeat(MAX_ID + 1);
        let props = sect(&format!(
            r#"<w:headerReference r:id="{long}"/><w:footerReference r:id="rF"/>"#
        ));
        let (_, sections) = read(&(p("x", "") + &props), &Styles::default());
        assert_eq!(sections[0].headers.default, None);
        assert_eq!(sections[0].footers.default.as_deref(), Some("rF"));
    }

    #[test]
    fn a_section_names_its_headers_footers_first_page_and_edges() {
        let props = sect(
            r#"<w:headerReference w:type="default" r:id="rH"/><w:headerReference w:type="first" r:id="rF"/>
               <w:footerReference w:type="even" r:id="rE"/><w:footerReference r:id="rD"/><w:titlePg/>
               <w:pgMar w:top="1440" w:bottom="-1440" w:header="708" w:footer="1000000"/>"#,
        );
        let (_, sections) = read(&(p("x", "") + &props), &Styles::default());
        let own = &sections[0];
        assert!(own.title_page);
        assert_eq!(own.headers.default.as_deref(), Some("rH"));
        assert_eq!(own.headers.first.as_deref(), Some("rF"));
        assert_eq!(own.footers.even.as_deref(), Some("rE"));
        assert_eq!(own.footers.default.as_deref(), Some("rD"));
        assert_eq!(own.header_at, Some(35.4));
        assert_eq!(own.footer_at, None, "an edge past ten inches is not one");
        assert_eq!((own.top, own.bottom), (Some(72.0), None));
    }

    #[test]
    fn a_long_body_is_read_only_so_far_and_says_so() {
        let body: String = (0..MAX_BLOCKS + 10).map(|_| "<w:p/>").collect();
        let read = super::body(&document(&body), &Styles::default()).expect("a body");
        assert_eq!((read.blocks.len(), read.cut), (MAX_BLOCKS, true));
        let whole: String = (0..MAX_BLOCKS).map(|_| "<w:p/>").collect();
        let read = super::body(&document(&whole), &Styles::default()).expect("a body");
        assert!(!read.cut, "every block read");
    }

    #[test]
    fn a_body_cut_short_keeps_the_settings_of_the_section_it_stops_in() {
        let margin = |top: u32| sect(&format!(r#"<w:pgMar w:top="{top}"/>"#));
        let filler: String = (0..MAX_BLOCKS).map(|_| "<w:p/>").collect();
        let body = p("end of first", &margin(1440))
            + &filler
            + &format!(
                "<w:sdt><w:sdtContent>{}</w:sdtContent></w:sdt>",
                p("end of second", &margin(2880))
            )
            + &p("end of third", &margin(4320))
            + &margin(5760);
        let (blocks, sections) = read(&body, &Styles::default());
        assert_eq!(blocks.last().map(|b| b.section), Some(1));
        let tops: Vec<Option<f64>> = sections.iter().map(|s| s.top).collect();
        assert_eq!(tops, [Some(72.0), Some(144.0)]);
    }

    #[test]
    fn zero_width_characters_are_no_letters() {
        let joined = "\u{200c}Rah\u{200d}man\u{feff} \u{200b}x\u{85}y";
        let (blocks, _) = read(&p(joined, ""), &Styles::default());
        assert_eq!(blocks[0].text, "Rahmanxy");
    }
}
