//! Outlines: freeform and connector paths, and the ends a line may carry.
//! Paths are in thousandths of the slide's width from the shape's corner.

use serde::Serialize;

use super::pptx::Node;
use super::shapes::{adjust, number};

/// Units across the slide's width.
pub(super) const UNITS: f64 = 1_000.0;
/// The line width, in EMU, below which ends stop shrinking.
pub(super) const LEAST_END_WIDTH: f64 = 25_400.0;
/// How far from the shape's corner a point may lie, in units.
pub(super) const REACH: f64 = 10_000.0;
/// Paths one freeform keeps.
const MAX_PATHS: usize = 16;
/// Commands of one path.
const MAX_COMMANDS: usize = 2_000;

type Point = [f64; 2];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct PathPiece {
    /// SVG path data.
    pub d: String,
    pub filled: bool,
    /// Whether the line goes round it.
    #[serde(skip_serializing_if = "is_true")]
    pub stroked: bool,
}

fn is_true(b: &bool) -> bool {
    *b
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Quad(Point, Point),
    /// An arc of the ellipse with `radii`, from angle `start` round by
    /// `sweep` (radians, clockwise on the slide), at most half a turn.
    Arc {
        radii: Point,
        start: f64,
        sweep: f64,
        to: Point,
    },
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Outline {
    steps: Vec<Step>,
    filled: bool,
    stroked: bool,
}

/// One end of a line: its kind and its width and length as multiples of
/// the line's width.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct End {
    kind: EndKind,
    wide: f64,
    long: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum EndKind {
    Triangle,
    Stealth,
    Diamond,
    Oval,
    Arrow,
}

/// A freeform's paths in a box `size` units across and down; none when any
/// path cannot be read, as when its points name guides.
pub(super) fn freeform(custom: &Node, size: Point) -> Vec<Outline> {
    let paths: Option<Vec<Outline>> = custom
        .kid("pathLst")
        .map(|list| list.named("path"))
        .unwrap_or_default()
        .into_iter()
        .take(MAX_PATHS)
        .map(|path| traced(path, size))
        .collect();
    paths
        .unwrap_or_default()
        .into_iter()
        .filter(|o| !o.steps.is_empty())
        .collect()
}

/// A path's steps, or `None` when a step cannot be read.
fn traced(path: &Node, [across, down]: Point) -> Option<Outline> {
    let (w, h) = (
        path.attr("w").and_then(number)?,
        path.attr("h").and_then(number)?,
    );
    if w < 0.0 || h < 0.0 {
        return None;
    }

    let scale = |span: f64, length: f64| if length > 0.0 { span / length } else { 0.0 };
    let (sx, sy) = (scale(across, w), scale(down, h));
    let near = |v: f64| v.clamp(-REACH, REACH);
    let along = |v: f64, length: f64, s: f64| (length > 0.0 || v == 0.0).then(|| near(v * s));
    let point = |pt: &Node| -> Option<Point> {
        Some([
            along(number(pt.attr("x")?)?, w, sx)?,
            along(number(pt.attr("y")?)?, h, sy)?,
        ])
    };
    let mut steps = Vec::new();
    let (mut at, mut begun) = ([0.0, 0.0], [0.0, 0.0]);
    for command in path.kids.iter().take(MAX_COMMANDS) {
        let points = command
            .named("pt")
            .into_iter()
            .map(point)
            .collect::<Option<Vec<Point>>>()?;
        let made = match (command.name.as_str(), points.as_slice()) {
            ("moveTo", [p, ..]) => vec![Step::Move(*p)],
            ("lnTo", [p, ..]) => vec![Step::Line(*p)],
            ("cubicBezTo", [a, b, c]) => vec![Step::Cubic(*a, *b, *c)],
            ("quadBezTo", [a, b]) => vec![Step::Quad(*a, *b)],
            ("arcTo", _) => {
                let attr = |name| command.attr(name).and_then(number);
                let radii = [
                    (attr("wR")? * sx).abs().min(REACH),
                    (attr("hR")? * sy).abs().min(REACH),
                ];
                let start = (attr("stAng")? / 60_000.0).to_radians();
                let sweep = (attr("swAng")? / 60_000.0)
                    .clamp(-360.0, 360.0)
                    .to_radians();
                arcs(at, radii, start, sweep)
            }
            ("close", _) => vec![Step::Close],
            _ => return None,
        };
        for step in made {
            if steps.is_empty() && !matches!(step, Step::Move(_)) {
                steps.push(Step::Move(at));
            }
            match step {
                Step::Move(p) => (at, begun) = (p, p),
                Step::Close => at = begun,
                _ => at = step.end().unwrap_or(at),
            }

            steps.push(step);
        }
    }

    Some(Outline {
        steps,
        filled: path.attr("fill") != Some("none"),
        stroked: !matches!(path.attr("stroke"), Some("0" | "false")),
    })
}

/// An arc from `at`, cut into pieces of at most half a turn.
fn arcs(at: Point, radii: Point, start: f64, sweep: f64) -> Vec<Step> {
    let centre = [
        at[0] - radii[0] * start.cos(),
        at[1] - radii[1] * start.sin(),
    ];
    let pieces = if sweep.abs() > std::f64::consts::PI {
        2
    } else {
        1
    };
    let each = sweep / f64::from(pieces);
    (0..pieces)
        .map(|i| {
            let from = start + each * f64::from(i);
            let to = from + each;
            Step::Arc {
                radii,
                start: from,
                sweep: each,
                to: [
                    centre[0] + radii[0] * to.cos(),
                    centre[1] + radii[1] * to.sin(),
                ],
            }
        })
        .collect()
}

/// The path of a connector or line preset, in a box `size` units across and
/// down; `None` for any other preset.
pub(super) fn connector(prst: &str, geom: &Node, [w, h]: Point) -> Option<Vec<Outline>> {
    let x = (w * adjust(geom, "adj1", 50_000.0)).clamp(-REACH, REACH);
    let steps = match prst {
        "line" | "straightConnector1" => vec![Step::Move([0.0, 0.0]), Step::Line([w, h])],
        "bentConnector2" => vec![
            Step::Move([0.0, 0.0]),
            Step::Line([w, 0.0]),
            Step::Line([w, h]),
        ],
        "bentConnector3" => vec![
            Step::Move([0.0, 0.0]),
            Step::Line([x, 0.0]),
            Step::Line([x, h]),
            Step::Line([w, h]),
        ],
        "curvedConnector3" => vec![
            Step::Move([0.0, 0.0]),
            Step::Cubic([x / 2.0, 0.0], [x, h / 4.0], [x, h / 2.0]),
            Step::Cubic([x, h * 3.0 / 4.0], [(w + x) / 2.0, h], [w, h]),
        ],
        _ => return None,
    };
    Some(vec![Outline {
        steps,
        filled: false,
        stroked: true,
    }])
}

/// The end an `a:headEnd` or `a:tailEnd` asks for, if any.
pub(super) fn end_of(node: Option<&Node>) -> Option<End> {
    let node = node?;
    let kind = match node.attr("type")? {
        "triangle" => EndKind::Triangle,
        "stealth" => EndKind::Stealth,
        "diamond" => EndKind::Diamond,
        "oval" => EndKind::Oval,
        "arrow" => EndKind::Arrow,
        _ => return None,
    };
    let size = |name| match node.attr(name) {
        Some("sm") => 2.0,
        Some("lg") => 5.0,
        _ => 3.0,
    };
    Some(End {
        kind,
        wide: size("w"),
        long: size("len"),
    })
}

/// Draws a line's ends on its open outlines and pulls the outlines back
/// from the points so the line does not show past them. `width` is the
/// line's and `least` the smallest width ends are sized by, both in units.
/// Head is at an outline's start, tail at its finish. Gives the pieces and
/// how far the largest reaches across, in units.
pub(super) fn ends(
    outlines: &mut [Outline],
    head: Option<End>,
    tail: Option<End>,
    width: f64,
    least: f64,
) -> (Vec<PathPiece>, f64) {
    let base = width.max(least);
    let mut out = Vec::new();
    let mut reach: f64 = 0.0;
    for outline in outlines
        .iter_mut()
        .filter(|o| o.stroked && !matches!(o.steps.last(), None | Some(Step::Close)))
    {
        if let (Some(end), Some((tip, toward))) = (head, outline.start()) {
            if let Some(along) = unit(tip, toward) {
                out.push(end.drawn(tip, along, base));
                reach = reach.max(end.wide.max(end.long) * base);
                outline.pull_start(end.room(base));
            }
        }

        if let (Some(end), Some((tip, from))) = (tail, outline.finish()) {
            if let Some(along) = unit(tip, from) {
                out.push(end.drawn(tip, along, base));
                reach = reach.max(end.wide.max(end.long) * base);
                outline.pull_finish(end.room(base));
            }
        }
    }

    (out, reach)
}

/// The way from `from` to `tip`, one unit long; `None` when they meet.
fn unit(tip: Point, from: Point) -> Option<Point> {
    let (dx, dy) = (tip[0] - from[0], tip[1] - from[1]);
    let length = dx.hypot(dy);
    (length > 1e-9).then(|| [dx / length, dy / length])
}

fn shifted(p: Point, by: Point, times: f64) -> Point {
    [p[0] + by[0] * times, p[1] + by[1] * times]
}

impl End {
    /// The end at `tip` of a line coming along `along`, for a line `base`
    /// units wide.
    fn drawn(&self, tip: Point, along: Point, base: f64) -> PathPiece {
        let (wide, long) = (self.wide * base, self.long * base);
        let across = [along[1], -along[0]];
        let back = shifted(tip, along, -long);
        let corners = |points: &[Point], closed: bool| PathPiece {
            d: points
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    format!(
                        "{}{} {}",
                        if i == 0 { "M" } else { "L" },
                        fmt(p[0]),
                        fmt(p[1])
                    )
                })
                .chain(closed.then(|| "Z".to_owned()))
                .collect::<Vec<_>>()
                .join(" "),
            filled: closed,
            stroked: true,
        };
        let side = |p: Point, times: f64| shifted(p, across, times * wide / 2.0);
        match self.kind {
            EndKind::Triangle => corners(&[tip, side(back, 1.0), side(back, -1.0)], true),
            EndKind::Stealth => corners(
                &[
                    tip,
                    side(back, 1.0),
                    shifted(tip, along, -long / 2.0),
                    side(back, -1.0),
                ],
                true,
            ),
            EndKind::Diamond => corners(
                &[
                    shifted(tip, along, long / 2.0),
                    side(tip, 1.0),
                    shifted(tip, along, -long / 2.0),
                    side(tip, -1.0),
                ],
                true,
            ),
            EndKind::Arrow => corners(&[side(back, 1.0), tip, side(back, -1.0)], false),
            EndKind::Oval => {
                let (a, b) = (
                    shifted(tip, along, long / 2.0),
                    shifted(tip, along, -long / 2.0),
                );
                let turn = fmt(along[1].atan2(along[0]).to_degrees());
                let (rx, ry) = (fmt(long / 2.0), fmt(wide / 2.0));
                PathPiece {
                    d: format!(
                        "M{} {} A{rx} {ry} {turn} 1 0 {} {} A{rx} {ry} {turn} 1 0 {} {} Z",
                        fmt(a[0]),
                        fmt(a[1]),
                        fmt(b[0]),
                        fmt(b[1]),
                        fmt(a[0]),
                        fmt(a[1])
                    ),
                    filled: true,
                    stroked: true,
                }
            }
        }
    }

    /// How far the line stops short of the tip.
    fn room(&self, base: f64) -> f64 {
        let long = self.long * base;
        match self.kind {
            EndKind::Triangle => long * 0.9,
            EndKind::Stealth => long / 2.0,
            EndKind::Diamond | EndKind::Oval | EndKind::Arrow => 0.0,
        }
    }
}

impl Step {
    fn end(&self) -> Option<Point> {
        match *self {
            Step::Move(p) | Step::Line(p) | Step::Cubic(_, _, p) | Step::Quad(_, p) => Some(p),
            Step::Arc { to, .. } => Some(to),
            Step::Close => None,
        }
    }
}

impl Outline {
    pub fn piece(&self) -> PathPiece {
        let pair = |p: Point| format!("{} {}", fmt(p[0]), fmt(p[1]));
        let d = self
            .steps
            .iter()
            .map(|step| match *step {
                Step::Move(p) => format!("M{}", pair(p)),
                Step::Line(p) => format!("L{}", pair(p)),
                Step::Cubic(a, b, c) => format!("C{} {} {}", pair(a), pair(b), pair(c)),
                Step::Quad(a, b) => format!("Q{} {}", pair(a), pair(b)),
                Step::Arc {
                    radii, sweep, to, ..
                } => format!(
                    "A{} 0 0 {} {}",
                    pair(radii),
                    u8::from(sweep > 0.0),
                    pair(to)
                ),
                Step::Close => "Z".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ");
        PathPiece {
            d,
            filled: self.filled,
            stroked: self.stroked,
        }
    }

    /// The first point and the point the outline heads for from it.
    fn start(&self) -> Option<(Point, Point)> {
        let Some(Step::Move(tip)) = self.steps.first() else {
            return None;
        };
        let toward = match *self.steps.get(1)? {
            Step::Line(p) => p,
            Step::Arc {
                radii,
                start,
                sweep,
                ..
            } => shifted(*tip, heading(radii, start, sweep), 1.0),
            Step::Cubic(a, b, c) => [a, b, c].into_iter().find(|p| *p != *tip)?,
            Step::Quad(a, b) => [a, b].into_iter().find(|p| *p != *tip)?,
            Step::Move(_) | Step::Close => return None,
        };
        Some((*tip, toward))
    }

    /// The last point and the point the outline comes from to reach it.
    fn finish(&self) -> Option<(Point, Point)> {
        let last = self.steps.len().checked_sub(1)?;
        let before = self.steps[..last].iter().rev().find_map(Step::end)?;
        let tip = self.steps[last].end()?;
        let from = match self.steps[last] {
            Step::Cubic(a, b, _) => [b, a, before].into_iter().find(|p| *p != tip)?,
            Step::Quad(a, _) => [a, before].into_iter().find(|p| *p != tip)?,
            Step::Arc {
                radii,
                start,
                sweep,
                ..
            } => shifted(tip, heading(radii, start + sweep, sweep), -1.0),
            Step::Line(_) => before,
            Step::Move(_) | Step::Close => return None,
        };
        Some((tip, from))
    }

    /// Moves the start along the first step, unless that step is an arc,
    /// which SVG would fit anew to the moved point.
    fn pull_start(&mut self, by: f64) {
        if matches!(self.steps.get(1), Some(Step::Arc { .. })) {
            return;
        }
        let Some((tip, toward)) = self.start() else {
            return;
        };
        if let Some(along) = unit(toward, tip) {
            let length = (toward[0] - tip[0]).hypot(toward[1] - tip[1]);
            self.steps[0] = Step::Move(shifted(tip, along, by.min(length * 0.9)));
        }
    }

    fn pull_finish(&mut self, by: f64) {
        let Some((tip, from)) = self.finish() else {
            return;
        };
        let Some(back) = unit(from, tip) else {
            return;
        };
        let length = (tip[0] - from[0]).hypot(tip[1] - from[1]);
        let moved = shifted(tip, back, by.min(length * 0.9));
        if let Some(last) = self.steps.last_mut() {
            match last {
                Step::Line(p) | Step::Cubic(_, _, p) | Step::Quad(_, p) => *p = moved,
                Step::Move(_) | Step::Arc { .. } | Step::Close => {}
            }
        }
    }
}

/// Which way an arc travels at `angle`, one unit long.
fn heading(radii: Point, angle: f64, sweep: f64) -> Point {
    let way = if sweep < 0.0 { -1.0 } else { 1.0 };
    let (dx, dy) = (-radii[0] * angle.sin() * way, radii[1] * angle.cos() * way);
    let length = dx.hypot(dy);
    if length > 1e-9 {
        [dx / length, dy / length]
    } else {
        [0.0, 0.0]
    }
}

fn fmt(n: f64) -> String {
    let n = (n * 100.0).round() / 100.0;
    if n == n.trunc() {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

#[cfg(test)]
mod tests {
    use super::super::pptx::tree;
    use super::*;

    fn node(xml: &str) -> Node {
        let mut wrap = tree(&format!(r#"<a:wrap xmlns:a="a">{xml}</a:wrap>"#))
            .unwrap()
            .kids
            .remove(0);
        wrap.kids.remove(0)
    }

    fn numbers(d: &str) -> Vec<f64> {
        d.split(|c: char| c.is_ascii_alphabetic() || c == ' ')
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().unwrap())
            .collect()
    }

    #[test]
    fn a_freeform_scales_its_path_to_its_box_in_units() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="100" h="50"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="50"/></a:lnTo><a:close/></a:path><a:path w="100" h="50" fill="none"><a:moveTo><a:pt x="50" y="0"/></a:moveTo><a:quadBezTo><a:pt x="100" y="0"/><a:pt x="100" y="50"/></a:quadBezTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let pieces: Vec<PathPiece> = freeform(&custom, [400.0, 100.0])
            .iter()
            .map(Outline::piece)
            .collect();
        assert_eq!(
            pieces,
            vec![
                PathPiece {
                    d: "M0 0 L400 100 Z".into(),
                    filled: true,
                    stroked: true,
                },
                PathPiece {
                    d: "M200 0 Q400 0 400 100".into(),
                    filled: false,
                    stroked: true,
                },
            ]
        );
    }

    #[test]
    fn an_arc_ends_where_its_angles_say() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="100" y="50"/></a:moveTo><a:arcTo wR="50" hR="50" stAng="0" swAng="10800000"/></a:path></a:pathLst></a:custGeom>"#,
        );
        let d = freeform(&custom, [200.0, 200.0])[0].piece().d;
        assert!(d.starts_with("M200 100 A100 100 0 0 1 "), "{d}");
        let end = numbers(&d);
        let (x, y) = (end[end.len() - 2], end[end.len() - 1]);
        assert!(x.abs() < 0.01 && (y - 100.0).abs() < 0.01, "{d}");
    }

    #[test]
    fn a_freeform_keeps_only_so_much() {
        let steps = r#"<a:lnTo><a:pt x="1" y="1"/></a:lnTo>"#.repeat(MAX_COMMANDS + 50);
        let path = format!(
            r#"<a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo>{steps}</a:path>"#
        );
        let custom = node(&format!(
            r#"<a:custGeom><a:pathLst>{}</a:pathLst></a:custGeom>"#,
            path.repeat(MAX_PATHS + 4)
        ));
        let outlines = freeform(&custom, [10.0, 10.0]);
        assert_eq!(outlines.len(), MAX_PATHS);
        assert_eq!(outlines[0].steps.len(), MAX_COMMANDS);
        let empty =
            node(r#"<a:custGeom><a:pathLst><a:path w="0" h="0"/></a:pathLst></a:custGeom>"#);
        assert!(freeform(&empty, [10.0, 10.0]).is_empty());
    }

    #[test]
    fn a_connector_without_width_still_has_a_path() {
        let geom = node(r#"<a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom>"#);
        let lines = connector("straightConnector1", &geom, [0.0, 72.0]).unwrap();
        assert_eq!(lines[0].piece().d, "M0 0 L0 72");
        assert!(!lines[0].filled);
        assert_eq!(
            connector("line", &geom, [10.0, 20.0]).unwrap()[0].piece().d,
            "M0 0 L10 20"
        );
        assert_eq!(connector("rightArrow", &geom, [10.0, 20.0]), None);
    }

    #[test]
    fn elbow_and_curved_connectors_bend_at_their_adjustment() {
        let plain = node(r#"<a:prstGeom prst="bentConnector3"><a:avLst/></a:prstGeom>"#);
        assert_eq!(
            connector("bentConnector3", &plain, [100.0, 40.0]).unwrap()[0]
                .piece()
                .d,
            "M0 0 L50 0 L50 40 L100 40"
        );
        let moved = node(
            r#"<a:prstGeom prst="bentConnector3"><a:avLst><a:gd name="adj1" fmla="val 25000"/></a:avLst></a:prstGeom>"#,
        );
        assert_eq!(
            connector("bentConnector3", &moved, [100.0, 40.0]).unwrap()[0]
                .piece()
                .d,
            "M0 0 L25 0 L25 40 L100 40"
        );
        assert_eq!(
            connector("bentConnector2", &plain, [100.0, 40.0]).unwrap()[0]
                .piece()
                .d,
            "M0 0 L100 0 L100 40"
        );
        assert_eq!(
            connector("curvedConnector3", &plain, [100.0, 40.0]).unwrap()[0]
                .piece()
                .d,
            "M0 0 C25 0 50 10 50 20 C50 30 75 40 100 40"
        );
    }

    #[test]
    fn line_ends_read_their_kind_and_size() {
        let end = |xml: &str| end_of(Some(&node(xml)));
        assert_eq!(
            end(r#"<a:tailEnd type="triangle"/>"#),
            Some(End {
                kind: EndKind::Triangle,
                wide: 3.0,
                long: 3.0
            })
        );
        assert_eq!(
            end(r#"<a:headEnd type="arrow" w="sm" len="lg"/>"#),
            Some(End {
                kind: EndKind::Arrow,
                wide: 2.0,
                long: 5.0
            })
        );
        assert_eq!(end(r#"<a:tailEnd type="none"/>"#), None);
        assert_eq!(end(r#"<a:tailEnd/>"#), None);
        assert_eq!(end_of(None), None);
    }

    #[test]
    fn a_triangle_tail_points_along_the_line_and_the_line_stops_short() {
        let geom = node(r#"<a:prstGeom prst="straightConnector1"/>"#);
        let mut lines = connector("straightConnector1", &geom, [0.0, 100.0]).unwrap();
        let tail = end_of(Some(&node(r#"<a:tailEnd type="triangle"/>"#)));
        let (heads, _) = ends(&mut lines, None, tail, 2.0, 0.0);
        assert_eq!(heads.len(), 1);
        assert!(heads[0].filled);
        // Three times the width each way, from the point back up the line.
        assert_eq!(heads[0].d, "M0 100 L3 94 L-3 94 Z");
        let d = lines[0].piece().d;
        let n = numbers(&d);
        assert_eq!(&n[..3], &[0.0, 0.0, 0.0]);
        assert!(n[3] < 100.0 && n[3] > 94.0, "{d}");
    }

    #[test]
    fn a_thin_line_gets_ends_no_smaller_than_a_two_point_line_would() {
        let geom = node(r#"<a:prstGeom prst="line"/>"#);
        let mut lines = connector("line", &geom, [100.0, 0.0]).unwrap();
        let head = end_of(Some(&node(r#"<a:headEnd type="diamond"/>"#)));
        let (heads, _) = ends(&mut lines, head, None, 0.1, 2.0);
        let n = numbers(&heads[0].d);
        let span = n.chunks(2).map(|p| p[0]).fold(f64::MIN, f64::max)
            - n.chunks(2).map(|p| p[0]).fold(f64::MAX, f64::min);
        assert!((span - 6.0).abs() < 1e-6, "{span} {:?}", heads[0].d);
        assert_eq!(lines[0].piece().d, "M0 0 L100 0", "a diamond needs no room");
    }

    #[test]
    fn an_open_arrow_is_stroked_and_a_closed_outline_has_no_ends() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#,
        );
        let mut closed = freeform(&custom, [10.0, 10.0]);
        let arrow = end_of(Some(&node(r#"<a:tailEnd type="arrow"/>"#)));
        assert!(ends(&mut closed, arrow, arrow, 1.0, 0.0).0.is_empty());
        let geom = node(r#"<a:prstGeom prst="line"/>"#);
        let mut open = connector("line", &geom, [10.0, 10.0]).unwrap();
        let (heads, _) = ends(&mut open, None, arrow, 2.0, 0.0);
        assert!(!heads[0].filled);
        assert!(heads[0].d.starts_with('M') && !heads[0].d.ends_with('Z'));
    }

    #[test]
    fn a_short_line_is_never_pulled_back_past_its_start() {
        let geom = node(r#"<a:prstGeom prst="line"/>"#);
        let mut lines = connector("line", &geom, [0.0, 1.0]).unwrap();
        let big = end_of(Some(&node(
            r#"<a:tailEnd type="triangle" w="lg" len="lg"/>"#,
        )));
        ends(&mut lines, None, big, 2.0, 0.0);
        let n = numbers(&lines[0].piece().d);
        assert!(n[3] > 0.0 && n[3] <= 1.0, "{:?}", n);
    }
    #[test]
    fn a_freeform_with_a_point_it_cannot_read_is_left_whole_to_quick_look() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="r" y="b"/></a:lnTo></a:path><a:path w="10" h="10"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="5" y="5"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert!(freeform(&custom, [10.0, 10.0]).is_empty());
    }

    #[test]
    fn a_flat_path_space_still_draws_and_unstroked_paths_say_so() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="100" h="0" stroke="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="0"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let piece = freeform(&custom, [50.0, 0.0])[0].piece();
        assert_eq!(piece.d, "M0 0 L50 0");
        assert!(!piece.stroked);
        let geom = node(r#"<a:prstGeom prst="line"/>"#);
        assert!(
            connector("line", &geom, [1.0, 1.0]).unwrap()[0]
                .piece()
                .stroked
        );
    }

    fn quarter() -> Vec<Outline> {
        freeform(
            &node(
                r#"<a:custGeom><a:pathLst><a:path w="100" h="100" fill="none"><a:moveTo><a:pt x="100" y="50"/></a:moveTo><a:arcTo wR="50" hR="50" stAng="0" swAng="5400000"/></a:path></a:pathLst></a:custGeom>"#,
            ),
            [100.0, 100.0],
        )
    }

    #[test]
    fn ends_on_an_arc_follow_its_turn_and_leave_it_whole() {
        let mut arcs = quarter();
        let before = arcs[0].piece().d;
        let triangle = end_of(Some(&node(r#"<a:tailEnd type="triangle"/>"#)));
        let (tips, _) = ends(&mut arcs, triangle, triangle, 2.0, 0.0);
        // The arc leaves (100, 50) heading down and reaches (50, 100) heading left.
        assert_eq!(tips[0].d, "M100 50 L97 56 L103 56 Z");
        assert_eq!(tips[1].d, "M50 100 L56 103 L56 97 Z");
        assert_eq!(arcs[0].piece().d, before);
    }

    #[test]
    fn a_closed_figure_starts_the_next_from_where_it_began() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="50" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="0"/></a:lnTo><a:close/><a:arcTo wR="50" hR="50" stAng="-5400000" swAng="10800000"/></a:path></a:pathLst></a:custGeom>"#,
        );
        let d = freeform(&custom, [100.0, 100.0])[0].piece().d;
        assert!(d.ends_with(" 50 100"), "{d}");
    }

    #[test]
    fn a_whole_circle_is_drawn_as_two_halves() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="100" y="50"/></a:moveTo><a:arcTo wR="50" hR="50" stAng="0" swAng="21600000"/></a:path></a:pathLst></a:custGeom>"#,
        );
        let d = freeform(&custom, [100.0, 100.0])[0].piece().d;
        assert_eq!(d, "M100 50 A50 50 0 0 1 0 50 A50 50 0 0 1 100 50");
    }

    #[test]
    fn points_far_off_the_slide_are_held_near_it() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="1" h="1"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="1000000000000000" y="-1000000000000000"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let n = numbers(&freeform(&custom, [1.0, 1.0])[0].piece().d);
        assert!(n.iter().all(|v| v.abs() <= REACH), "{n:?}");
    }

    #[test]
    fn ends_say_how_far_they_reach() {
        let geom = node(r#"<a:prstGeom prst="line"/>"#);
        let mut lines = connector("line", &geom, [100.0, 0.0]).unwrap();
        let big = end_of(Some(&node(r#"<a:tailEnd type="oval" w="lg" len="sm"/>"#)));
        let (_, reach) = ends(&mut lines, None, big, 2.0, 0.0);
        assert_eq!(reach, 10.0);
        let (none, reach) = ends(&mut lines, None, None, 2.0, 0.0);
        assert!(none.is_empty() && reach == 0.0);
    }
    #[test]
    fn an_adjustment_cannot_send_a_connector_off_without_end() {
        let wild = node(
            r#"<a:prstGeom prst="bentConnector3"><a:avLst><a:gd name="adj1" fmla="val 100000000000"/></a:avLst></a:prstGeom>"#,
        );
        let d = connector("bentConnector3", &wild, [100.0, 40.0]).unwrap()[0]
            .piece()
            .d;
        assert!(numbers(&d).iter().all(|v| v.abs() <= REACH), "{d}");
    }

    #[test]
    fn an_axis_without_length_must_not_place_points_along_it() {
        let flat = node(
            r#"<a:custGeom><a:pathLst><a:path w="100" h="0"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="40"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        assert!(freeform(&flat, [50.0, 0.0]).is_empty());
    }

    #[test]
    fn a_path_without_a_line_gets_no_ends() {
        let custom = node(
            r#"<a:custGeom><a:pathLst><a:path w="10" h="10" stroke="false"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="10" y="10"/></a:lnTo></a:path></a:pathLst></a:custGeom>"#,
        );
        let mut paths = freeform(&custom, [10.0, 10.0]);
        let tail = end_of(Some(&node(r#"<a:tailEnd type="triangle"/>"#)));
        assert!(ends(&mut paths, None, tail, 2.0, 0.0).0.is_empty());
    }
}
