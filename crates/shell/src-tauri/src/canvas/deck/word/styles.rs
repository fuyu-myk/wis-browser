//! A Word file's paragraph styles, as far as Wis needs them: what each is
//! based on, whether it starts a page, and the alignment, text size and tab
//! stops of its paragraphs.

use std::collections::HashMap;

use serde::Serialize;

use super::super::pptx::Node;

/// Styles a paragraph's style may be based on, one on another.
const MAX_BASED_ON: usize = 16;
/// Tab stops a paragraph keeps.
const MAX_STOPS: usize = 16;
/// Twips a tab stop may sit from the margin: twenty-two inches.
const MAX_STOP: f64 = 31_680.0;

/// A tab stop: how text lines up on it, and its points from the margin.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Stop {
    pub kind: &'static str,
    pub at: f64,
}

#[derive(Debug, Default)]
struct Style {
    based_on: Option<String>,
    before: Option<bool>,
    align: Option<&'static str>,
    size: Option<f64>,
    /// Its own tab stops, set or cleared.
    tabs: Option<Vec<Tab>>,
}

#[derive(Debug, Default)]
pub(super) struct Styles {
    styles: HashMap<String, Style>,
    default: Option<String>,
    /// The file's own text size, in points.
    size: Option<f64>,
}

impl Styles {
    /// The paragraph styles of a styles part, if the file has one.
    pub fn of(root: Option<&Node>) -> Self {
        let mut read = Self::default();
        let Some(list) = root.and_then(|root| root.first(&|n| n.name == "styles")) else {
            return read;
        };
        read.size = list
            .kid("docDefaults")
            .and_then(|d| d.kid("rPrDefault"))
            .and_then(|d| d.kid("rPr"))
            .and_then(size_of);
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

            let props = style.kid("pPr");
            read.styles.insert(
                id.to_owned(),
                Style {
                    based_on: style
                        .kid("basedOn")
                        .and_then(|b| b.attr("val"))
                        .map(str::to_owned),
                    before: props.and_then(|p| p.kid("pageBreakBefore")).map(flag),
                    align: props.and_then(align_of),
                    size: style.kid("rPr").and_then(size_of),
                    tabs: props.and_then(|p| p.kid("tabs")).map(tabs_of),
                },
            );
        }

        read
    }

    fn find<T>(&self, style: Option<&str>, pick: impl Fn(&Style) -> Option<T>) -> Option<T> {
        let mut at = style.or(self.default.as_deref());
        for _ in 0..MAX_BASED_ON {
            let style = self.styles.get(at?)?;
            if let Some(said) = pick(style) {
                return Some(said);
            }
            at = style.based_on.as_deref();
        }
        None
    }

    /// Whether a paragraph of `style` starts a page.
    pub fn breaks_before(&self, style: Option<&str>) -> bool {
        self.find(style, |s| s.before).unwrap_or(false)
    }

    pub fn align(&self, style: Option<&str>) -> Option<&'static str> {
        self.find(style, |s| s.align)
    }

    /// Points of a paragraph's text, from its style or the file.
    pub fn size(&self, style: Option<&str>) -> Option<f64> {
        self.find(style, |s| s.size).or(self.size)
    }

    /// A paragraph's tab stops: each style's set on or cleared from those
    /// of the style it is based on.
    pub fn stops(&self, style: Option<&str>) -> Vec<Stop> {
        let mut chain = Vec::new();
        let mut at = style.or(self.default.as_deref());
        while let Some(style) = at.and_then(|id| self.styles.get(id)) {
            if chain.len() == MAX_BASED_ON {
                break;
            }

            chain.push(style);
            at = style.based_on.as_deref();
        }

        let mut stops = Vec::new();
        for style in chain.iter().rev() {
            if let Some(tabs) = &style.tabs {
                apply(&mut stops, tabs);
            }
        }

        stops
    }
}

/// Whether an on/off value is on.
pub(super) fn on(value: &str) -> bool {
    !matches!(value, "0" | "false" | "off")
}

pub(super) fn flag(node: &Node) -> bool {
    node.attr("val").is_none_or(on)
}

/// A paragraph's alignment from its properties: `left`, `center`, `right` or
/// `justify`.
pub(super) fn align_of(props: &Node) -> Option<&'static str> {
    Some(match props.kid("jc")?.attr("val")? {
        "center" => "center",
        "right" | "end" => "right",
        "both" | "distribute" | "lowKashida" | "mediumKashida" | "highKashida"
        | "thaiDistribute" => "justify",
        _ => "left",
    })
}

/// Points of text from a run's or style's properties, which give half points.
pub(super) fn size_of(props: &Node) -> Option<f64> {
    let half: f64 = props.kid("sz")?.attr("val")?.parse().ok()?;
    let points = half / 2.0;
    (1.0..=200.0).contains(&points).then_some(points)
}

/// A tab stop set, or cleared when it has no kind.
#[derive(Debug, Clone)]
struct Tab {
    kind: Option<&'static str>,
    at: f64,
}

/// The stops a `tabs` element sets or clears.
fn tabs_of(tabs: &Node) -> Vec<Tab> {
    tabs.named("tab")
        .into_iter()
        .take(MAX_STOPS * 4)
        .filter_map(|tab| {
            let at = tab
                .attr("pos")
                .and_then(|pos| pos.parse::<f64>().ok())
                .filter(|twips| (0.0..=MAX_STOP).contains(twips))?
                / 20.0;
            let kind = match tab.attr("val")? {
                "center" => Some("center"),
                "right" | "end" | "decimal" => Some("right"),
                "left" | "start" | "num" => Some("left"),
                "clear" => None,
                _ => return None,
            };
            Some(Tab { kind, at })
        })
        .collect()
}

fn apply(stops: &mut Vec<Stop>, tabs: &[Tab]) {
    for tab in tabs {
        stops.retain(|stop| (stop.at - tab.at).abs() >= 0.1);
        if let Some(kind) = tab.kind {
            stops.push(Stop { kind, at: tab.at });
        }
    }
    stops.sort_by(|a, b| a.at.total_cmp(&b.at));
    stops.truncate(MAX_STOPS);
}

/// The tab stops of `base` with those of a `tabs` element set or cleared,
/// in order across the page.
pub(super) fn stops_of(tabs: &Node, base: &[Stop]) -> Vec<Stop> {
    let mut stops = base.to_vec();
    apply(&mut stops, &tabs_of(tabs));
    stops
}

#[cfg(test)]
mod tests {
    use super::super::super::pptx::tree;
    use super::*;

    fn styles(xml: &str) -> Styles {
        let root = tree(&format!(r#"<w:styles xmlns:w="w">{xml}</w:styles>"#)).expect("styles");
        Styles::of(Some(&root))
    }

    fn node(xml: &str) -> Node {
        let root = tree(&format!(r#"<w:x xmlns:w="w">{xml}</w:x>"#)).expect("xml");
        root.kids.into_iter().next().expect("a root").kids.remove(0)
    }

    const FOOTER: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="24"/></w:rPr></w:rPrDefault></w:docDefaults>
        <w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:pPr><w:jc w:val="both"/></w:pPr></w:style>
        <w:style w:type="paragraph" w:styleId="Footer"><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="left"/><w:tabs><w:tab w:val="center" w:pos="4513"/><w:tab w:val="right" w:pos="9026"/></w:tabs></w:pPr><w:rPr><w:sz w:val="18"/></w:rPr></w:style>
        <w:style w:type="paragraph" w:styleId="Quiet"><w:basedOn w:val="Footer"/></w:style>
        <w:style w:type="character" w:styleId="Big"><w:rPr><w:sz w:val="96"/></w:rPr></w:style>"#;

    #[test]
    fn a_paragraph_takes_its_size_alignment_and_stops_from_its_style_chain() {
        let read = styles(FOOTER);
        assert_eq!(read.size(Some("Quiet")), Some(9.0));
        assert_eq!(read.align(Some("Quiet")), Some("left"));
        assert_eq!(
            read.stops(Some("Quiet")),
            [
                Stop {
                    kind: "center",
                    at: 225.65
                },
                Stop {
                    kind: "right",
                    at: 451.3
                }
            ]
        );
    }

    #[test]
    fn without_a_style_the_default_style_and_the_file_s_size_count() {
        let read = styles(FOOTER);
        assert_eq!(read.size(None), Some(12.0));
        assert_eq!(read.align(None), Some("justify"));
        assert!(read.stops(None).is_empty());
        assert_eq!(
            read.size(Some("Big")),
            Some(12.0),
            "a character style is no paragraph's"
        );
        assert_eq!(Styles::default().size(None), None);
    }

    #[test]
    fn a_paragraph_s_own_stops_add_to_and_clear_its_style_s() {
        let base = styles(FOOTER).stops(Some("Footer"));
        let tabs = node(
            r#"<w:tabs><w:tab w:val="clear" w:pos="4513"/><w:tab w:val="left" w:pos="1440"/><w:tab w:val="bar" w:pos="2000"/><w:tab w:val="left" w:pos="-5"/></w:tabs>"#,
        );
        let kinds: Vec<(&str, f64)> = stops_of(&tabs, &base)
            .iter()
            .map(|s| (s.kind, s.at))
            .collect();
        assert_eq!(kinds, [("left", 72.0), ("right", 451.3)]);
    }

    #[test]
    fn a_style_s_stops_add_to_and_clear_those_of_the_style_it_is_based_on() {
        let read = styles(&format!(
            r#"{FOOTER}<w:style w:type="paragraph" w:styleId="Moved"><w:basedOn w:val="Footer"/><w:pPr><w:tabs><w:tab w:val="clear" w:pos="4513"/><w:tab w:val="center" w:pos="4680"/></w:tabs></w:pPr></w:style>
               <w:style w:type="paragraph" w:styleId="Under"><w:basedOn w:val="Moved"/></w:style>"#
        ));
        let at: Vec<(&str, f64)> = read
            .stops(Some("Under"))
            .iter()
            .map(|s| (s.kind, s.at))
            .collect();
        assert_eq!(at, [("center", 234.0), ("right", 451.3)]);
    }

    #[test]
    fn sizes_and_alignments_read_as_word_writes_them() {
        assert_eq!(
            size_of(&node(r#"<w:rPr><w:sz w:val="21"/></w:rPr>"#)),
            Some(10.5)
        );
        assert_eq!(size_of(&node(r#"<w:rPr><w:sz w:val="0"/></w:rPr>"#)), None);
        assert_eq!(
            size_of(&node(r#"<w:rPr><w:sz w:val="big"/></w:rPr>"#)),
            None
        );
        assert_eq!(
            align_of(&node(r#"<w:pPr><w:jc w:val="end"/></w:pPr>"#)),
            Some("right")
        );
        assert_eq!(
            align_of(&node(r#"<w:pPr><w:jc w:val="start"/></w:pPr>"#)),
            Some("left")
        );
        assert_eq!(align_of(&node("<w:pPr/>")), None);
    }
}
