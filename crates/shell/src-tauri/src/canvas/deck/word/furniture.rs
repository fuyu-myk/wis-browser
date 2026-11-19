//! The headers and footers Quick Look writes into a Word file's body: for
//! each section, a header at its start and a footer at its end, as Word
//! passes them on from section to section, and their page numbers.

use std::collections::HashMap;

use serde::Serialize;

use super::super::pptx::{unwrapped, Node};
use super::body::{key, Refs, SectionProps};
use super::drawn::{drawn, Drawn};
use super::styles::Styles;

/// Points from the page's edge to a header or footer when the file gives
/// none: half an inch.
const EDGE: f64 = 36.0;
/// Page number fields of one header or footer read.
const MAX_FIELDS: usize = 16;
/// Header and footer parts read.
const MAX_PARTS: usize = 64;
/// Paragraphs and tables a header or footer may hold.
const MAX_KEYS: usize = 32;
/// Characters a page number may show.
const MAX_SHOWN: usize = 16;
/// Characters of a field's code read.
const MAX_CODE: usize = 64;
/// Sections given a header and footer.
const MAX_SECTIONS: usize = 500;

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Section {
    /// The header Quick Look writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<usize>,
    /// The footer Quick Look writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub footer: Option<usize>,
    /// The headers Word shows.
    #[serde(skip_serializing_if = "Variants::is_empty")]
    pub headers: Variants,
    /// The footers Word shows.
    #[serde(skip_serializing_if = "Variants::is_empty")]
    pub footers: Variants,
    pub header_at: f64,
    pub footer_at: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom: Option<f64>,
    /// Whether its first page has a header and footer of its own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub first: bool,
    /// The number its first page shows, when it starts again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<&'static str>,
}

/// A section's header or footer for its first page, its other pages, and
/// its even pages when odd and even pages differ, among the parts read.
#[derive(Debug, Default, PartialEq, Serialize)]
pub(super) struct Variants {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub even: Option<usize>,
}

impl Variants {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Furniture {
    pub keys: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<Field>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub drawn: Vec<Drawn>,
}

#[derive(Debug, PartialEq, Serialize)]
pub(super) struct Field {
    /// `page`, or `pages` for the count.
    pub kind: &'static str,
    /// What Word last wrote for it, trimmed.
    pub shown: String,
}

/// Each section's headers and footers, those Quick Look writes and those
/// Word shows, as places among the parts read, which come second;
/// `even_odd` says whether even pages have their own, `path` gives the part
/// a relation id names and `read` reads it.
pub(super) fn sections(
    props: &[SectionProps],
    styles: &Styles,
    even_odd: bool,
    path: impl Fn(&str) -> Option<String>,
    mut read: impl FnMut(&str) -> Option<Node>,
) -> (Vec<Section>, Vec<Furniture>) {
    let mut parts = Vec::new();
    let mut seen: HashMap<(String, bool), Option<usize>> = HashMap::new();
    let mut furniture = |id: Option<&str>, header: bool| {
        let path = path(id?)?;
        let at = (path, header);
        if let Some(place) = seen.get(&at) {
            return *place;
        }
        if seen.len() == MAX_PARTS {
            return None;
        }

        let place = read(&at.0)
            .and_then(|root| furniture_of(&root, header, styles))
            .map(|made| {
                parts.push(made);
                parts.len() - 1
            });
        seen.insert(at, place);
        place
    };
    let mut headers = Refs::default();
    let mut footers = Refs::default();
    let sections = props
        .iter()
        .enumerate()
        .map(|(i, own)| {
            headers = inherited(&headers, &own.headers);
            footers = inherited(&footers, &own.footers);
            let title = own.title_page;
            let mut section = Section {
                header: None,
                footer: None,
                headers: Variants::default(),
                footers: Variants::default(),
                header_at: own.header_at.unwrap_or(EDGE),
                footer_at: own.footer_at.unwrap_or(EDGE),
                top: own.top,
                bottom: own.bottom,
                first: title,
                start: own.start,
                format: own.format,
            };
            if i >= MAX_SECTIONS {
                return section;
            }

            section.header = furniture(written(&headers, title, true), true);
            section.footer = furniture(written(&footers, title, false), false);
            for (refs, header) in [(&headers, true), (&footers, false)] {
                let shown = Variants {
                    first: if title {
                        furniture(refs.first.as_deref(), header)
                    } else {
                        None
                    },
                    default: furniture(refs.default.as_deref(), header),
                    even: if even_odd {
                        furniture(refs.even.as_deref(), header)
                    } else {
                        None
                    },
                };
                if header {
                    section.headers = shown;
                } else {
                    section.footers = shown;
                }
            }

            section
        })
        .collect();

    (sections, parts)
}

/// The header or footer Quick Look writes for a section.
fn written(refs: &Refs, title_page: bool, header: bool) -> Option<&str> {
    let first = refs.first.as_deref();
    let default = refs.default.as_deref();
    let even = refs.even.as_deref();
    match (header, title_page) {
        (true, true) => first,
        (true, false) => default.or(even),
        (false, _) => first.or(default).or(even),
    }
}

/// A header or footer part as Quick Look writes it and as Wis draws it,
/// unless it holds more blocks than are worth finding on every page.
fn furniture_of(root: &Node, header: bool, styles: &Styles) -> Option<Furniture> {
    let keys = block_keys(root)?;
    Some(Furniture {
        keys: if header {
            vec![root.kids.first().map(key).unwrap_or_default()]
        } else {
            keys
        },
        fields: fields_of(root),
        drawn: drawn(root, styles),
    })
}

/// A section's headers or footers: its own, else those before it.
fn inherited(before: &Refs, own: &Refs) -> Refs {
    Refs {
        default: own.default.clone().or_else(|| before.default.clone()),
        first: own.first.clone().or_else(|| before.first.clone()),
        even: own.even.clone().or_else(|| before.even.clone()),
    }
}

/// The first letters of each paragraph and table of a header or footer
/// part, in order; `None` past [`MAX_KEYS`] of them.
fn block_keys(root: &Node) -> Option<Vec<String>> {
    let mut keys = Vec::new();
    if let Some(top) = root.kids.first() {
        keys_of(&top.kids, &mut keys);
    }
    (keys.len() <= MAX_KEYS).then_some(keys)
}

fn keys_of(kids: &[Node], keys: &mut Vec<String>) {
    for kid in unwrapped(kids) {
        if keys.len() > MAX_KEYS {
            return;
        }
        match kid.name.as_str() {
            "p" | "tbl" => keys.push(key(kid)),
            "sdt" => {
                if let Some(content) = kid.kid("sdtContent") {
                    keys_of(&content.kids, keys);
                }
            }
            "customXml" => keys_of(&kid.kids, keys),
            _ => {}
        }
    }
}

/// The page number fields of a part in order, with what Word last wrote;
/// fields within another field are that field's own.
fn fields_of(root: &Node) -> Vec<Field> {
    let mut walk = Fields::default();
    walk.visit(root);
    walk.out
}

#[derive(Default)]
struct Fields {
    out: Vec<Field>,
    /// How many complex fields the walk is within.
    depth: usize,
    /// The code of the outermost field.
    code: String,
    /// Whether that field's code has ended and its result begun.
    separated: bool,
    /// A page number field's kind and its result so far.
    result: Option<(&'static str, String)>,
}

impl Fields {
    fn visit(&mut self, node: &Node) {
        if self.out.len() == MAX_FIELDS {
            return;
        }
        match node.name.as_str() {
            "fldSimple" => {
                if self.depth > 0 {
                    return;
                }
                if let Some(kind) = node.attr("instr").and_then(kind_of) {
                    let mut shown = String::new();
                    texts(node, &mut shown);
                    self.keep(kind, &shown);
                }
            }
            "fldChar" => match node.attr("fldCharType") {
                Some("begin") => {
                    self.depth += 1;
                    if self.depth == 1 {
                        self.code.clear();
                        self.separated = false;
                        self.result = None;
                    }
                }
                Some("separate") if self.depth == 1 => {
                    self.separated = true;
                    self.result = kind_of(&self.code).map(|kind| (kind, String::new()));
                }
                Some("end") if self.depth > 0 => {
                    if self.depth == 1 {
                        if let Some((kind, shown)) = self.result.take() {
                            self.keep(kind, &shown);
                        }
                    }
                    self.depth -= 1;
                }
                _ => {}
            },
            "instrText" if self.depth == 1 && !self.separated => {
                code_of(&mut self.code, &node.text);
            }
            "t" if self.depth == 1 => {
                if let Some((_, shown)) = &mut self.result {
                    if shown.len() <= MAX_SHOWN * 4 {
                        shown.push_str(&node.text);
                    }
                }
            }
            _ => unwrapped(&node.kids)
                .into_iter()
                .for_each(|kid| self.visit(kid)),
        }
    }

    /// Keeps a field whose result shows a page number's worth of letters.
    fn keep(&mut self, kind: &'static str, shown: &str) {
        let shown = shown.trim();
        if !shown.is_empty() && shown.chars().count() <= MAX_SHOWN {
            self.out.push(Field {
                kind,
                shown: shown.to_owned(),
            });
        }
    }
}

fn texts(node: &Node, out: &mut String) {
    for kid in unwrapped(&node.kids) {
        if out.len() > MAX_SHOWN * 4 {
            return;
        }
        if kid.name == "t" {
            out.push_str(&kid.text);
        } else {
            texts(kid, out);
        }
    }
}

/// Adds `text` to a field's code, up to [`MAX_CODE`] characters.
pub(super) fn code_of(code: &mut String, text: &str) {
    let room = MAX_CODE.saturating_sub(code.chars().count());
    code.extend(text.chars().take(room));
}

/// A field code's page number kind, if it is one.
pub(super) fn kind_of(code: &str) -> Option<&'static str> {
    match code
        .split_whitespace()
        .next()?
        .to_ascii_uppercase()
        .as_str()
    {
        "PAGE" => Some("page"),
        "NUMPAGES" | "SECTIONPAGES" => Some("pages"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::pptx::tree;
    use super::*;

    fn part(xml: &str) -> Node {
        tree(&format!(
            r#"<w:ftr xmlns:w="w" xmlns:mc="mc">{xml}</w:ftr>"#
        ))
        .expect("a part")
    }

    fn refs(default: Option<&str>, first: Option<&str>) -> Refs {
        Refs {
            default: default.map(str::to_owned),
            first: first.map(str::to_owned),
            even: None,
        }
    }

    const NONE: [Field; 0] = [];

    fn field(kind: &'static str, shown: &str) -> Field {
        Field {
            kind,
            shown: shown.into(),
        }
    }

    fn complex(code: &str, result: &str) -> String {
        format!(
            r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">{code}</w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{result}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#
        )
    }

    fn run(text: &str) -> String {
        format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
    }

    const PAGE_OF: &str = r#"<w:p><w:r><w:t xml:space="preserve">Page </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> PAGE \* MERGEFORMAT </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>4</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:t xml:space="preserve"> of </w:t></w:r><w:fldSimple w:instr=" NUMPAGES "><w:r><w:t>9</w:t></w:r></w:fldSimple><w:fldSimple w:instr=" DATE "><w:r><w:t>today</w:t></w:r></w:fldSimple></w:p>"#;

    #[test]
    fn page_number_fields_are_read_in_order_with_what_word_last_wrote() {
        assert_eq!(
            fields_of(&part(PAGE_OF)),
            [field("page", "4"), field("pages", "9")]
        );
        assert_eq!(block_keys(&part(PAGE_OF)).unwrap(), ["Page4of9today"]);
        let more = format!(
            "{PAGE_OF}<w:tbl><w:tr><w:tc><w:p><w:r><w:t>In a cell</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:sdt><w:sdtContent><w:p><w:r><w:t>Last</w:t></w:r></w:p></w:sdtContent></w:sdt>"
        );
        assert_eq!(
            block_keys(&part(&more)).unwrap(),
            ["Page4of9today", "Inacell", "Last"]
        );
    }

    #[test]
    fn a_field_within_a_field_is_that_field_s_own() {
        let inner = complex("PAGE", &run("2"));
        let outer = complex("IF 1 = 1 x", &format!("{inner}{}", run("yes")));
        let after = complex("NUMPAGES", &run("9"));
        let xml = format!("<w:p>{outer}{after}</w:p>");
        assert_eq!(fields_of(&part(&xml)), [field("pages", "9")]);
        let simple = r#"<w:fldSimple w:instr="PAGE"><w:r><w:t>3</w:t></w:r></w:fldSimple>"#;
        let wrapped = complex("IF 1 = 1 x", simple);
        assert_eq!(fields_of(&part(&format!("<w:p>{wrapped}</w:p>"))), NONE);
    }

    #[test]
    fn a_stray_field_end_breaks_nothing_and_a_field_never_ended_shows_nothing() {
        let open = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>PAGE</w:instrText></w:r>"#;
        assert_eq!(
            fields_of(&part(&format!("<w:p>{open}{}</w:p>", run("1")))),
            NONE
        );
        let stray = r#"<w:r><w:fldChar w:fldCharType="end"/></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#;
        let xml = format!("<w:p>{stray}{}</w:p>", complex("PAGE", &run("5")));
        assert_eq!(fields_of(&part(&xml)), [field("page", "5")]);
    }

    #[test]
    fn only_one_side_of_a_compatibility_wrapper_is_read() {
        let page = complex("PAGE", &run("7"));
        let xml = format!(
            "<w:p><mc:AlternateContent><mc:Choice>{page}</mc:Choice><mc:Fallback>{page}</mc:Fallback></mc:AlternateContent></w:p>"
        );
        assert_eq!(fields_of(&part(&xml)), [field("page", "7")]);
    }

    #[test]
    fn a_field_showing_nothing_or_too_much_is_no_page_number() {
        let empty = complex("PAGE", &run("  "));
        let long = complex("PAGE", &run(&"9".repeat(MAX_SHOWN + 1)));
        let spaced = complex("NUMPAGES", &run(" 12 "));
        let xml = format!("<w:p>{empty}{long}{spaced}</w:p>");
        assert_eq!(fields_of(&part(&xml)), [field("pages", "12")]);
    }

    #[test]
    fn a_field_s_code_is_read_only_so_far_and_blocks_in_custom_xml_count() {
        let mut code = String::new();
        code_of(&mut code, &"P".repeat(MAX_CODE * 10));
        code_of(&mut code, "more");
        assert_eq!(code.chars().count(), MAX_CODE);
        let wrapped = format!("<w:customXml>{PAGE_OF}</w:customXml><w:p/>");
        assert_eq!(block_keys(&part(&wrapped)).unwrap(), ["Page4of9today", ""]);
    }

    #[test]
    fn a_part_of_too_many_blocks_is_no_header_or_footer() {
        let many: String = (0..=MAX_KEYS).map(|_| "<w:p/>").collect();
        assert_eq!(block_keys(&part(&many)), None);
        assert_eq!(furniture_of(&part(&many), true, &Styles::default()), None);
        let enough: String = (0..MAX_KEYS).map(|_| "<w:p/>").collect();
        assert_eq!(block_keys(&part(&enough)).map(|k| k.len()), Some(MAX_KEYS));
    }

    fn reader<'a>(
        parts: &'a HashMap<&str, Node>,
        reads: &'a mut Vec<String>,
    ) -> impl FnMut(&str) -> Option<Node> + 'a {
        move |path: &str| {
            reads.push(path.to_owned());
            parts.get(path).map(clone)
        }
    }

    #[test]
    fn sections_pass_their_headers_on_and_a_first_page_shows_its_own() {
        let parts = HashMap::from([
            ("h1.xml", part("<w:p/>")),
            ("h2.xml", part("<w:p/>")),
            ("f1.xml", part(&format!("{PAGE_OF}<w:p/>"))),
        ]);
        let props = [
            SectionProps {
                headers: refs(Some("h1"), None),
                footers: refs(Some("f1"), None),
                header_at: Some(30.0),
                ..SectionProps::default()
            },
            SectionProps::default(),
            SectionProps {
                title_page: true,
                headers: refs(None, Some("h2")),
                ..SectionProps::default()
            },
        ];
        let mut reads = Vec::new();
        let (read, furniture) = sections(
            &props,
            &Styles::default(),
            false,
            |id| Some(format!("{id}.xml")),
            reader(&parts, &mut reads),
        );
        assert_eq!(read.len(), 3);
        let header = &furniture[read[0].header.unwrap()];
        let footer = &furniture[read[0].footer.unwrap()];
        assert_eq!(header.keys.len(), 1);
        assert_eq!((footer.keys.len(), footer.fields.len()), (2, 2));
        assert_eq!(read[0].header_at, 30.0);
        assert_eq!(
            read[1].header, read[0].header,
            "the second section passes the first's on"
        );
        assert_eq!(read[1].header_at, EDGE);
        assert!(read[2].first && read[2].header.is_some());
        assert_eq!(
            read[2].footer, read[0].footer,
            "with no first page footer, Quick Look writes the other"
        );
        assert_eq!(
            read[2].headers,
            Variants {
                first: read[2].header,
                default: read[0].header,
                even: None
            }
        );
        assert_eq!(
            read[2].footers,
            Variants {
                first: None,
                default: read[0].footer,
                even: None
            },
            "a first page with no footer of its own shows none"
        );
        assert_eq!(furniture.len(), 3, "each part once");
    }

    #[test]
    fn a_part_is_read_once_however_many_ids_and_sections_name_it() {
        let parts = HashMap::from([("footer1.xml", part(PAGE_OF))]);
        let props: Vec<SectionProps> = (0..50)
            .map(|i| SectionProps {
                footers: refs(Some(&format!("r{i}")), None),
                ..SectionProps::default()
            })
            .collect();
        let mut reads = Vec::new();
        let (read, furniture) = sections(
            &props,
            &Styles::default(),
            false,
            |_| Some("footer1.xml".into()),
            reader(&parts, &mut reads),
        );
        assert_eq!(furniture.len(), 1);
        assert!(read.iter().all(|s| s.footer == Some(0)));
        assert_eq!(reads, ["footer1.xml"]);
    }

    #[test]
    fn only_so_many_parts_are_read_and_sections_given_them() {
        let props: Vec<SectionProps> = (0..MAX_PARTS + 4)
            .map(|i| SectionProps {
                footers: refs(Some(&format!("f{i}")), None),
                ..SectionProps::default()
            })
            .collect();
        let mut reads = Vec::new();
        let (read, furniture) = sections(
            &props,
            &Styles::default(),
            false,
            |id| Some(id.to_owned()),
            |path: &str| {
                reads.push(path.to_owned());
                Some(part("<w:p/>"))
            },
        );
        assert_eq!((furniture.len(), reads.len()), (MAX_PARTS, MAX_PARTS));
        assert_eq!(read[MAX_PARTS].footer, None);
        let many: Vec<SectionProps> = (0..MAX_SECTIONS + 1)
            .map(|_| SectionProps {
                footers: refs(Some("f"), None),
                ..SectionProps::default()
            })
            .collect();
        let (read, _) = sections(
            &many,
            &Styles::default(),
            false,
            |id| Some(id.to_owned()),
            |_| Some(part("<w:p/>")),
        );
        assert_eq!(read[MAX_SECTIONS - 1].footer, Some(0));
        assert_eq!(read[MAX_SECTIONS].footer, None);
    }

    #[test]
    fn a_part_that_cannot_be_read_gives_no_header() {
        let props = [SectionProps {
            headers: refs(Some("missing"), None),
            ..SectionProps::default()
        }];
        let (read, furniture) = sections(
            &props,
            &Styles::default(),
            false,
            |id| Some(id.to_owned()),
            |_| None,
        );
        assert_eq!((read[0].header, furniture.len()), (None, 0));
        let (read, _) = sections(
            &props,
            &Styles::default(),
            false,
            |_| None,
            |_| Some(part("<w:p/>")),
        );
        assert_eq!(read[0].header, None, "an id with no part");
    }

    #[test]
    fn quick_look_writes_the_first_page_s_header_only_and_a_footer_falls_back() {
        let all = |first: bool, default: bool, even: bool| Refs {
            first: first.then(|| "F".to_owned()),
            default: default.then(|| "D".to_owned()),
            even: even.then(|| "E".to_owned()),
        };
        let cases = [
            (all(false, true, false), true, (None, Some("D"))),
            (all(false, true, true), true, (None, Some("D"))),
            (all(true, true, false), true, (Some("F"), Some("F"))),
            (all(false, false, true), true, (None, Some("E"))),
            (all(false, true, true), false, (Some("D"), Some("D"))),
            (all(false, false, true), false, (Some("E"), Some("E"))),
            (all(true, false, false), false, (None, Some("F"))),
            (all(true, true, false), false, (Some("D"), Some("F"))),
            (all(true, true, true), false, (Some("D"), Some("F"))),
        ];
        for (refs, title, wanted) in cases {
            assert_eq!(
                (written(&refs, title, true), written(&refs, title, false)),
                wanted,
                "{refs:?} title page {title}"
            );
        }
    }

    #[test]
    fn a_later_first_page_of_its_own_takes_the_first_page_header_set_before() {
        let parts = HashMap::from([("f.xml", part("<w:p/>")), ("d.xml", part("<w:p/>"))]);
        let props = [
            SectionProps {
                headers: refs(Some("d"), Some("f")),
                ..SectionProps::default()
            },
            SectionProps {
                title_page: true,
                ..SectionProps::default()
            },
        ];
        let mut reads = Vec::new();
        let (read, _) = sections(
            &props,
            &Styles::default(),
            false,
            |id| Some(format!("{id}.xml")),
            reader(&parts, &mut reads),
        );
        assert_eq!(read[0].headers.first, None, "no first page of its own");
        assert_eq!(read[0].header, read[0].headers.default);
        assert!(read[1].headers.first.is_some());
        assert_eq!(
            read[1].header, read[1].headers.first,
            "Quick Look writes it"
        );
        assert_eq!(read[1].headers.default, read[0].headers.default);
    }

    #[test]
    fn even_pages_show_their_own_only_when_the_file_says_they_differ() {
        let parts = HashMap::from([("d.xml", part("<w:p/>")), ("e.xml", part("<w:p/>"))]);
        let props = [SectionProps {
            footers: Refs {
                default: Some("d".into()),
                even: Some("e".into()),
                first: None,
            },
            start: Some(0),
            format: Some("lowerRoman"),
            ..SectionProps::default()
        }];
        let path = |id: &str| Some(format!("{id}.xml"));
        let mut reads = Vec::new();
        let (read, _) = sections(
            &props,
            &Styles::default(),
            false,
            path,
            reader(&parts, &mut reads),
        );
        assert_eq!(read[0].footers.even, None);
        assert_eq!(reads, ["d.xml"], "an even footer never shown is never read");
        let mut reads = Vec::new();
        let (read, furniture) = sections(
            &props,
            &Styles::default(),
            true,
            path,
            reader(&parts, &mut reads),
        );
        assert_eq!(
            (read[0].footers.default, read[0].footers.even),
            (Some(0), Some(1))
        );
        assert_eq!(
            (read[0].start, read[0].format),
            (Some(0), Some("lowerRoman"))
        );
        assert_eq!(furniture[1].drawn.len(), 1, "drawn as well as found");
    }

    fn clone(node: &Node) -> Node {
        Node {
            name: node.name.clone(),
            attrs: node.attrs.clone(),
            kids: node.kids.iter().map(clone).collect(),
            text: node.text.clone(),
        }
    }
}
