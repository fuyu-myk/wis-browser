//! Reading a PowerPoint file's parts: its shown slides, each part as a small
//! tree of elements, and the places shapes take, their own or their
//! placeholder's in the layout and master.

use std::collections::HashMap;

use super::notes::{dir_of, hidden, part, resolve, slide_order, Archive, MAX_ORDER};
use super::MAX_SLIDES;

const MAX_NODES: usize = 200_000;
const MAX_DEPTH: usize = 128;
const MAX_PLACED: usize = 64;
const MAX_LAYOUTS: usize = 32;

/// A presentation opened for reading.
pub(super) struct Presentation<'a> {
    pub file: Archive<'a>,
    /// Across and down, in EMU.
    pub size: [f64; 2],
    /// Slides the file shows.
    pub shown: usize,
    /// The first [`MAX_SLIDES`] of them, as part names.
    pub slides: Vec<String>,
}

/// The shown slides in the presentation's order, hidden ones left out as
/// Quick Look leaves them; None when the file cannot be read as a
/// presentation or lists a slide twice.
pub(super) fn open(bytes: &[u8]) -> Option<Presentation<'_>> {
    let mut file = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let presentation = part(&mut file, "ppt/presentation.xml")?;
    let size = slide_size(&presentation)?;
    let order = slide_order(&presentation);
    let mut seen = std::collections::HashSet::new();
    if order.len() > MAX_ORDER || !order.iter().all(|id| seen.insert(id.as_str())) {
        return None;
    }

    let links: HashMap<String, String> =
        links(&part(&mut file, "ppt/_rels/presentation.xml.rels")?)
            .into_iter()
            .map(|link| (link.id, link.target))
            .collect();
    let mut shown = 0;
    let mut slides = Vec::new();
    for id in order {
        let Some(target) = links.get(&id) else {
            continue;
        };
        let slide = resolve("ppt/", target);
        if part(&mut file, &slide).as_deref().is_some_and(hidden) {
            continue;
        }

        shown += 1;
        if slides.len() < MAX_SLIDES {
            slides.push(slide);
        }
    }

    Some(Presentation {
        file,
        size,
        shown,
        slides,
    })
}

/// A part's top-level shapes, `unwrapped`.
pub(super) fn top_shapes(root: &Node) -> Vec<&Node> {
    root.first(&|n| n.name == "spTree")
        .map_or_else(Vec::new, |tree| unwrapped(&tree.kids))
}

/// Nodes with each compatibility wrapper standing for its fallback, which
/// Quick Look draws when it lacks what the choice needs, or for its first
/// choice when it has no fallback.
pub(super) fn unwrapped(kids: &[Node]) -> Vec<&Node> {
    kids.iter()
        .flat_map(|kid| {
            if kid.name != "AlternateContent" {
                return vec![kid];
            }
            kid.kid("Fallback")
                .or_else(|| kid.kid("Choice"))
                .map(|wrapped| wrapped.kids.iter().collect())
                .unwrap_or_default()
        })
        .collect()
}

/// A shape's own place as fractions of the slide.
pub(super) fn place_of(shape: &Node, size: [f64; 2]) -> Option<[f64; 4]> {
    let xfrm = shape
        .kid("xfrm")
        .or_else(|| shape.kid("spPr").and_then(|p| p.kid("xfrm")))
        .or_else(|| shape.kid("grpSpPr").and_then(|p| p.kid("xfrm")))?;
    let number = |node: Option<&Node>, name: &str| -> Option<f64> {
        let value: f64 = node?.attr(name)?.parse().ok()?;
        value.is_finite().then_some(value)
    };
    let (off, ext) = (xfrm.kid("off"), xfrm.kid("ext"));
    Some([
        number(off, "x")? / size[0],
        number(off, "y")? / size[1],
        number(ext, "cx")? / size[0],
        number(ext, "cy")? / size[1],
    ])
}

/// A placeholder's kind and index, from a part's non-visual properties.
pub(super) fn placeholder(names: &Node) -> Option<(String, Option<String>)> {
    let ph = names.first(&|n| n.name == "ph")?;
    Some((
        ph.attr("type").unwrap_or("obj").to_owned(),
        ph.attr("idx").map(str::to_owned),
    ))
}

/// A placeholder's place in a layout or master.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Placed {
    pub kind: String,
    pub index: Option<String>,
    pub at: [f64; 4],
}

fn family(kind: &str) -> &str {
    match kind {
        "ctrTitle" => "title",
        "body" => "obj",
        other => other,
    }
}

fn same_kind(a: &str, b: &str) -> bool {
    family(a) == family(b)
}

/// The place a placeholder inherits: by index first, then by kind.
pub(super) fn find_place(
    inherited: &[Placed],
    kind: &str,
    index: Option<&str>,
) -> Option<[f64; 4]> {
    index
        .and_then(|index| inherited.iter().find(|p| p.index.as_deref() == Some(index)))
        .or_else(|| inherited.iter().find(|p| same_kind(&p.kind, kind)))
        .map(|p| p.at)
}

/// A slide's layout and master, as part names.
pub(super) fn layouts(file: &mut Archive, slide: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = slide.to_owned();
    for kind in ["/slideLayout", "/slideMaster"] {
        let Some(name) = from.rsplit('/').next() else {
            break;
        };
        let Some(rels) = part(file, &format!("{}_rels/{name}.rels", dir_of(&from))) else {
            break;
        };
        let Some(link) = links(&rels).into_iter().find(|l| l.kind.ends_with(kind)) else {
            break;
        };
        from = resolve(dir_of(&from), &link.target);
        out.push(from.clone());
    }
    out
}

/// A part's relationships: id to the part each names.
pub(super) fn relations(file: &mut Archive, from: &str) -> HashMap<String, String> {
    let Some(name) = from.rsplit('/').next() else {
        return HashMap::new();
    };
    let Some(rels) = part(file, &format!("{}_rels/{name}.rels", dir_of(from))) else {
        return HashMap::new();
    };
    links(&rels)
        .into_iter()
        .map(|link| (link.id, resolve(dir_of(from), &link.target)))
        .collect()
}

/// The theme a master uses, as a part name.
pub(super) fn theme_part(file: &mut Archive, master: &str) -> Option<String> {
    let name = master.rsplit('/').next()?;
    let rels = part(file, &format!("{}_rels/{name}.rels", dir_of(master)))?;
    let link = links(&rels)
        .into_iter()
        .find(|l| l.kind.ends_with("/theme"))?;
    Some(resolve(dir_of(master), &link.target))
}

/// What `read` makes of each of a slide's layout and master, kept by part
/// for the slides that share them.
pub(super) fn from_layouts<T: Clone>(
    file: &mut Archive,
    slide: &str,
    cache: &mut HashMap<String, Vec<T>>,
    read: impl Fn(&Node) -> Vec<T>,
) -> Vec<T> {
    let mut out = Vec::new();
    for layout in layouts(file, slide) {
        match cache.get(&layout) {
            Some(kept) => out.extend(kept.iter().cloned()),
            None => {
                let made = part(file, &layout)
                    .and_then(|xml| tree(&xml))
                    .map(|root| read(&root))
                    .unwrap_or_default();
                out.extend(made.iter().cloned());
                if cache.len() < MAX_LAYOUTS {
                    cache.insert(layout, made);
                }
            }
        }
    }
    out
}

/// The placeholders of a slide's layout, then of its master.
pub(super) fn inherited(
    file: &mut Archive,
    slide: &str,
    size: [f64; 2],
    cache: &mut HashMap<String, Vec<Placed>>,
) -> Vec<Placed> {
    from_layouts(file, slide, cache, |root| placed(root, size))
}

fn placed(root: &Node, size: [f64; 2]) -> Vec<Placed> {
    let Some(tree) = root.first(&|n| n.name == "spTree") else {
        return Vec::new();
    };
    tree.kids
        .iter()
        .filter_map(|shape| {
            let (kind, index) = placeholder(shape.kids.first()?)?;
            Some(Placed {
                kind,
                index,
                at: place_of(shape, size)?,
            })
        })
        .take(MAX_PLACED)
        .collect()
}

fn slide_size(presentation: &str) -> Option<[f64; 2]> {
    let root = tree(presentation)?;
    let size = root.first(&|n| n.name == "sldSz")?;
    let side = |name: &str| -> Option<f64> {
        let value: f64 = size.attr(name)?.parse().ok()?;
        (value.is_finite() && value > 0.0).then_some(value)
    };
    Some([side("cx")?, side("cy")?])
}

struct Link {
    id: String,
    kind: String,
    target: String,
}

fn links(xml: &str) -> Vec<Link> {
    let Some(root) = tree(xml) else {
        return Vec::new();
    };
    root.all(&|n| n.name == "Relationship")
        .into_iter()
        .filter_map(|r| {
            Some(Link {
                id: r.attr("Id")?.to_owned(),
                kind: r.attr("Type")?.to_owned(),
                target: r.attr("Target")?.to_owned(),
            })
        })
        .collect()
}

/// An element by its local name, with its attributes by local name, its
/// children, and the text of a `t` or `instrText`.
#[derive(Debug, Default)]
pub(super) struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
    pub text: String,
}

impl Node {
    pub(super) fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub(super) fn kid(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|kid| kid.name == name)
    }

    pub(super) fn named(&self, name: &str) -> Vec<&Node> {
        self.kids.iter().filter(|kid| kid.name == name).collect()
    }

    /// The first node here or below that `wanted` picks, depth first.
    pub(super) fn first(&self, wanted: &dyn Fn(&Node) -> bool) -> Option<&Node> {
        if wanted(self) {
            return Some(self);
        }
        self.kids.iter().find_map(|kid| kid.first(wanted))
    }

    /// Every node here or below that `wanted` picks, in document order.
    pub(super) fn all(&self, wanted: &dyn Fn(&Node) -> bool) -> Vec<&Node> {
        let mut out = Vec::new();
        let mut pending = vec![self];
        while let Some(node) = pending.pop() {
            if wanted(node) {
                out.push(node);
            }
            pending.extend(node.kids.iter().rev());
        }
        out
    }
}

fn node_of(element: &quick_xml::events::BytesStart) -> Node {
    let attrs = element
        .attributes()
        .with_checks(false)
        .flatten()
        .filter_map(|a| {
            let key = a.key.local_name().as_ref().to_owned();
            let value = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()?
                .into_owned();
            Some((key, value))
        })
        .collect();
    Node {
        name: element.local_name().as_ref().to_owned(),
        attrs,
        ..Node::default()
    }
}

fn keeps_text(node: &Node) -> bool {
    node.name == "t" || node.name == "instrText"
}

/// A part as a tree, or None when it is broken or too big.
pub(super) fn tree(xml: &str) -> Option<Node> {
    use quick_xml::events::Event;

    let mut reader = quick_xml::Reader::from_str(xml);
    let mut stack = vec![Node::default()];
    let mut count = 0;
    loop {
        let event = reader.read_event().ok()?;
        if matches!(event, Event::Start(_) | Event::Empty(_)) {
            count += 1;
            if count > MAX_NODES || stack.len() > MAX_DEPTH {
                return None;
            }
        }

        match event {
            Event::Start(e) => stack.push(node_of(&e)),
            Event::Empty(e) => stack.last_mut()?.kids.push(node_of(&e)),
            Event::End(_) => {
                let done = stack.pop()?;
                stack.last_mut()?.kids.push(done);
            }
            Event::Text(text) if stack.last().is_some_and(keeps_text) => {
                stack.last_mut()?.text.push_str(&text.xml10_content());
            }
            Event::GeneralRef(entity) if stack.last().is_some_and(keeps_text) => {
                let resolved = match entity.resolve_char_ref() {
                    Ok(Some(c)) => Some(c.to_string()),
                    _ => quick_xml::escape::resolve_predefined_entity(&entity).map(str::to_owned),
                };
                stack
                    .last_mut()?
                    .text
                    .push_str(&resolved.unwrap_or_default());
            }
            Event::Eof => break,
            _ => {}
        }
    }

    (stack.len() == 1).then(|| stack.pop()).flatten()
}
