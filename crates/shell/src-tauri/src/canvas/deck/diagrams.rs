//! SmartArt rendering: PowerPoint keeps a copy of each diagram drawn as plain
//! shapes (`ppt/diagrams/drawingN.xml`, found through the diagram's data part),
//! which the renderer draws into the diagram's place.

use std::collections::HashMap;
use std::rc::Rc;

use serde::Serialize;

use super::notes::part;
use super::pptx::{self, place_of, relations, top_shapes, tree, Node, Presentation};
use super::shapes::{shape_of, Place, Shape, MAX_TEXT};
use super::theme::{theme_of, Theme};

/// Diagrams one slide may draw.
const MAX_DIAGRAMS: usize = 8;
/// Shapes one diagram may draw.
const MAX_SHAPES: usize = 300;
const DECK_SHAPES: usize = 3_000;
const DECK_TEXT: usize = 200_000;

/// What is left of a deck's room for diagrams.
pub(super) struct Budget {
    pub shapes: usize,
    pub text: usize,
}

#[derive(Debug, PartialEq)]
pub(super) struct Diagrams {
    /// Slides the file shows, which must match what Quick Look drew.
    pub shown: usize,
    /// The diagrams of the first `MAX_SLIDES`.
    pub slides: Vec<Vec<Diagram>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Diagram {
    /// The diagram's frame on the slide.
    pub at: [f64; 4],
    pub shapes: Vec<Shape>,
}

/// The diagrams of the shown slides, or None when the file cannot be read as
/// a presentation.
pub(super) fn slide_diagrams(bytes: &[u8]) -> Option<Diagrams> {
    let Presentation {
        mut file,
        size,
        shown,
        slides,
    } = pptx::open(bytes)?;
    let mut themes: HashMap<String, Rc<Theme>> = HashMap::new();
    let mut budget = Budget {
        shapes: DECK_SHAPES,
        text: DECK_TEXT,
    };
    let slides = slides
        .iter()
        .map(|slide| {
            let Some(root) = part(&mut file, slide)
                .filter(|xml| xml.contains("relIds"))
                .and_then(|xml| tree(&xml))
            else {
                return Vec::new();
            };
            let frames: Vec<&Node> = top_shapes(&root)
                .into_iter()
                .filter(|s| s.name == "graphicFrame" && s.first(&|n| n.name == "relIds").is_some())
                .take(MAX_DIAGRAMS)
                .collect();
            if frames.is_empty() {
                return Vec::new();
            }

            let rels = relations(&mut file, slide);
            let theme = theme_of(&mut file, slide, &mut themes);
            frames
                .iter()
                .filter_map(|frame| {
                    let at = place_of(frame, size)?;
                    let data = rels.get(frame.first(&|n| n.name == "relIds")?.attr("dm")?)?;
                    let data = tree(&part(&mut file, data)?)?;
                    let link = data.first(&|n| n.name == "dataModelExt")?.attr("relId")?;
                    let drawing = tree(&part(&mut file, rels.get(link)?)?)?;
                    let emu = [
                        at[0] * size[0],
                        at[1] * size[1],
                        at[2] * size[0],
                        at[3] * size[1],
                    ];
                    let shapes = drawn(&drawing, emu, size, &theme, &mut budget);
                    (!shapes.is_empty()).then_some(Diagram { at, shapes })
                })
                .collect()
        })
        .collect();

    Some(Diagrams { shown, slides })
}

/// A drawing's shapes, for a diagram whose frame is `frame` EMU (left, top,
/// width, height) on a slide `size` EMU across and down.
fn drawn(
    drawing: &Node,
    frame: [f64; 4],
    size: [f64; 2],
    theme: &Theme,
    budget: &mut Budget,
) -> Vec<Shape> {
    let Some(tree) = drawing.first(&|n| n.name == "spTree") else {
        return Vec::new();
    };
    let mut shapes = Vec::new();
    let most = MAX_SHAPES.min(budget.shapes);
    let mut room = MAX_TEXT.min(budget.text);
    let given = room;
    collect(
        tree,
        &Place { frame, size },
        theme,
        &mut shapes,
        &mut room,
        most,
    );
    budget.shapes -= shapes.len();
    budget.text -= given - room;
    shapes
}

fn collect(
    group: &Node,
    place: &Place,
    theme: &Theme,
    shapes: &mut Vec<Shape>,
    room: &mut usize,
    most: usize,
) {
    for kid in &group.kids {
        if shapes.len() >= most {
            return;
        }
        match kid.name.as_str() {
            "sp" => shapes.extend(shape_of(kid, place, theme, room)),
            "grpSp" => collect(kid, place, theme, shapes, room, most),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::pptx::tree;
    use super::super::shapes::{Fill, Geom, Line};
    use super::*;

    const SIZE: [f64; 2] = [12_192_000.0, 6_858_000.0];
    const FRAME: [f64; 4] = [1_219_200.0, 685_800.0, 6_096_000.0, 3_429_000.0];

    fn drawing(shapes: &str) -> Node {
        tree(&format!(
            r#"<dsp:drawing xmlns:dsp="dsp" xmlns:a="a"><dsp:spTree><dsp:nvGrpSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvGrpSpPr/></dsp:nvGrpSpPr><dsp:grpSpPr/>{shapes}</dsp:spTree></dsp:drawing>"#
        ))
        .unwrap()
    }

    fn sp(geom: &str, fill: &str, ln: &str, style: &str, text: &str) -> String {
        format!(
            r#"<dsp:sp modelId="x"><dsp:nvSpPr><dsp:cNvPr id="0" name=""/><dsp:cNvSpPr/></dsp:nvSpPr><dsp:spPr><a:xfrm><a:off x="609600" y="342900"/><a:ext cx="1219200" cy="685800"/></a:xfrm>{geom}{fill}{ln}</dsp:spPr>{style}{text}</dsp:sp>"#
        )
    }

    const RECT: &str = r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#;
    const RED: &str = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;
    const NO_LINE: &str = r#"<a:ln><a:noFill/></a:ln>"#;

    #[test]
    fn a_shape_sits_in_its_frame_with_its_fill_and_outline() {
        let ln = r#"<a:ln w="19050"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill></a:ln>"#;
        let shapes = drawn(
            &drawing(&sp(RECT, RED, ln, "", "")),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(shapes.len(), 1);
        let s = &shapes[0];
        let close = |a: [f64; 4], b: [f64; 4]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        assert!(close(s.at, [0.15, 0.15, 0.1, 0.1]), "{:?}", s.at);
        assert_eq!(s.geom, Geom::Box { radius: 0.0 });
        assert_eq!(
            s.fill,
            Some(Fill::Solid {
                color: "#ff0000".into()
            })
        );
        assert_eq!(
            s.line,
            Some(Line {
                color: "#ffffff".into(),
                width: 19_050.0 / SIZE[0],
                dash: None,
                cap: None,
                join: None,
                ends: Vec::new(),
                reach: 0.0,
            })
        );
        assert_eq!(s.text, None);
    }

    #[test]
    fn gradients_run_at_their_css_angle_and_no_fill_or_line_means_none() {
        let grad = r#"<a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="000000"/></a:gs><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill>"#;
        let shapes = drawn(
            &drawing(&sp(RECT, grad, NO_LINE, "", "")),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(
            shapes[0].fill,
            Some(Fill::Linear {
                angle: 180.0,
                stops: vec![(0.0, "#000000".into()), (1.0, "#ffffff".into())]
            })
        );
        assert_eq!(shapes[0].line, None);
        let bare = drawn(
            &drawing(&sp(RECT, "<a:noFill/>", NO_LINE, "", "")),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(bare[0].fill, None);
    }

    #[test]
    fn a_style_gives_the_fill_line_and_text_colour_the_shape_leaves_out() {
        let style = r#"<dsp:style><a:lnRef idx="2"><a:srgbClr val="0000FF"/></a:lnRef><a:fillRef idx="1"><a:srgbClr val="00FF00"/></a:fillRef><a:effectRef idx="0"><a:srgbClr val="000000"/></a:effectRef><a:fontRef idx="minor"><a:srgbClr val="FFFF00"/></a:fontRef></dsp:style>"#;
        let text = r#"<dsp:txBody><a:bodyPr/><a:p><a:r><a:rPr sz="1100"/><a:t>Hi</a:t></a:r></a:p></dsp:txBody>"#;
        let shapes = drawn(
            &drawing(&sp(RECT, "", "", style, text)),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(
            shapes[0].fill,
            Some(Fill::Solid {
                color: "#00ff00".into()
            })
        );
        assert_eq!(
            shapes[0].line.as_ref().map(|l| l.color.as_str()),
            Some("#0000ff")
        );
        assert_eq!(
            shapes[0].text.as_ref().unwrap().paras[0].runs[0].color,
            "#ffff00"
        );
    }

    #[test]
    fn text_keeps_its_box_insets_anchor_and_runs() {
        let text = r#"<dsp:txBody><a:bodyPr lIns="0" tIns="12700" rIns="0" bIns="0" anchor="ctr"/><a:p><a:pPr algn="ctr"><a:lnSpc><a:spcPct val="90000"/></a:lnSpc><a:spcAft><a:spcPct val="35000"/></a:spcAft></a:pPr><a:r><a:rPr sz="1100" b="1"><a:solidFill><a:srgbClr val="112233"/></a:solidFill><a:latin typeface="Arial"/></a:rPr><a:t>One</a:t></a:r><a:br/><a:r><a:rPr sz="1100" i="1"/><a:t>two</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm><a:off x="609600" y="342900"/><a:ext cx="609600" cy="342900"/></dsp:txXfrm>"#;
        let shapes = drawn(
            &drawing(&sp(RECT, "", NO_LINE, "", text)),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        let text = shapes[0].text.as_ref().expect("text");
        assert!((text.at[2] - 0.05).abs() < 1e-9, "{:?}", text.at);
        assert_eq!(text.insets, [0.0, 12_700.0 / SIZE[0], 0.0, 0.0]);
        assert_eq!(text.anchor, "ctr");
        let para = &text.paras[0];
        assert_eq!(
            (para.align.as_str(), para.line, para.after),
            ("center", 0.9, 0.35)
        );
        let runs: Vec<_> = para
            .runs
            .iter()
            .map(|r| (r.text.as_str(), r.bold, r.italic))
            .collect();
        assert_eq!(
            runs,
            vec![
                ("One", true, false),
                ("\n", false, false),
                ("two", false, true)
            ]
        );
        assert_eq!(para.runs[0].size, 11.0 * 12_700.0 / SIZE[0]);
        assert_eq!(para.runs[0].color, "#112233");
        assert_eq!(para.runs[0].font.as_deref(), Some("Arial"));
    }

    #[test]
    fn preset_shapes_become_boxes_ellipses_or_polygons() {
        let geom = |prst: &str| {
            let g = format!(r#"<a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom>"#);
            drawn(
                &drawing(&sp(&g, RED, NO_LINE, "", "")),
                FRAME,
                SIZE,
                &Theme::default(),
                &mut plenty(),
            )[0]
            .geom
            .clone()
        };
        assert_eq!(geom("ellipse"), Geom::Ellipse);
        assert!(matches!(geom("roundRect"), Geom::Box { radius } if radius > 0.0));
        let Geom::Polygon { points } = geom("chevron") else {
            panic!("a chevron is a polygon");
        };
        assert_eq!(points.len(), 6);
        assert!(matches!(geom("rightArrow"), Geom::Polygon { points } if points.len() == 7));
        assert_eq!(geom("someNewShape"), Geom::None);
        assert_eq!(geom("rect"), Geom::Box { radius: 0.0 });
    }

    #[test]
    fn a_rotated_or_flipped_shape_says_so() {
        let turned = sp(RECT, RED, NO_LINE, "", "")
            .replace("<a:xfrm>", r#"<a:xfrm rot="5400000" flipH="1">"#);
        let shapes = drawn(
            &drawing(&turned),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(
            (shapes[0].rot, shapes[0].flip_h, shapes[0].flip_v),
            (90.0, true, false)
        );
    }

    #[test]
    fn scheme_colours_come_from_the_theme() {
        let theme_xml = r#"<a:theme xmlns:a="a"><a:clrScheme><a:accent1><a:srgbClr val="156082"/></a:accent1></a:clrScheme></a:theme>"#;
        let theme = Theme::read(&tree(theme_xml).unwrap(), None);
        let fill = r#"<a:solidFill><a:schemeClr val="accent1"/></a:solidFill>"#;
        let shapes = drawn(
            &drawing(&sp(RECT, fill, NO_LINE, "", "")),
            FRAME,
            SIZE,
            &theme,
            &mut plenty(),
        );
        assert_eq!(
            shapes[0].fill,
            Some(Fill::Solid {
                color: "#156082".into()
            })
        );
    }

    #[test]
    fn limits_hold() {
        let many: String = (0..400).map(|_| sp(RECT, RED, NO_LINE, "", "")).collect();
        assert_eq!(
            drawn(
                &drawing(&many),
                FRAME,
                SIZE,
                &Theme::default(),
                &mut plenty()
            )
            .len(),
            MAX_SHAPES
        );
        let long = format!(
            r#"<dsp:txBody><a:bodyPr/><a:p><a:r><a:t>{}</a:t></a:r></a:p></dsp:txBody>"#,
            "x".repeat(30_000)
        );
        let shapes = drawn(
            &drawing(&sp(RECT, RED, NO_LINE, "", &long)),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        let chars: usize = shapes[0]
            .text
            .as_ref()
            .map_or(0, |t| t.paras[0].runs[0].text.len());
        assert!(chars <= MAX_TEXT);
    }

    fn plenty() -> Budget {
        Budget {
            shapes: 10_000,
            text: 1_000_000,
        }
    }

    #[test]
    fn empty_runs_and_paragraphs_count_against_the_text_room() {
        let empty = format!(
            r#"<dsp:txBody><a:bodyPr/>{}</dsp:txBody>"#,
            "<a:p><a:r><a:t>x</a:t></a:r><a:br/><a:r/></a:p>".repeat(20_000)
        );
        let shapes = drawn(
            &drawing(&sp(RECT, RED, NO_LINE, "", &empty)),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        let text = shapes[0].text.as_ref().unwrap();
        let pieces: usize =
            text.paras.len() + text.paras.iter().map(|p| p.runs.len()).sum::<usize>();
        assert!(pieces <= MAX_TEXT, "{pieces}");
    }

    #[test]
    fn a_deck_shares_one_budget_for_shapes_and_text() {
        let many: String = (0..50).map(|_| sp(RECT, RED, NO_LINE, "", "")).collect();
        let mut budget = Budget {
            shapes: 30,
            text: 100,
        };
        assert_eq!(
            drawn(&drawing(&many), FRAME, SIZE, &Theme::default(), &mut budget).len(),
            30
        );
        assert_eq!(
            drawn(&drawing(&many), FRAME, SIZE, &Theme::default(), &mut budget).len(),
            0
        );
    }

    #[test]
    fn text_in_a_turned_shape_turns_with_its_own_box() {
        let text = r#"<dsp:txBody><a:bodyPr/><a:p><a:r><a:t>Up</a:t></a:r></a:p></dsp:txBody><dsp:txXfrm rot="-5400000"><a:off x="609600" y="342900"/><a:ext cx="609600" cy="342900"/></dsp:txXfrm>"#;
        let turned =
            sp(RECT, RED, NO_LINE, "", text).replace("<a:xfrm>", r#"<a:xfrm rot="5400000">"#);
        let shapes = drawn(
            &drawing(&turned),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(shapes[0].rot, 90.0);
        assert_eq!(shapes[0].text.as_ref().unwrap().rot, 0.0);
    }

    #[test]
    fn freeforms_draw_their_path_and_unknown_presets_only_their_text() {
        let custom = r#"<a:custGeom><a:pathLst><a:path w="100" h="50" fill="none"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="50"/></a:lnTo><a:arcTo wR="10" hR="10" stAng="0" swAng="5400000"/><a:close/></a:path></a:pathLst></a:custGeom>"#;
        let shapes = drawn(
            &drawing(&sp(custom, RED, NO_LINE, "", "")),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        let Geom::Path { paths } = &shapes[0].geom else {
            panic!("a freeform is a path: {:?}", shapes[0].geom);
        };
        assert_eq!(paths.len(), 1);
        assert!(
            paths[0].d.starts_with("M0 0 L100 56.25 A"),
            "{}",
            paths[0].d
        );
        assert!(paths[0].d.ends_with('Z'));
        assert!(!paths[0].filled);
        let odd = r#"<a:prstGeom prst="gear9"><a:avLst/></a:prstGeom>"#;
        let shapes = drawn(
            &drawing(&sp(odd, RED, NO_LINE, "", "")),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(shapes[0].geom, Geom::None);
    }

    #[test]
    fn gradient_stops_come_in_order_and_paths_are_radial() {
        let grad = r#"<a:gradFill><a:gsLst><a:gs pos="100000"><a:srgbClr val="FFFFFF"/></a:gs><a:gs pos="0"><a:srgbClr val="000000"/></a:gs></a:gsLst><a:path path="circle"/></a:gradFill>"#;
        let shapes = drawn(
            &drawing(&sp(RECT, grad, NO_LINE, "", "")),
            FRAME,
            SIZE,
            &Theme::default(),
            &mut plenty(),
        );
        assert_eq!(
            shapes[0].fill,
            Some(Fill::Radial {
                stops: vec![(0.0, "#000000".into()), (1.0, "#ffffff".into())]
            })
        );
    }

    fn file() -> Vec<u8> {
        use std::io::Write;

        let ns = r#"xmlns:a="a" xmlns:p="p" xmlns:r="r" xmlns:dgm="dgm""#;
        let slide = format!(
            r#"<p:sld {ns}><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr><p:grpSpPr/><p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Diagram 3"/></p:nvGraphicFramePr><p:xfrm><a:off x="1219200" y="685800"/><a:ext cx="6096000" cy="3429000"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/diagram"><dgm:relIds r:dm="rId6" r:lo="rId7" r:qs="rId8" r:cs="rId9"/></a:graphicData></a:graphic></p:graphicFrame></p:spTree></p:cSld></p:sld>"#
        );
        let parts = [
            ("ppt/presentation.xml", format!(r#"<p:presentation {ns}><p:sldIdLst><p:sldId id="256" r:id="rId1"/></p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/></p:presentation>"#)),
            ("ppt/_rels/presentation.xml.rels", r#"<Relationships><Relationship Id="rId1" Type="x/slide" Target="slides/slide1.xml"/></Relationships>"#.to_owned()),
            ("ppt/slides/slide1.xml", slide),
            ("ppt/slides/_rels/slide1.xml.rels", r#"<Relationships><Relationship Id="rId6" Type="x/diagramData" Target="../diagrams/data1.xml"/><Relationship Id="rId10" Type="x/diagramDrawing" Target="../diagrams/drawing1.xml"/></Relationships>"#.to_owned()),
            ("ppt/diagrams/data1.xml", r#"<dgm:dataModel xmlns:dgm="dgm" xmlns:dsp="dsp" xmlns:a="a"><dgm:extLst><a:ext uri="x"><dsp:dataModelExt relId="rId10" minVer="y"/></a:ext></dgm:extLst></dgm:dataModel>"#.to_owned()),
            ("ppt/diagrams/drawing1.xml", format!(r#"<dsp:drawing xmlns:dsp="dsp" xmlns:a="a"><dsp:spTree>{}</dsp:spTree></dsp:drawing>"#, sp(RECT, RED, NO_LINE, "", ""))),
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
    fn a_slide_s_diagram_is_found_through_its_data_part() {
        let read = slide_diagrams(&file()).expect("diagrams");
        assert_eq!(read.shown, 1);
        let diagram = &read.slides[0][0];
        assert!(
            (diagram.at[0] - 0.1).abs() < 1e-9 && (diagram.at[2] - 0.5).abs() < 1e-9,
            "{:?}",
            diagram.at
        );
        assert_eq!(diagram.shapes.len(), 1);
        assert_eq!(slide_diagrams(b"not a zip"), None);
    }
}
