//! Shapes rendering: its place, outline, fill, geometry and text, read
//! from DrawingML with its theme. Places are fractions of the slide;
//! type, lines, corners and insets are fractions of its width.

use serde::Serialize;

use super::outline::{self, end_of, ends, freeform, Outline, PathPiece, LEAST_END_WIDTH, UNITS};
use super::pptx::Node;
use super::theme::{Rgba, Theme};

/// Characters of text the shapes of one drawing may carry.
pub(super) const MAX_TEXT: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Shape {
    pub at: [f64; 4],
    /// Degrees clockwise.
    #[serde(skip_serializing_if = "is_zero")]
    pub rot: f64,
    #[serde(rename = "flipH", skip_serializing_if = "std::ops::Not::not")]
    pub flip_h: bool,
    #[serde(rename = "flipV", skip_serializing_if = "std::ops::Not::not")]
    pub flip_v: bool,
    pub geom: Geom,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<Fill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Text>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum Geom {
    /// Corners rounded by `radius`.
    Box {
        radius: f64,
    },
    Ellipse,
    /// Corners as fractions of the shape's box.
    Polygon {
        points: Vec<[f64; 2]>,
    },
    /// Freeform and connector paths, in thousandths of the slide's width
    /// from the shape's corner.
    Path {
        paths: Vec<PathPiece>,
    },
    /// A shape this cannot draw: only its text is.
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum Fill {
    Solid {
        color: String,
    },
    /// A CSS angle, and stops as a share of the way and a colour.
    Linear {
        angle: f64,
        stops: Vec<(f64, String)>,
    },
    /// From the middle out.
    Radial {
        stops: Vec<(f64, String)>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Line {
    pub color: String,
    pub width: f64,
    /// `dash` or `sysDot`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash: Option<String>,
    /// `round` or `square`; flat when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cap: Option<String>,
    /// `round` or `bevel`; mitred when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<String>,
    /// Arrowheads, etc.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ends: Vec<PathPiece>,
    /// How far the largest end reaches across, in thousandths of the
    /// slide's width.
    #[serde(skip_serializing_if = "is_zero")]
    pub reach: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Text {
    pub at: [f64; 4],
    /// Degrees clockwise: the shape's turn and the text's own.
    #[serde(skip_serializing_if = "is_zero")]
    pub rot: f64,
    /// Left, top, right, bottom.
    pub insets: [f64; 4],
    /// `t`, `ctr` or `b`.
    pub anchor: String,
    pub paras: Vec<Para>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Para {
    /// `left`, `center`, `right` or `justify`.
    pub align: String,
    /// Line height as a multiple of the type's size.
    pub line: f64,
    /// Space before and after, as a multiple of the type's size.
    pub before: f64,
    pub after: f64,
    pub runs: Vec<Run>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Run {
    pub text: String,
    pub size: f64,
    pub color: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bold: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub italic: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub underline: bool,
}

fn is_zero(n: &f64) -> bool {
    *n == 0.0
}

/// Where a drawing's shapes go: its frame on the slide, in EMU.
pub(super) struct Place {
    pub frame: [f64; 4],
    pub size: [f64; 2],
}

impl Place {
    /// A box in the drawing, EMU from the frame's corner, as fractions of the slide.
    pub fn at(&self, [x, y, w, h]: [f64; 4]) -> [f64; 4] {
        [
            (self.frame[0] + x) / self.size[0],
            (self.frame[1] + y) / self.size[1],
            w / self.size[0],
            h / self.size[1],
        ]
    }

    /// A length in EMU as a fraction of the slide's width.
    pub fn across(&self, emu: f64) -> f64 {
        emu / self.size[0]
    }
}
pub(super) fn number(text: &str) -> Option<f64> {
    let value: f64 = text.parse().ok()?;
    value.is_finite().then_some(value)
}

/// An offset and extent in EMU, from an element holding `a:off` and `a:ext`.
fn rect_of(holder: &Node) -> Option<[f64; 4]> {
    let (off, ext) = (holder.kid("off")?, holder.kid("ext")?);
    Some([
        number(off.attr("x")?)?,
        number(off.attr("y")?)?,
        number(ext.attr("cx")?)?.max(0.0),
        number(ext.attr("cy")?)?.max(0.0),
    ])
}

/// A style reference that gives something: index 0 gives nothing.
fn used(reference: Option<&Node>) -> Option<&Node> {
    reference.filter(|r| r.attr("idx").and_then(number).is_some_and(|i| i > 0.0))
}

pub(super) fn shape_of(sp: &Node, place: &Place, theme: &Theme, room: &mut usize) -> Option<Shape> {
    let props = sp.kid("spPr")?;
    let xfrm = props.kid("xfrm")?;
    let bounds = rect_of(xfrm)?;
    let rot = xfrm
        .attr("rot")
        .and_then(number)
        .map_or(0.0, |r| r / 60_000.0);
    let flip = |name| xfrm.attr(name).is_some_and(|v| v == "1" || v == "true");
    let style = |name| sp.kid("style").and_then(|s| s.kid(name));
    let fill = match fill_of(props, theme) {
        Some(explicit) => explicit,
        None => used(style("fillRef"))
            .and_then(|r| theme.color(r))
            .map(|c| Fill::Solid { color: c.css() }),
    };
    let mut line = line_of(props, used(style("lnRef")), place, theme);
    let geom = match geom_of(props, bounds, place) {
        Shaped::Plain(geom) => geom,
        Shaped::Outlines(mut outlines) => {
            if let (Some(line), Some(ln)) = (line.as_mut(), props.kid("ln")) {
                (line.ends, line.reach) = ends(
                    &mut outlines,
                    end_of(ln.kid("headEnd")),
                    end_of(ln.kid("tailEnd")),
                    line.width * UNITS,
                    place.across(LEAST_END_WIDTH) * UNITS,
                );
            }
            Geom::Path {
                paths: outlines.iter().map(Outline::piece).collect(),
            }
        }
    };
    let text = sp
        .kid("txBody")
        .and_then(|body| text_of(sp, body, bounds, rot, style("fontRef"), place, theme, room));
    Some(Shape {
        at: place.at(bounds),
        rot: xfrm
            .attr("rot")
            .and_then(number)
            .map_or(0.0, |r| r / 60_000.0),
        flip_h: flip("flipH"),
        flip_v: flip("flipV"),
        geom,
        fill,
        line,
        text,
    })
}

/// The fill a shape gives itself; None when it leaves it to its style.
fn fill_of(props: &Node, theme: &Theme) -> Option<Option<Fill>> {
    props.kids.iter().find_map(|kid| match kid.name.as_str() {
        "noFill" | "blipFill" | "grpFill" => Some(None),
        "solidFill" | "pattFill" => {
            let holder = if kid.name == "pattFill" {
                kid.kid("fgClr")?
            } else {
                kid
            };
            Some(theme.color(holder).map(|c| Fill::Solid { color: c.css() }))
        }
        "gradFill" => Some(gradient(kid, theme)),
        _ => None,
    })
}

fn gradient(grad: &Node, theme: &Theme) -> Option<Fill> {
    let mut stops: Vec<(f64, String)> = grad
        .kid("gsLst")?
        .named("gs")
        .into_iter()
        .filter_map(|gs| Some((number(gs.attr("pos")?)? / 100_000.0, theme.color(gs)?.css())))
        .collect();
    if stops.is_empty() {
        return None;
    }

    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    if grad.kid("path").is_some() {
        return Some(Fill::Radial { stops });
    }

    let ang = grad
        .kid("lin")
        .and_then(|l| l.attr("ang"))
        .and_then(number)
        .unwrap_or(0.0);
    Some(Fill::Linear {
        angle: ang / 60_000.0 + 90.0,
        stops,
    })
}

/// The widest line PowerPoint draws, in EMU (1,584 points).
const MAX_LINE: f64 = 20_116_800.0;

/// Widths a style's line reference gives, by its index.
const STYLE_LINES: [f64; 4] = [0.0, 9_525.0, 25_400.0, 38_100.0];

fn line_of(props: &Node, reference: Option<&Node>, place: &Place, theme: &Theme) -> Option<Line> {
    let from_style = |width: Option<f64>| {
        let reference = reference?;
        let index = reference
            .attr("idx")
            .and_then(number)
            .unwrap_or(0.0)
            .clamp(0.0, 3.0) as usize;
        Some(Line {
            color: theme.color(reference)?.css(),
            width: place.across(width.unwrap_or(STYLE_LINES[index])),
            dash: None,
            cap: None,
            join: None,
            ends: Vec::new(),
            reach: 0.0,
        })
    };
    let Some(ln) = props.kid("ln") else {
        return from_style(None);
    };
    let width = ln
        .attr("w")
        .and_then(number)
        .map(|w| w.clamp(0.0, MAX_LINE));
    let line = match ln
        .kids
        .iter()
        .find(|k| matches!(k.name.as_str(), "noFill" | "solidFill" | "gradFill"))
    {
        Some(fill) if fill.name == "noFill" => None,
        Some(fill) => {
            let holder = if fill.name == "gradFill" {
                fill.kid("gsLst")?.kid("gs")?
            } else {
                fill
            };
            Some(Line {
                color: theme.color(holder)?.css(),
                width: place.across(width.unwrap_or(12_700.0)),
                dash: None,
                cap: None,
                join: None,
                ends: Vec::new(),
                reach: 0.0,
            })
        }
        None => from_style(width),
    }?;
    Some(Line {
        dash: ln
            .kid("prstDash")
            .and_then(|d| d.attr("val"))
            .filter(|v| DASHES.contains(v))
            .map(str::to_owned),
        cap: match ln.attr("cap") {
            Some("rnd") => Some("round".to_owned()),
            Some("sq") => Some("square".to_owned()),
            _ => None,
        },
        join: ["round", "bevel"]
            .into_iter()
            .find(|j| ln.kid(j).is_some())
            .map(str::to_owned),
        ..line
    })
}

/// Preset dashes the renderer knows; solid lines leave the dash out.
const DASHES: [&str; 10] = [
    "dot",
    "dash",
    "lgDash",
    "dashDot",
    "lgDashDot",
    "lgDashDotDot",
    "sysDash",
    "sysDot",
    "sysDashDot",
    "sysDashDotDot",
];

/// A shape's geometry as drawn, or as outlines its line's ends still go on.
enum Shaped {
    Plain(Geom),
    Outlines(Vec<Outline>),
}

/// The furthest a preset's adjustment reaches, in shares of its box.
const MAX_ADJUST: f64 = 10.0;

pub(super) fn adjust(geom: &Node, name: &str, default: f64) -> f64 {
    (geom
        .kid("avLst")
        .and_then(|list| {
            list.named("gd")
                .into_iter()
                .find(|gd| gd.attr("name") == Some(name))
        })
        .and_then(|gd| gd.attr("fmla")?.strip_prefix("val ").and_then(number))
        .unwrap_or(default)
        / 100_000.0)
        .clamp(-MAX_ADJUST, MAX_ADJUST)
}

fn geom_of(props: &Node, [_, _, w, h]: [f64; 4], place: &Place) -> Shaped {
    let units = [place.across(w) * UNITS, place.across(h) * UNITS];
    if let Some(custom) = props.kid("custGeom") {
        let outlines = freeform(custom, units);
        return if outlines.is_empty() {
            Shaped::Plain(Geom::None)
        } else {
            Shaped::Outlines(outlines)
        };
    }

    let Some(geom) = props.kid("prstGeom") else {
        return Shaped::Plain(Geom::Box { radius: 0.0 });
    };
    let prst = geom.attr("prst").unwrap_or("rect");
    if let Some(outlines) = outline::connector(prst, geom, units) {
        return Shaped::Outlines(outlines);
    }
    Shaped::Plain(preset(geom, prst, [w, h], place))
}

fn preset(geom: &Node, prst: &str, [w, h]: [f64; 2], place: &Place) -> Geom {
    let short = w.min(h);
    let (x, y) = (
        |share: f64| if w > 0.0 { short * share / w } else { 0.0 },
        |share: f64| if h > 0.0 { short * share / h } else { 0.0 },
    );
    let polygon = |points: Vec<[f64; 2]>| Geom::Polygon { points };
    match prst {
        "ellipse" => Geom::Ellipse,
        "roundRect" => Geom::Box {
            radius: place.across(short * adjust(geom, "adj", 16_667.0)),
        },
        "chevron" => {
            let a = x(adjust(geom, "adj", 50_000.0)).min(1.0);
            polygon(vec![
                [0.0, 0.0],
                [1.0 - a, 0.0],
                [1.0, 0.5],
                [1.0 - a, 1.0],
                [0.0, 1.0],
                [a, 0.5],
            ])
        }
        "homePlate" => {
            let a = x(adjust(geom, "adj", 50_000.0)).min(1.0);
            polygon(vec![
                [0.0, 0.0],
                [1.0 - a, 0.0],
                [1.0, 0.5],
                [1.0 - a, 1.0],
                [0.0, 1.0],
            ])
        }
        prst @ ("rightArrow" | "leftArrow") => {
            let half = adjust(geom, "adj1", 50_000.0) / 2.0;
            let head = 1.0 - x(adjust(geom, "adj2", 50_000.0)).min(1.0);
            let points = vec![
                [0.0, 0.5 - half],
                [head, 0.5 - half],
                [head, 0.0],
                [1.0, 0.5],
                [head, 1.0],
                [head, 0.5 + half],
                [0.0, 0.5 + half],
            ];
            let flip = prst == "leftArrow";
            polygon(
                points
                    .into_iter()
                    .map(|[px, py]| [if flip { 1.0 - px } else { px }, py])
                    .collect(),
            )
        }
        prst @ ("downArrow" | "upArrow") => {
            let half = adjust(geom, "adj1", 50_000.0) / 2.0;
            let head = 1.0 - y(adjust(geom, "adj2", 50_000.0)).min(1.0);
            let points = vec![
                [0.5 - half, 0.0],
                [0.5 - half, head],
                [0.0, head],
                [0.5, 1.0],
                [1.0, head],
                [0.5 + half, head],
                [0.5 + half, 0.0],
            ];
            let flip = prst == "upArrow";
            polygon(
                points
                    .into_iter()
                    .map(|[px, py]| [px, if flip { 1.0 - py } else { py }])
                    .collect(),
            )
        }
        "triangle" => polygon(vec![
            [adjust(geom, "adj", 50_000.0), 0.0],
            [1.0, 1.0],
            [0.0, 1.0],
        ]),
        "rtTriangle" => polygon(vec![[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]]),
        "diamond" => polygon(vec![[0.5, 0.0], [1.0, 0.5], [0.5, 1.0], [0.0, 0.5]]),
        "pentagon" => polygon(vec![
            [0.5, 0.0],
            [1.0, 0.382],
            [0.809, 1.0],
            [0.191, 1.0],
            [0.0, 0.382],
        ]),
        "hexagon" => {
            let a = x(adjust(geom, "adj", 25_000.0)).min(0.5);
            polygon(vec![
                [a, 0.0],
                [1.0 - a, 0.0],
                [1.0, 0.5],
                [1.0 - a, 1.0],
                [a, 1.0],
                [0.0, 0.5],
            ])
        }
        "parallelogram" => {
            let a = x(adjust(geom, "adj", 25_000.0)).min(1.0);
            polygon(vec![[a, 0.0], [1.0, 0.0], [1.0 - a, 1.0], [0.0, 1.0]])
        }
        "rect" | "flowChartProcess" | "snip1Rect" | "frame" => Geom::Box { radius: 0.0 },
        _ => Geom::None,
    }
}

#[allow(clippy::too_many_arguments)]
fn text_of(
    sp: &Node,
    body: &Node,
    bounds: [f64; 4],
    turn: f64,
    font_ref: Option<&Node>,
    place: &Place,
    theme: &Theme,
    room: &mut usize,
) -> Option<Text> {
    let props = body.kid("bodyPr");
    let inset = |name, default: f64| {
        place.across(
            props
                .and_then(|b| b.attr(name))
                .and_then(number)
                .unwrap_or(default),
        )
    };
    let anchor = props
        .and_then(|b| b.attr("anchor"))
        .filter(|a| matches!(*a, "ctr" | "b"))
        .unwrap_or("t");
    let color = font_ref
        .and_then(|r| theme.color(r))
        .or_else(|| theme.named("tx1"))
        .unwrap_or(Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        });
    let font = match font_ref.and_then(|r| r.attr("idx")) {
        Some("major") => theme.major.clone(),
        _ => theme.minor.clone(),
    };
    let mut paras: Vec<Para> = Vec::new();
    for p in body.named("p") {
        if *room == 0 {
            break;
        }
        *room -= 1;
        paras.push(para_of(p, color, font.as_deref(), place, theme, room));
    }

    if paras
        .iter()
        .all(|p| p.runs.iter().all(|r| r.text.trim().is_empty()))
    {
        return None;
    }

    let frame = sp.kid("txXfrm");
    let at = frame.and_then(rect_of).unwrap_or(bounds);
    let own = frame
        .and_then(|f| f.attr("rot"))
        .and_then(number)
        .map_or(0.0, |r| r / 60_000.0);
    Some(Text {
        at: place.at(at),
        rot: turn + own,
        insets: [
            inset("lIns", 91_440.0),
            inset("tIns", 45_720.0),
            inset("rIns", 91_440.0),
            inset("bIns", 45_720.0),
        ],
        anchor: anchor.to_owned(),
        paras,
    })
}

fn para_of(
    p: &Node,
    color: Rgba,
    font: Option<&str>,
    place: &Place,
    theme: &Theme,
    room: &mut usize,
) -> Para {
    let props = p.kid("pPr");
    let align = match props.and_then(|pp| pp.attr("algn")) {
        Some("ctr") => "center",
        Some("r") => "right",
        Some("just" | "dist") => "justify",
        _ => "left",
    };
    let pct = |name: &str| {
        props
            .and_then(|pp| pp.kid(name))
            .and_then(|spacing| spacing.kid("spcPct"))
            .and_then(|pct| pct.attr("val"))
            .and_then(number)
            .map(|v| v / 100_000.0)
    };

    let mut runs: Vec<Run> = Vec::new();
    for kid in &p.kids {
        if *room == 0 {
            break;
        }

        let (props, text) = match kid.name.as_str() {
            "r" | "fld" => (kid.kid("rPr"), kid.kid("t").map_or("", |t| t.text.as_str())),
            "br" => (kid.kid("rPr"), "\n"),
            _ => continue,
        };
        let text: String = text.chars().take(*room).collect();
        *room = room.saturating_sub(text.chars().count().max(1));

        runs.push(run_of(props, text, color, font, place, theme));
    }

    Para {
        align: align.to_owned(),
        line: pct("lnSpc").unwrap_or(1.0),
        before: pct("spcBef").unwrap_or(0.0),
        after: pct("spcAft").unwrap_or(0.0),
        runs,
    }
}

fn run_of(
    props: Option<&Node>,
    text: String,
    color: Rgba,
    font: Option<&str>,
    place: &Place,
    theme: &Theme,
) -> Run {
    let flag = |name| {
        props
            .and_then(|p| p.attr(name))
            .is_some_and(|v| v == "1" || v == "true")
    };
    let points = props
        .and_then(|p| p.attr("sz"))
        .and_then(number)
        .map_or(18.0, |sz| sz / 100.0);
    let color = props
        .and_then(|p| p.kid("solidFill"))
        .and_then(|fill| theme.color(fill))
        .unwrap_or(color);
    let typeface = props
        .and_then(|p| p.kid("latin"))
        .and_then(|latin| latin.attr("typeface"))
        .and_then(|t| theme.font(t))
        .or_else(|| font.map(str::to_owned));
    Run {
        text,
        size: place.across(points * 12_700.0),
        color: color.css(),
        font: typeface,
        bold: flag("b"),
        italic: flag("i"),
        underline: props.and_then(|p| p.attr("u")).is_some_and(|u| u != "none"),
    }
}
