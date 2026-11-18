//! Slide shapes Wis draws itself. Each slide lists its own shapes, drawn
//! here when Wis can draw them, and the places of everything else Quick
//! Look draws on it, its layout's and master's included, so the renderer
//! can tell which of Quick Look's pictures belong.

use std::collections::HashMap;
use std::rc::Rc;

use serde::Serialize;

use super::notes::{part, Archive};
use super::pictures::{Pictures, Put};
use super::pptx::{
    self, find_place, inherited, layouts, place_of, placeholder, relations, top_shapes, tree, Node,
    Placed, Presentation,
};
use super::shapes::{number, shape_of, Geom, Place, Shape};
use super::theme::{theme_of, Theme};

/// Elements one slide lists.
const MAX_ELEMENTS: usize = 400;
/// Shapes a deck draws itself.
const DECK_SHAPES: usize = 4_000;
/// Characters of path data a deck's shapes carry.
const DECK_PATHS: usize = 2_000_000;
/// Layouts and masters whose places are kept for the slides sharing them.
const MAX_BEHIND: usize = 32;
/// How far off the slide, in slides, a shape Wis draws may reach.
const FAR: f64 = 10.0;
/// The elements of a shape tree that are shapes.
const SHAPES: [&str; 5] = ["sp", "cxnSp", "pic", "graphicFrame", "grpSp"];

#[derive(Debug, PartialEq)]
pub(super) struct SlideShapes {
    /// Slides the file shows, which must match what Quick Look drew.
    pub shown: usize,
    /// The elements of the first `MAX_SLIDES`, the slide's own first.
    pub slides: Vec<Vec<Element>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub(super) enum Element {
    Draw {
        #[serde(flatten)]
        shape: Box<Shape>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        words: bool,
    },
    /// A picture Quick Look draws, by its place and the name of the copy of
    /// its file written beside the page.
    Picture {
        at: [f64; 4],
        #[serde(skip_serializing_if = "is_zero")]
        rot: f64,
        file: String,
        /// Its size in pixels, when its header gives one.
        #[serde(skip_serializing_if = "Option::is_none")]
        size: Option<[u32; 2]>,
    },
    /// Something Quick Look draws.
    Keep {
        at: [f64; 4],
        #[serde(skip_serializing_if = "is_zero")]
        rot: f64,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        words: bool,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        behind: bool,
    },
}

fn is_zero(n: &f64) -> bool {
    *n == 0.0
}

/// What is left of a deck's room for shapes it draws.
struct Budget {
    shapes: usize,
    paths: usize,
}

/// The elements of the shown slides, or None when the file cannot be read
/// as a presentation. Their pictures go beside the page through `put`.
pub(super) fn slide_shapes(bytes: &[u8], put: Put) -> Option<SlideShapes> {
    let Presentation {
        mut file,
        size,
        shown,
        slides,
    } = pptx::open(bytes)?;
    let (mut themes, mut places, mut behind) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut budget = Budget {
        shapes: DECK_SHAPES,
        paths: DECK_PATHS,
    };
    let mut pictures = Pictures::new(put);
    let slides = slides
        .iter()
        .map(|slide| {
            let Some(root) = part(&mut file, slide).and_then(|xml| tree(&xml)) else {
                return Vec::new();
            };
            let theme = theme_of(&mut file, slide, &mut themes);
            let inherited = inherited(&mut file, slide, size, &mut places);
            let rels = relations(&mut file, slide);
            let mut list: Vec<Element> = shapes_of(&root)
                .filter_map(|shape| {
                    let made = element(shape, size, &inherited, &theme, &mut budget)?;
                    Some(match made {
                        Element::Keep { at, rot, words, .. } => {
                            match pictures.of(&mut file, shape, &rels) {
                                Some(copy) => Element::Picture {
                                    at,
                                    rot,
                                    file: copy.name,
                                    size: copy.size,
                                },
                                None => Element::Keep {
                                    at,
                                    rot,
                                    words,
                                    behind: false,
                                },
                            }
                        }
                        drawn => drawn,
                    })
                })
                .take(MAX_ELEMENTS)
                .collect();
            if shows_master(&root) {
                list.extend(beneath(&mut file, slide, size, &mut behind));
            }

            list.truncate(MAX_ELEMENTS);
            list
        })
        .collect();

    Some(SlideShapes { shown, slides })
}

/// A slide's own shape: drawn when Wis can draw it and the deck has room,
/// else its place. `None` when it has no place.
fn element(
    shape: &Node,
    size: [f64; 2],
    inherited: &[Placed],
    theme: &Theme,
    budget: &mut Budget,
) -> Option<Element> {
    let held = shape.kids.first().and_then(placeholder);
    let at = place_of(shape, size).or_else(|| {
        let (kind, index) = held.as_ref()?;
        find_place(inherited, kind, index.as_deref())
    })?;
    let words = has_words(shape);
    let keep = Element::Keep {
        at,
        rot: rotation(shape),
        words,
        behind: false,
    };
    let props = shape.kid("spPr");
    let off = at[2] > FAR || at[3] > FAR || at[0].abs() > FAR || at[1].abs() > FAR;
    if held.is_some()
        || off
        || props.is_some_and(beyond)
        || !matches!(shape.name.as_str(), "sp" | "cxnSp")
    {
        return Some(keep);
    }

    let place = Place {
        frame: [0.0; 4],
        size,
    };
    match shape_of(shape, &place, theme, &mut 0) {
        Some(drawn) if drawable(&drawn) && budget.spend(&drawn) => Some(Element::Draw {
            shape: Box::new(drawn),
            words,
        }),
        _ => Some(keep),
    }
}

/// Whether a shape asks for what Wis does not draw: a picture or pattern
/// fill, depth, a gradient, doubled or self-dashed line, or a gradient that
/// grows from a box or the shape's outline.
fn beyond(props: &Node) -> bool {
    let ln = props.kid("ln");
    props.kid("blipFill").is_some()
        || props.kid("pattFill").is_some()
        || props.kid("scene3d").is_some()
        || props.kid("sp3d").is_some()
        || props
            .kid("gradFill")
            .and_then(|g| g.kid("path"))
            .is_some_and(|p| p.attr("path") != Some("circle") || p.kid("fillToRect").is_some())
        || ln.is_some_and(|ln| {
            ln.kid("gradFill").is_some()
                || ln.kid("pattFill").is_some()
                || ln.kid("custDash").is_some()
                || ln.attr("cmpd").is_some_and(|c| c != "sng")
        })
}

fn has_words(shape: &Node) -> bool {
    shape
        .kid("txBody")
        .and_then(|body| body.first(&|n| n.name == "t" && !n.text.trim().is_empty()))
        .is_some()
}

fn drawable(shape: &Shape) -> bool {
    let known = match shape.geom {
        Geom::Path { .. } | Geom::Polygon { .. } | Geom::Ellipse => true,
        Geom::Box { radius } => radius > 0.0,
        Geom::None => false,
    };
    known && (shape.fill.is_some() || shape.line.is_some())
}

impl Budget {
    fn spend(&mut self, shape: &Shape) -> bool {
        let paths: usize = match &shape.geom {
            Geom::Path { paths } => paths.iter().map(|p| p.d.len()).sum(),
            _ => 0,
        };
        let ends: usize = shape
            .line
            .iter()
            .flat_map(|l| &l.ends)
            .map(|e| e.d.len())
            .sum();
        if self.shapes == 0 || paths + ends > self.paths {
            return false;
        }
        self.shapes -= 1;
        self.paths -= paths + ends;
        true
    }
}

/// A part's shapes, those hidden left out.
fn shapes_of(root: &Node) -> impl Iterator<Item = &Node> {
    top_shapes(root).into_iter().filter(|node| {
        let hidden = node
            .kids
            .first()
            .and_then(|names| names.kid("cNvPr"))
            .and_then(|n| n.attr("hidden"))
            .is_some_and(|h| h == "1" || h == "true");
        SHAPES.contains(&node.name.as_str()) && !hidden
    })
}

/// A shape's rotation in degrees clockwise.
fn rotation(shape: &Node) -> f64 {
    shape
        .kid("xfrm")
        .or_else(|| shape.kid("spPr").and_then(|p| p.kid("xfrm")))
        .or_else(|| shape.kid("grpSpPr").and_then(|p| p.kid("xfrm")))
        .and_then(|x| x.attr("rot"))
        .and_then(number)
        .map_or(0.0, |r| r / 60_000.0)
}

/// Whether a slide or layout shows the shapes of the part behind it.
fn shows_master(root: &Node) -> bool {
    root.first(&|n| matches!(n.name.as_str(), "sld" | "sldLayout"))
        .and_then(|n| n.attr("showMasterSp"))
        != Some("0")
}

/// The places of a slide's master's shapes, unless its layout hides them,
/// then its layout's, as Quick Look stacks them. Placeholders are left out.
fn beneath(
    file: &mut Archive,
    slide: &str,
    size: [f64; 2],
    cache: &mut HashMap<String, (Rc<[Element]>, bool)>,
) -> Vec<Element> {
    let mut parts = layouts(file, slide).into_iter();
    let Some((layout, shows)) = parts.next().map(|name| places_in(file, name, size, cache)) else {
        return Vec::new();
    };
    let master = parts
        .next()
        .filter(|_| shows)
        .map(|name| places_in(file, name, size, cache).0)
        .unwrap_or_else(|| Rc::from(Vec::new()));
    master.iter().chain(layout.iter()).cloned().collect()
}

/// A layout's or master's places and whether it shows its master's, kept
/// for the slides that share it.
fn places_in(
    file: &mut Archive,
    name: String,
    size: [f64; 2],
    cache: &mut HashMap<String, (Rc<[Element]>, bool)>,
) -> (Rc<[Element]>, bool) {
    if let Some(kept) = cache.get(&name) {
        return kept.clone();
    }
    let made: (Rc<[Element]>, bool) = part(file, &name)
        .and_then(|xml| tree(&xml))
        .map_or((Rc::from(Vec::new()), true), |root| {
            (places_of(&root, size).into(), shows_master(&root))
        });
    if cache.len() < MAX_BEHIND {
        cache.insert(name, made.clone());
    }
    made
}

fn places_of(root: &Node, size: [f64; 2]) -> Vec<Element> {
    shapes_of(root)
        .filter(|shape| shape.kids.first().and_then(placeholder).is_none())
        .filter_map(|shape| {
            Some(Element::Keep {
                at: place_of(shape, size)?,
                rot: rotation(shape),
                words: has_words(shape),
                behind: true,
            })
        })
        .take(MAX_ELEMENTS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::shapes::Geom;
    use super::*;

    const SIZE: [f64; 2] = [12_192_000.0, 6_858_000.0];

    fn sp(id: u32, geom: &str, fill: &str, ln: &str, extra: &str) -> String {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="S"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{extra}><a:off x="1219200" y="685800"/><a:ext cx="2438400" cy="1371600"/></a:xfrm>{geom}{fill}{ln}</p:spPr><p:txBody><a:bodyPr/><a:p><a:r><a:t>words</a:t></a:r></a:p></p:txBody></p:sp>"#
        )
    }

    const LINE_PATH: &str = r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#;
    const RECT: &str = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
    const OVAL: &str = r#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#;
    const RED: &str = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    const BLACK_LINE: &str =
        r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>"#;

    fn shape_tree(shapes: &str) -> String {
        format!(
            r#"<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{shapes}</p:spTree>"#
        )
    }

    const NS: &str = r#"xmlns:a="a" xmlns:p="p" xmlns:r="r""#;

    /// A deck of one slide on one layout and master, with the shapes given.
    fn deck(
        slide: &str,
        slide_attrs: &str,
        layout: &str,
        layout_attrs: &str,
        master: &str,
    ) -> Vec<u8> {
        use std::io::Write;

        let parts = [
            ("ppt/presentation.xml", format!(r#"<p:presentation {NS}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#)),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="x/slide" Target="slides/slide1.xml"/></Relationships>"#.to_owned()),
            ("ppt/slides/slide1.xml", format!(r#"<p:sld {NS}{slide_attrs}><p:cSld>{}</p:cSld></p:sld>"#, shape_tree(slide))),
            ("ppt/slides/_rels/slide1.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="x/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="x/image" Target="../media/image1.png"/></Relationships>"#.to_owned()),
            ("ppt/slideLayouts/slideLayout1.xml", format!(r#"<p:sldLayout {NS}{layout_attrs}><p:cSld>{}</p:cSld></p:sldLayout>"#, shape_tree(layout))),
            ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="x/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#.to_owned()),
            ("ppt/slideMasters/slideMaster1.xml", format!(r#"<p:sldMaster {NS}><p:cSld>{}</p:cSld></p:sldMaster>"#, shape_tree(master))),
        ];
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in parts {
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(body.as_bytes()).unwrap();
        }
        out.start_file(
            "ppt/media/image1.png",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        out.write_all(b"\x89PNG\r\n\x1a\nrest").unwrap();
        out.finish().unwrap().into_inner()
    }

    fn read(bytes: &[u8]) -> Option<SlideShapes> {
        slide_shapes(bytes, &mut |_: &str, _: &[u8]| true)
    }

    fn elements(slide: &str) -> Vec<Element> {
        let read = read(&deck(slide, "", "", "", "")).expect("a deck");
        assert_eq!(read.shown, 1);
        read.slides.into_iter().next().unwrap()
    }

    fn drawn(element: &Element) -> &Shape {
        match element {
            Element::Draw { shape, .. } => shape,
            _ => panic!("not drawn: {element:?}"),
        }
    }

    fn kept(element: &Element) -> [f64; 4] {
        match element {
            Element::Keep { at, .. } => *at,
            _ => panic!("not kept: {element:?}"),
        }
    }

    fn near(a: [f64; 4], b: [f64; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
    }

    #[test]
    fn freeforms_ovals_and_rounded_boxes_are_drawn_without_their_text() {
        let list = elements(
            &[
                sp(2, LINE_PATH, "", BLACK_LINE, ""),
                sp(3, OVAL, "", BLACK_LINE, ""),
                sp(4, r#"<a:prstGeom prst="roundRect"/>"#, RED, "", ""),
                sp(5, r#"<a:prstGeom prst="rightArrow"/>"#, RED, "", ""),
            ]
            .concat(),
        );
        assert_eq!(list.len(), 4);
        assert!(matches!(drawn(&list[0]).geom, Geom::Path { .. }));
        assert_eq!(drawn(&list[1]).geom, Geom::Ellipse);
        assert!(matches!(drawn(&list[2]).geom, Geom::Box { radius } if radius > 0.0));
        assert!(matches!(drawn(&list[3]).geom, Geom::Polygon { .. }));
        assert!(list.iter().all(|e| drawn(e).text.is_none()));
        assert!(near(drawn(&list[0]).at, [0.1, 0.1, 0.2, 0.2]));
    }

    #[test]
    fn what_quick_look_draws_well_or_wis_cannot_is_kept_by_its_place() {
        let picture_filled = r#"<a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#;
        let pattern = r#"<a:pattFill prst="pct5"><a:fgClr><a:srgbClr val="000000"/></a:fgClr><a:bgClr><a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill>"#;
        let pic = r#"<p:pic><p:nvPicPr><p:cNvPr id="9" name="P"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1219200" cy="685800"/></a:xfrm><a:prstGeom prst="rect"/></p:spPr></p:pic>"#;
        let frame = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="10" name="F"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="1219200" cy="685800"/></p:xfrm><a:graphic/></p:graphicFrame>"#;
        let group = r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="11" name="G"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm rot="5400000"><a:off x="0" y="0"/><a:ext cx="1219200" cy="685800"/><a:chOff x="0" y="0"/><a:chExt cx="1219200" cy="685800"/></a:xfrm></p:grpSpPr></p:grpSp>"#;
        let list = elements(
            &[
                sp(2, RECT, RED, BLACK_LINE, ""),
                sp(3, OVAL, picture_filled, "", ""),
                sp(4, OVAL, pattern, "", ""),
                sp(5, OVAL, "", "", ""),
                sp(6, r#"<a:prstGeom prst="cloud"/>"#, RED, "", ""),
                pic.to_owned(),
                frame.to_owned(),
                group.to_owned(),
            ]
            .concat(),
        );
        assert_eq!(list.len(), 8);
        assert!(near(kept(&list[0]), [0.1, 0.1, 0.2, 0.2]));
        for element in &list[2..5] {
            kept(element);
        }
        kept(&list[6]);
        assert_eq!(
            list[7],
            Element::Keep {
                at: [0.0, 0.0, 0.1, 0.1],
                rot: 90.0,
                words: false,
                behind: false,
            }
        );
    }

    #[test]
    fn pictures_name_the_copy_of_their_file() {
        let pic = r#"<p:pic><p:nvPicPr><p:cNvPr id="9" name="P"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/></p:blipFill><p:spPr><a:xfrm rot="5400000"><a:off x="0" y="0"/><a:ext cx="1219200" cy="685800"/></a:xfrm><a:prstGeom prst="rect"/></p:spPr></p:pic>"#;
        let filled = r#"<a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#;
        let unlinked = pic.replace("rId2", "rId9");
        let list = elements(&[pic.to_owned(), sp(3, OVAL, filled, "", ""), unlinked].concat());
        assert_eq!(
            list[0],
            Element::Picture {
                at: [0.0, 0.0, 0.1, 0.1],
                rot: 90.0,
                file: "w1.png".into(),
                size: None,
            }
        );
        assert!(matches!(&list[1], Element::Picture { file, .. } if file == "w1.png"));
        kept(&list[2]);
        let json = serde_json::to_value(&list).unwrap();
        assert_eq!(json[0]["file"], "w1.png");
        assert!(json[0].get("geom").is_none());
    }

    #[test]
    fn a_placeholder_is_kept_at_its_layout_s_place() {
        let title = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp>"#;
        let layout_title = r#"<p:sp><p:nvSpPr><p:cNvPr id="2" name="T"/><p:cNvSpPr/><p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="6096000" cy="685800"/></a:xfrm></p:spPr></p:sp>"#;
        let read = read(&deck(title, "", layout_title, "", "")).unwrap();
        assert_eq!(
            read.slides[0].len(),
            1,
            "a layout's placeholder is no shape of its own"
        );
        assert!(near(kept(&read.slides[0][0]), [0.0, 0.0, 0.5, 0.1]));
    }

    #[test]
    fn an_arrow_connector_carries_its_head() {
        let connector = r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="7" name="C"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr><a:xfrm flipV="1"><a:off x="1219200" y="685800"/><a:ext cx="0" cy="1371600"/></a:xfrm><a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom><a:ln><a:prstDash val="dash"/><a:tailEnd type="triangle"/></a:ln></p:spPr><p:style><a:lnRef idx="2"><a:srgbClr val="ED7D31"/></a:lnRef><a:fillRef idx="0"><a:srgbClr val="ED7D31"/></a:fillRef><a:effectRef idx="1"><a:srgbClr val="ED7D31"/></a:effectRef><a:fontRef idx="minor"><a:srgbClr val="000000"/></a:fontRef></p:style></p:cxnSp>"#;
        let list = elements(connector);
        let shape = drawn(&list[0]);
        assert!(shape.flip_v);
        let Geom::Path { paths } = &shape.geom else {
            panic!("a connector is a path: {:?}", shape.geom);
        };
        assert!(paths[0].d.starts_with("M0 0 L0 "), "{}", paths[0].d);
        let line = shape.line.as_ref().expect("its style's line");
        assert_eq!(line.color, "#ed7d31");
        assert_eq!(line.dash.as_deref(), Some("dash"));
        assert_eq!(line.ends.len(), 1);
        assert!(line.ends[0].filled);
        assert_eq!(shape.fill, None);
    }

    #[test]
    fn layout_and_master_shapes_follow_as_places_unless_hidden() {
        let own = sp(2, OVAL, RED, "", "");
        let layout = sp(3, RECT, RED, "", "").replace("1219200", "0");
        let master = sp(4, OVAL, RED, "", "").replace("685800", "0");
        let places = |slide_attrs: &str, layout_attrs: &str| -> Vec<Element> {
            read(&deck(&own, slide_attrs, &layout, layout_attrs, &master))
                .unwrap()
                .slides
                .remove(0)
        };
        let all = places("", "");
        assert_eq!(all.len(), 3);
        drawn(&all[0]);
        assert!(
            near(kept(&all[1]), [0.1, 0.0, 0.2, 0.2]),
            "master shapes are kept, not drawn, under the layout's"
        );
        assert!(near(kept(&all[2]), [0.0, 0.1, 0.2, 0.2]));
        assert_eq!(places("", r#" showMasterSp="0""#).len(), 2);
        assert_eq!(places(r#" showMasterSp="0""#, "").len(), 1);
    }

    #[test]
    fn a_slide_and_a_deck_list_only_so_much() {
        let many: String = (0..MAX_ELEMENTS + 20)
            .map(|i| sp(i as u32 + 2, OVAL, RED, "", ""))
            .collect();
        let list = elements(&many);
        assert_eq!(list.len(), MAX_ELEMENTS);

        let mut budget = Budget {
            shapes: 3,
            paths: DECK_PATHS,
        };
        let root = pptx::tree(&format!(
            r#"<p:sld {NS}><p:cSld>{}</p:cSld></p:sld>"#,
            shape_tree(&many)
        ))
        .unwrap();
        let theme = Theme::default();
        let made: Vec<Element> = shapes_of(&root)
            .take(5)
            .filter_map(|s| element(s, SIZE, &[], &theme, &mut budget))
            .collect();
        assert_eq!(
            made.iter()
                .filter(|e| matches!(e, Element::Draw { .. }))
                .count(),
            3
        );
        assert_eq!(made.len(), 5, "past the budget shapes are kept");

        let mut tight = Budget {
            shapes: 10,
            paths: 5,
        };
        let line = pptx::tree(&format!(
            r#"<p:sld {NS}><p:cSld>{}</p:cSld></p:sld>"#,
            shape_tree(&sp(2, LINE_PATH, "", BLACK_LINE, ""))
        ))
        .unwrap();
        let only = shapes_of(&line).next().unwrap();
        assert!(matches!(
            element(only, SIZE, &[], &theme, &mut tight),
            Some(Element::Keep { .. })
        ));
    }

    #[test]
    fn a_file_that_is_no_presentation_has_none() {
        assert_eq!(read(b"not a zip"), None);
    }

    #[test]
    fn a_drawn_shape_says_whether_it_has_text() {
        let quiet = sp(3, OVAL, RED, "", "").replace("<a:t>words</a:t>", "<a:t> </a:t>");
        let list = elements(&[sp(2, OVAL, RED, "", ""), quiet].concat());
        assert!(matches!(list[0], Element::Draw { words: true, .. }));
        assert!(matches!(list[1], Element::Draw { words: false, .. }));
        let json = serde_json::to_value(&list).unwrap();
        assert_eq!(json[0]["words"], true);
        assert!(json[1].get("words").is_none());
        let kept = elements(&sp(4, RECT, RED, "", ""));
        assert!(
            matches!(kept[0], Element::Keep { words: true, .. }),
            "text on what Quick Look draws counts too"
        );
    }

    #[test]
    fn the_renderer_reads_drawn_shapes_and_places_apart() {
        let list = elements(
            &[
                sp(2, OVAL, RED, "", ""),
                sp(3, RECT, RED, "", r#" rot="2700000""#),
            ]
            .concat(),
        );
        let json = serde_json::to_value(&list).unwrap();
        assert_eq!(json[0]["geom"]["kind"], "ellipse");
        assert_eq!(json[1]["rot"], 45.0);
        assert!(json[1].get("geom").is_none());
    }
    #[test]
    fn hidden_shapes_are_left_out() {
        let hidden = sp(2, OVAL, RED, "", "").replace(r#"name="S"/>"#, r#"name="S" hidden="1"/>"#);
        let shown = sp(3, OVAL, RED, "", "");
        let layout_hidden =
            sp(4, RECT, RED, "", "").replace(r#"name="S"/>"#, r#"name="S" hidden="true"/>"#);
        let list = read(&deck(&[hidden, shown].concat(), "", &layout_hidden, "", ""))
            .unwrap()
            .slides
            .remove(0);
        assert_eq!(list.len(), 1);
        drawn(&list[0]);
    }

    #[test]
    fn what_wis_would_draw_flat_is_left_to_quick_look() {
        let deep = r#"<a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d><a:bevelT/></a:sp3d>"#;
        let graded_line = r#"<a:ln w="12700"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs></a:gsLst></a:gradFill></a:ln>"#;
        let own_dash = r#"<a:ln w="12700"><a:solidFill><a:srgbClr val="000000"/></a:solidFill><a:custDash><a:ds d="100000" sp="100000"/></a:custDash></a:ln>"#;
        let double = r#"<a:ln w="12700" cmpd="dbl"><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln>"#;
        let shaped = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs></a:gsLst><a:path path="rect"><a:fillToRect l="50000" t="50000" r="50000" b="50000"/></a:path></a:gradFill>"#;
        let list = elements(
            &[
                sp(2, OVAL, &format!("{RED}{deep}"), "", ""),
                sp(3, OVAL, "", graded_line, ""),
                sp(4, OVAL, "", own_dash, ""),
                sp(5, OVAL, "", double, ""),
                sp(6, OVAL, shaped, "", ""),
            ]
            .concat(),
        );
        assert_eq!(list.len(), 5);
        for element in &list {
            kept(element);
        }
    }

    #[test]
    fn a_shape_far_off_the_slide_is_left_to_quick_look() {
        let far =
            sp(2, OVAL, RED, "", "").replace(r#"<a:off x="1219200""#, r#"<a:off x="999999999999""#);
        kept(&elements(&far)[0]);
    }

    /// A deck of two slides on one layout and master.
    fn two(first: &str, second: &str, layout: &str, master: &str) -> Vec<u8> {
        use std::io::Write;

        let part = |shapes: &str, root: &str| {
            format!(
                r#"<p:{root} {NS}><p:cSld>{}</p:cSld></p:{root}>"#,
                shape_tree(shapes)
            )
        };
        let to_layout = r#"<Relationships><Relationship Id="rId1" Type="x/slideLayout" Target="../slideLayouts/slideLayout1.xml"/></Relationships>"#;
        let parts = [
            ("ppt/presentation.xml", format!(r#"<p:presentation {NS}><p:sldIdLst><p:sldId id="256" r:id="rId1"/><p:sldId id="257" r:id="rId2"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#)),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="x/slide" Target="slides/slide1.xml"/><Relationship Id="rId2" Type="x/slide" Target="slides/slide2.xml"/></Relationships>"#.to_owned()),
            ("ppt/slides/slide1.xml", part(first, "sld")),
            ("ppt/slides/_rels/slide1.xml.rels", to_layout.to_owned()),
            ("ppt/slides/slide2.xml", part(second, "sld")),
            ("ppt/slides/_rels/slide2.xml.rels", to_layout.to_owned()),
            ("ppt/slideLayouts/slideLayout1.xml", part(layout, "sldLayout")),
            ("ppt/slideLayouts/_rels/slideLayout1.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="x/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#.to_owned()),
            ("ppt/slideMasters/slideMaster1.xml", part(master, "sldMaster")),
        ];
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, body) in parts {
            out.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            out.write_all(body.as_bytes()).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn slides_sharing_a_layout_both_list_its_places_master_first_and_behind() {
        let layout = sp(3, RECT, RED, "", "").replace("1219200", "0");
        let master = sp(4, RECT, RED, "", "").replace("685800", "0");
        let read = read(&two(&sp(2, OVAL, RED, "", ""), "", &layout, &master)).unwrap();
        assert_eq!(read.shown, 2);
        let behind = |list: &[Element]| -> Vec<[f64; 4]> {
            list.iter()
                .filter_map(|e| match e {
                    Element::Keep {
                        at, behind: true, ..
                    } => Some(*at),
                    _ => None,
                })
                .collect()
        };
        for list in &read.slides {
            let places = behind(list);
            assert_eq!(places.len(), 2, "{list:?}");
            assert!(
                near(places[0], [0.1, 0.0, 0.2, 0.2]),
                "the master's first: {places:?}"
            );
            assert!(near(places[1], [0.0, 0.1, 0.2, 0.2]));
        }
        assert!(
            matches!(read.slides[0][0], Element::Draw { .. }),
            "the slide's own come first"
        );
        assert_eq!(read.slides[1].len(), 2);
    }
}
