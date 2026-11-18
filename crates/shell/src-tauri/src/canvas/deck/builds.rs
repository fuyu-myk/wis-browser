//! Builds from a PowerPoint file, one entry per slide Quick Look shows, as
//! `notes.rs` lists them: which parts of a slide appear or leave at each
//! click, and where each part sits, for the renderer to find it in Quick
//! Look's page, and how and when within its click each comes or goes.
//! Emphasis and motion paths are left out.

use std::collections::HashMap;

use serde::Serialize;

use super::layers::{Motion, Transition};
use super::notes::part;
use super::pptx::{
    self, find_place, inherited, place_of, placeholder, top_shapes, tree, Node, Placed,
    Presentation,
};
use super::timing::spans_of;
use super::transitions::transition_of;

/// Characters of a shape's text sent to find it by; longer text is not sent.
const MAX_TEXT: usize = 4000;

#[derive(Debug, PartialEq)]
pub(super) struct Builds {
    /// Slides the file shows, which must match what Quick Look drew.
    pub shown: usize,
    /// The builds of the first `MAX_SLIDES` of them.
    pub slides: Vec<Option<SlideBuild>>,
    pub transitions: Vec<Option<Transition>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct SlideBuild {
    /// Clicks before the slide is complete.
    pub steps: usize,
    pub targets: Vec<Target>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(super) struct Target {
    /// The shape's id, which its paragraphs share.
    pub shape: String,
    /// Left, top, width and height as fractions of the slide; None when the
    /// file gives the part no place of its own.
    pub at: Option<[f64; 4]>,
    /// The part's paragraphs, to find it by its text.
    pub text: Vec<String>,
    /// Paragraphs `[first, last]` built on their own, counted from 0.
    pub paras: Option<[u32; 2]>,
    /// The shape's fill and outline, built apart from its paragraphs.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fill: bool,
    /// The step it appears at; 0 is on arriving at the slide.
    pub from: usize,
    /// The step it leaves at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<usize>,
    #[serde(skip)]
    pub enter: Option<Motion>,
    #[serde(skip)]
    pub leave: Option<Motion>,
}

/// The builds and transitions of the shown slides, or None when the file
/// cannot be read as a presentation.
pub(super) fn slide_builds(bytes: &[u8]) -> Option<Builds> {
    let Presentation {
        mut file,
        size,
        shown,
        slides: parts,
    } = pptx::open(bytes)?;
    let mut places = HashMap::new();
    let mut slides = Vec::with_capacity(parts.len());
    let mut transitions = Vec::with_capacity(parts.len());
    for slide in &parts {
        let root = part(&mut file, slide)
            .filter(|xml| xml.contains("timing") || xml.contains("transition"))
            .and_then(|xml| tree(&xml));
        transitions.push(root.as_ref().and_then(transition_of));
        let build = root.filter(|root| root.first(&|n| n.name == "timing").is_some());
        slides.push(build.and_then(|root| {
            let inherited = inherited(&mut file, slide, size, &mut places);
            slide_build(&root, &inherited, size)
        }));
    }
    Some(Builds {
        shown,
        slides,
        transitions,
    })
}

/// One slide's builds from its parsed part and the placeholder places its
/// layout and master give, in a slide `size` EMU across and down.
fn slide_build(root: &Node, inherited: &[Placed], size: [f64; 2]) -> Option<SlideBuild> {
    let shapes = shapes_of(root, inherited, size);
    let main = root.first(&|n| n.name == "cTn" && n.attr("nodeType") == Some("mainSeq"))?;
    let kept: Vec<_> = spans_of(main)
        .into_iter()
        .filter_map(|span| {
            let (at, text) = shapes.get(&span.spid)?;
            let from = span.from.unwrap_or(0);
            span.until
                .is_none_or(|until| until > from)
                .then_some((span, *at, text))
        })
        .collect();
    let times: Vec<_> = kept
        .iter()
        .map(|(span, ..)| (span.from.unwrap_or(0), span.until))
        .collect();
    let (steps, times) = renumbered(&times);
    let mut sent = std::collections::HashSet::new();
    let targets: Vec<Target> = kept
        .into_iter()
        .zip(times)
        .map(|((span, at, text), (from, until))| {
            let short = text.iter().map(String::len).sum::<usize>() <= MAX_TEXT;
            let text = if short && sent.insert(span.spid.clone()) {
                text.clone()
            } else {
                Vec::new()
            };
            Target {
                shape: span.spid,
                at,
                text,
                paras: span.paras,
                fill: span.fill,
                from,
                until,
                enter: span.enter,
                leave: span.leave,
            }
        })
        .collect();
    (!targets.is_empty()).then_some(SlideBuild { steps, targets })
}

/// Clicks counted again over only those something happens at: how many
/// there are, and each part's coming and going among them.
pub(super) fn renumbered(times: &[(usize, Option<usize>)]) -> (usize, Vec<(usize, Option<usize>)>) {
    let mut used: Vec<usize> = times
        .iter()
        .flat_map(|&(from, until)| [Some(from), until])
        .flatten()
        .filter(|&step| step > 0)
        .collect();
    used.sort_unstable();
    used.dedup();
    let at = |step: usize| used.iter().position(|&u| u == step).map_or(0, |at| at + 1);
    let times = times
        .iter()
        .map(|&(from, until)| (at(from), until.map(at)))
        .collect();
    (used.len(), times)
}

/// Each top-level part's place and paragraphs, by id.
fn shapes_of(
    root: &Node,
    inherited: &[Placed],
    size: [f64; 2],
) -> HashMap<String, (Option<[f64; 4]>, Vec<String>)> {
    top_shapes(root)
        .into_iter()
        .filter(|kid| {
            matches!(
                kid.name.as_str(),
                "sp" | "pic" | "graphicFrame" | "grpSp" | "cxnSp"
            )
        })
        .filter_map(|shape| {
            let names = shape.kids.first()?;
            let id = names.first(&|n| n.name == "cNvPr")?.attr("id")?.to_owned();
            let at = place_of(shape, size).or_else(|| {
                let (kind, index) = placeholder(names)?;
                find_place(inherited, &kind, index.as_deref())
            });
            let text = shape
                .all(&|n| n.name == "p")
                .iter()
                .map(|p| {
                    p.all(&|n| n.name == "t")
                        .iter()
                        .map(|t| t.text.as_str())
                        .collect()
                })
                .collect();
            Some((id, (at, text)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::layers::{Effect, MAX_LAYERS as MAX_TARGETS, MAX_STEPS};
    use super::*;

    fn built(xml: &str, inherited: &[Placed], size: [f64; 2]) -> Option<SlideBuild> {
        slide_build(&tree(xml)?, inherited, size)
    }

    const SIZE: [f64; 2] = [9_144_000.0, 6_858_000.0];

    fn shape(
        id: u32,
        name: &str,
        at: Option<[i64; 4]>,
        ph: Option<(&str, &str)>,
        paras: &[&str],
    ) -> String {
        let place = at.map_or(String::new(), |[x, y, w, h]| {
            format!(r#"<p:spPr><a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm></p:spPr>"#)
        });
        let ph = ph.map_or(String::new(), |(kind, idx)| {
            format!(r#"<p:ph type="{kind}" idx="{idx}"/>"#)
        });
        let text: String = paras
            .iter()
            .map(|p| format!("<a:p><a:r><a:t>{p}</a:t></a:r></a:p>"))
            .collect();
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="{name}"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr>{place}<p:txBody><a:bodyPr/>{text}</p:txBody></p:sp>"#
        )
    }

    /// An effect: class, node type and its targets as (spid, paragraph).
    fn effect(class: &str, node: &str, targets: &[(u32, Option<u32>)]) -> String {
        let tgts: String = targets
            .iter()
            .map(|(spid, para)| {
                let txel = para.map_or(String::new(), |p| format!(r#"<p:txEl><p:pRg st="{p}" end="{p}"/></p:txEl>"#));
                format!(
                    r#"<p:set><p:cBhvr><p:cTn id="9" dur="1"/><p:tgtEl><p:spTgt spid="{spid}">{txel}</p:spTgt></p:tgtEl></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>"#
                )
            })
            .collect();
        format!(
            r#"<p:par><p:cTn id="5" presetID="1" presetClass="{class}" presetSubtype="0" fill="hold" nodeType="{node}"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>{tgts}</p:childTnLst></p:cTn></p:par>"#
        )
    }

    /// A group of effects, started by a click or on its own.
    fn group(click: bool, effects: &[String]) -> String {
        let delay = if click { "indefinite" } else { "0" };
        format!(
            r#"<p:par><p:cTn id="3" fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst><p:par><p:cTn id="4" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>{}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#,
            effects.concat()
        )
    }

    fn slide(shapes: &[String], groups: &[String]) -> String {
        let timing = if groups.is_empty() {
            String::new()
        } else {
            format!(
                r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>{}</p:childTnLst></p:cTn></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#,
                groups.concat()
            )
        };
        format!(
            r#"<?xml version="1.0"?><p:sld xmlns:a="a" xmlns:p="p"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld>{timing}</p:sld>"#,
            shapes.concat()
        )
    }

    const BOX: Option<[i64; 4]> = Some([914_400, 685_800, 4_572_000, 1_371_600]);

    #[test]
    fn each_click_brings_on_its_parts() {
        let xml = slide(
            &[
                shape(3, "One", BOX, None, &["One"]),
                shape(4, "Two", Some([0, 0, 914_400, 685_800]), None, &["Two"]),
            ],
            &[
                group(true, &[effect("entr", "clickEffect", &[(3, None)])]),
                group(true, &[effect("entr", "clickEffect", &[(4, None)])]),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        assert_eq!(build.steps, 2);
        assert_eq!(build.targets.len(), 2);
        assert_eq!(build.targets[0].from, 1);
        assert_eq!(build.targets[1].from, 2);
        assert_eq!(build.targets[0].at, Some([0.1, 0.1, 0.5, 0.2]));
        assert_eq!(build.targets[0].text, vec!["One"]);
        assert_eq!(build.targets[0].paras, None);
    }

    #[test]
    fn bullets_built_one_by_one_are_parts_of_their_own() {
        let xml = slide(
            &[shape(3, "Body", BOX, None, &["a", "b", "c"])],
            &[
                group(true, &[effect("entr", "clickEffect", &[(3, Some(0))])]),
                group(true, &[effect("entr", "clickEffect", &[(3, Some(1))])]),
                group(true, &[effect("entr", "clickEffect", &[(3, Some(2))])]),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        let paras: Vec<_> = build.targets.iter().map(|t| (t.paras, t.from)).collect();
        assert_eq!(
            paras,
            vec![(Some([0, 0]), 1), (Some([1, 1]), 2), (Some([2, 2]), 3)]
        );
    }

    #[test]
    fn effects_with_or_after_the_click_share_its_step_and_a_group_on_its_own_starts_with_the_slide()
    {
        let xml = slide(
            &[
                shape(3, "A", BOX, None, &["a"]),
                shape(4, "B", BOX, None, &["b"]),
                shape(5, "C", BOX, None, &["c"]),
            ],
            &[
                group(false, &[effect("entr", "afterEffect", &[(5, None)])]),
                group(
                    true,
                    &[
                        effect("entr", "clickEffect", &[(3, None)]),
                        effect("entr", "withEffect", &[(4, None)]),
                    ],
                ),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        assert_eq!(build.steps, 1);
        let from: Vec<_> = build.targets.iter().map(|t| t.from).collect();
        assert_eq!(from, vec![0, 1, 1]);
    }

    #[test]
    fn a_part_that_leaves_is_there_from_the_start_until_its_click() {
        let xml = slide(
            &[
                shape(3, "A", BOX, None, &["a"]),
                shape(4, "B", BOX, None, &["b"]),
            ],
            &[
                group(true, &[effect("entr", "clickEffect", &[(3, None)])]),
                group(
                    true,
                    &[
                        effect("exit", "clickEffect", &[(3, None)]),
                        effect("exit", "withEffect", &[(4, None)]),
                    ],
                ),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        let spans: Vec<_> = build.targets.iter().map(|t| (t.from, t.until)).collect();
        assert_eq!(spans, vec![(1, Some(2)), (0, Some(2))]);
    }

    #[test]
    fn emphasis_paths_and_unknown_parts_are_left_out() {
        let xml = slide(
            &[shape(3, "A", BOX, None, &["a"])],
            &[
                group(true, &[effect("emph", "clickEffect", &[(3, None)])]),
                group(true, &[effect("path", "clickEffect", &[(3, None)])]),
                group(true, &[effect("entr", "clickEffect", &[(99, None)])]),
            ],
        );
        assert_eq!(built(&xml, &[], SIZE), None);
        assert_eq!(
            built(&slide(&[shape(3, "A", BOX, None, &["a"])], &[]), &[], SIZE),
            None
        );
    }

    #[test]
    fn a_placeholder_takes_its_place_from_the_layout_or_master() {
        let xml = slide(
            &[
                shape(3, "Body", None, Some(("body", "1")), &["a"]),
                shape(4, "Title", None, Some(("title", "9")), &["t"]),
            ],
            &[group(
                true,
                &[effect("entr", "clickEffect", &[(3, None), (4, None)])],
            )],
        );
        let inherited = [
            Placed {
                kind: "body".into(),
                index: Some("1".into()),
                at: [0.5, 0.5, 0.25, 0.25],
            },
            Placed {
                kind: "title".into(),
                index: Some("0".into()),
                at: [0.0, 0.0, 1.0, 0.1],
            },
        ];
        let build = built(&xml, &inherited, SIZE).expect("a build");
        assert_eq!(build.targets[0].at, Some([0.5, 0.5, 0.25, 0.25]));
        assert_eq!(
            build.targets[1].at,
            Some([0.0, 0.0, 1.0, 0.1]),
            "by kind when no index matches"
        );
    }

    #[test]
    fn limits_hold() {
        let shapes: Vec<String> = (0..50)
            .map(|i| shape(10 + i, "S", BOX, None, &["x"]))
            .collect();
        let groups: Vec<String> = (0..80u32)
            .map(|i| {
                group(
                    true,
                    &[effect("entr", "clickEffect", &[(10 + i % 50, None)])],
                )
            })
            .collect();
        let build = built(&slide(&shapes, &groups), &[], SIZE).expect("a build");
        assert!(build.steps <= MAX_STEPS);
        assert!(build.targets.len() <= MAX_TARGETS);
        assert!(build.targets.iter().all(|t| t.from <= build.steps));
    }

    /// A group PowerPoint starts with the slide: it lists a click, and its start.
    fn group_on_begin(effects: &[String]) -> String {
        format!(
            r#"<p:par><p:cTn id="3" fill="hold"><p:stCondLst><p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond></p:stCondLst><p:childTnLst><p:par><p:cTn id="4" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>{}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>"#,
            effects.concat()
        )
    }

    #[test]
    fn a_group_powerpoint_starts_with_the_slide_takes_no_click() {
        let xml = slide(
            &[
                shape(3, "T", BOX, None, &["t"]),
                shape(4, "B", BOX, None, &["b"]),
            ],
            &[
                group_on_begin(&[effect("entr", "withEffect", &[(3, None)])]),
                group(true, &[effect("entr", "clickEffect", &[(4, None)])]),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        assert_eq!(build.steps, 1);
        let from: Vec<_> = build.targets.iter().map(|t| t.from).collect();
        assert_eq!(from, vec![0, 1]);
    }

    #[test]
    fn a_shape_s_fill_built_with_its_bullets_is_a_part_of_its_own() {
        let fill = r#"<p:par><p:cTn id="5" presetID="1" presetClass="entr" presetSubtype="0" fill="hold" nodeType="clickEffect"><p:childTnLst><p:set><p:cBhvr><p:cTn id="9" dur="1"/><p:tgtEl><p:spTgt spid="3"><p:bg/></p:spTgt></p:tgtEl></p:cBhvr></p:set></p:childTnLst></p:cTn></p:par>"#;
        let xml = slide(
            &[shape(3, "Body", BOX, None, &["a", "b"])],
            &[
                group(
                    true,
                    &[
                        fill.to_owned(),
                        effect("entr", "withEffect", &[(3, Some(0))]),
                    ],
                ),
                group(true, &[effect("entr", "clickEffect", &[(3, Some(1))])]),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        let parts: Vec<_> = build
            .targets
            .iter()
            .map(|t| (t.fill, t.paras, t.from))
            .collect();
        assert_eq!(
            parts,
            vec![
                (true, None, 1),
                (false, Some([0, 0]), 1),
                (false, Some([1, 1]), 2)
            ]
        );
    }

    #[test]
    fn a_shape_s_text_goes_with_its_first_part_and_only_when_short() {
        let long = "x".repeat(5000);
        let xml = slide(
            &[
                shape(3, "Body", BOX, None, &["a", "b"]),
                shape(4, "Long", BOX, None, &[&long]),
            ],
            &[
                group(true, &[effect("entr", "clickEffect", &[(3, Some(0))])]),
                group(
                    true,
                    &[effect("entr", "clickEffect", &[(3, Some(1)), (4, None)])],
                ),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        let texts: Vec<usize> = build.targets.iter().map(|t| t.text.len()).collect();
        assert_eq!(texts, vec![2, 0, 0]);
    }

    fn file(ids: &[&str]) -> Vec<u8> {
        let built = slide(
            &[shape(3, "One", BOX, None, &["One"])],
            &[group(true, &[effect("entr", "clickEffect", &[(3, None)])])],
        );
        zipped(ids, &built)
    }

    /// A file listing `ids`, each the relation of the one slide `body`.
    fn zipped(ids: &[&str], body: &str) -> Vec<u8> {
        use std::io::Write;

        let list: String = ids
            .iter()
            .enumerate()
            .map(|(i, id)| format!(r#"<p:sldId id="{}" r:id="{id}"/>"#, 256 + i))
            .collect();
        let rels = r#"<Relationships><Relationship Id="rId1" Type="x/slide" Target="slides/slide1.xml"/></Relationships>"#;
        let parts = [
            (
                "ppt/presentation.xml",
                format!(
                    r#"<p:presentation xmlns:p="p" xmlns:r="r"><p:sldIdLst>{list}</p:sldIdLst><p:sldSz cx="9144000" cy="6858000"/></p:presentation>"#
                ),
            ),
            ("ppt/_rels/presentation.xml.rels", rels.to_owned()),
            ("ppt/slides/slide1.xml", body.to_owned()),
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
    fn a_file_reads_in_slide_order_and_one_listing_a_slide_twice_has_no_builds() {
        let read = slide_builds(&file(&["rId1"])).expect("builds");
        assert_eq!(read.shown, 1);
        assert_eq!(
            read.slides[0].as_ref().map(|b| b.targets[0].at),
            Some(Some([0.1, 0.1, 0.5, 0.2]))
        );
        assert_eq!(slide_builds(&file(&["rId1", "rId1"])), None);
    }

    #[test]
    fn each_slide_s_transition_is_read_with_or_without_builds() {
        use super::super::layers::Change;

        let plain = slide(&[shape(3, "One", BOX, None, &["One"])], &[]).replace(
            "</p:cSld>",
            r#"</p:cSld><p:transition spd="med"><p:fade/></p:transition>"#,
        );
        let read = slide_builds(&zipped(&["rId1"], &plain)).expect("read");
        assert_eq!(read.slides, vec![None]);
        assert_eq!(
            read.transitions,
            vec![Some(Transition {
                effect: Change::Fade,
                dur: 750
            })]
        );
        assert_eq!(
            slide_builds(&file(&["rId1"])).expect("read").transitions,
            vec![None]
        );

        let both = slide(
            &[shape(3, "One", BOX, None, &["One"])],
            &[group(true, &[effect("entr", "clickEffect", &[(3, None)])])],
        )
        .replace(
            "</p:cSld>",
            r#"</p:cSld><p:transition><p:push dir="u"/></p:transition>"#,
        );
        let read = slide_builds(&zipped(&["rId1"], &both)).expect("read");
        assert_eq!(read.slides[0].as_ref().map(|b| b.steps), Some(1));
        assert_eq!(
            read.transitions,
            vec![Some(Transition {
                effect: Change::Push { toward: [0, -1] },
                dur: 500
            })]
        );
    }

    #[test]
    fn a_part_in_a_compatibility_wrapper_is_found_by_its_fallback() {
        let wrapped = format!(
            r#"<mc:AlternateContent xmlns:mc="mc"><mc:Choice Requires="a14">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
            shape(3, "Eq", BOX, None, &["x"]),
            shape(3, "Eq", BOX, None, &["x"]),
        );
        let xml = slide(
            &[wrapped],
            &[group(true, &[effect("entr", "clickEffect", &[(3, None)])])],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        assert_eq!(build.targets[0].at, Some([0.1, 0.1, 0.5, 0.2]));
    }

    fn preset(class: &str, id: u32, subtype: u32, dur: u32, spid: u32) -> String {
        format!(
            r#"<p:par><p:cTn id="5" presetID="{id}" presetClass="{class}" presetSubtype="{subtype}" fill="hold" nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn id="9" dur="{dur}"/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl></p:cBhvr></p:animEffect></p:childTnLst></p:cTn></p:par>"#
        )
    }

    fn timed_group(click: bool, parts: &[(u32, String)]) -> String {
        let delay = if click { "indefinite" } else { "0" };
        let parts: String = parts
            .iter()
            .map(|(delay, effects)| {
                format!(
                    r#"<p:par><p:cTn id="4" fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{effects}</p:childTnLst></p:cTn></p:par>"#
                )
            })
            .collect();
        format!(
            r#"<p:par><p:cTn id="3" fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{parts}</p:childTnLst></p:cTn></p:par>"#
        )
    }

    fn three() -> Vec<String> {
        (3..=5)
            .map(|id| shape(id, "S", BOX, None, &["s"]))
            .collect()
    }

    fn motions(build: &SlideBuild) -> Vec<(Option<Motion>, Option<Motion>)> {
        build.targets.iter().map(|t| (t.enter, t.leave)).collect()
    }

    fn motion(effect: Effect, at: u32, dur: u32) -> Option<Motion> {
        Some(Motion { effect, at, dur })
    }

    #[test]
    fn each_part_comes_as_its_effect_says_when_its_click_has_it_start() {
        let xml = slide(
            &three(),
            &[timed_group(
                true,
                &[
                    (
                        0,
                        preset("entr", 10, 0, 500, 3) + &preset("entr", 2, 8, 750, 4),
                    ),
                    (750, preset("entr", 22, 4, 500, 5)),
                ],
            )],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        assert_eq!(
            motions(&build),
            vec![
                (motion(Effect::Fade, 0, 500), None),
                (motion(Effect::Fly { side: [-1, 0] }, 0, 750), None),
                (motion(Effect::Wipe { side: [0, 1] }, 750, 500), None),
            ]
        );
    }

    #[test]
    fn a_group_after_the_one_before_starts_once_everything_before_it_ends() {
        let xml = slide(
            &three(),
            &[
                timed_group(true, &[(0, preset("emph", 6, 0, 1000, 3))]),
                timed_group(false, &[(0, preset("entr", 10, 0, 500, 4))]),
                timed_group(false, &[(250, preset("exit", 1, 0, 1, 5))]),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        assert_eq!(build.steps, 1);
        assert_eq!(
            motions(&build),
            vec![
                (motion(Effect::Fade, 1000, 500), None),
                (None, motion(Effect::Appear, 1750, 1)),
            ]
        );
        let spans: Vec<_> = build.targets.iter().map(|t| (t.from, t.until)).collect();
        assert_eq!(spans, vec![(1, None), (0, Some(1))]);
    }

    #[test]
    fn a_new_click_starts_its_clock_again() {
        let xml = slide(
            &three(),
            &[
                timed_group(true, &[(0, preset("entr", 10, 0, 2000, 3))]),
                timed_group(true, &[(0, preset("exit", 2, 4, 500, 3))]),
            ],
        );
        let build = built(&xml, &[], SIZE).expect("a build");
        assert_eq!(
            motions(&build),
            vec![(
                motion(Effect::Fade, 0, 2000),
                motion(Effect::Fly { side: [0, 1] }, 0, 500)
            )]
        );
    }

    #[test]
    fn broken_xml_has_no_builds() {
        assert_eq!(built("<p:sld><p:cSld>", &[], SIZE), None);
        assert_eq!(slide_builds(b"not a zip"), None);
    }
}
