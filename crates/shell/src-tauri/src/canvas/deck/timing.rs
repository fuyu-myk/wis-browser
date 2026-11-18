//! How and when the parts of a slide come and go: each part's first
//! entrance and exit by click, the effect PowerPoint names for it, and when
//! it starts and how long it takes after its click, read from the slide's
//! main sequence.

use super::layers::{Effect, Motion, MAX_AT, MAX_DUR, MAX_LAYERS as MAX_TARGETS, MAX_STEPS};
use super::pptx::{unwrapped, Node};

/// Effects one slide's builds are read for.
const MAX_EFFECTS: usize = 200;

/// A part of the slide the main sequence moves.
pub(super) struct Span {
    pub spid: String,
    pub paras: Option<[u32; 2]>,
    pub fill: bool,
    pub from: Option<usize>,
    pub until: Option<usize>,
    pub enter: Option<Motion>,
    pub leave: Option<Motion>,
}

/// Each part's first entrance and exit, by click: a group waiting for a
/// click starts the next step, others join the step they follow once what
/// it started so far ends.
pub(super) fn spans_of(main: &Node) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut step = 0;
    let mut seen = 0;
    let mut ends = 0u32;
    let groups = main.kid("childTnLst").map_or(&[][..], |list| &list.kids);
    for head in unwrapped(groups)
        .into_iter()
        .filter_map(|group| group.kid("cTn"))
    {
        let start = if waits_for_click(head) {
            if step == MAX_STEPS {
                break;
            }

            step += 1;
            ends = 0;
            0
        } else {
            ends.saturating_add(delay_of(head))
        };

        let effects = timed(head);
        for (effect, at, dur) in effects.into_iter().take(MAX_EFFECTS.saturating_sub(seen)) {
            seen += 1;
            let at = start.saturating_add(at).min(MAX_AT);
            ends = ends.max(at + dur);
            let entering = match effect.attr("presetClass") {
                Some("entr") => true,
                Some("exit") => false,
                _ => continue,
            };
            let motion = Motion {
                effect: effect_of(effect, entering),
                at,
                dur,
            };
            for (spid, paras, fill) in effect
                .all(&|n| n.name == "spTgt")
                .into_iter()
                .filter_map(target_of)
            {
                let found = spans
                    .iter()
                    .position(|s| s.spid == spid && s.paras == paras && s.fill == fill);
                let index = match found {
                    Some(index) => index,
                    None if spans.len() < MAX_TARGETS => {
                        spans.push(Span {
                            spid: spid.to_owned(),
                            paras,
                            fill,
                            from: None,
                            until: None,
                            enter: None,
                            leave: None,
                        });
                        spans.len() - 1
                    }
                    None => continue,
                };
                let span = &mut spans[index];
                if entering && span.from.is_none() {
                    span.from = Some(step);
                    span.enter = Some(motion);
                } else if !entering && span.until.is_none() {
                    span.until = Some(step);
                    span.leave = Some(motion);
                }
            }
        }
    }

    spans
}

/// The part an effect moves: its shape, the paragraphs built on their own,
/// or the shape's fill and outline.
fn target_of(target: &Node) -> Option<(&str, Option<[u32; 2]>, bool)> {
    let spid = target.attr("spid")?;
    let fill = target.kid("bg").is_some();
    let paras = target
        .kid("txEl")
        .and_then(|text| text.kid("pRg"))
        .and_then(|range| {
            let first = range.attr("st")?.parse().ok()?;
            let last: u32 = range.attr("end")?.parse().ok()?;
            (last >= first).then_some([first, last])
        })
        .filter(|_| !fill);
    Some((spid, paras, fill))
}

fn waits_for_click(head: &Node) -> bool {
    head.kid("stCondLst").is_some_and(|conds| {
        let conds = conds.named("cond");
        conds.iter().any(|c| c.attr("delay") == Some("indefinite"))
            && !conds.iter().any(|c| c.attr("evt") == Some("onBegin"))
    })
}

/// Each effect under a group's `head`, in file order, with when it starts
/// after the group starts and how long it takes, in milliseconds.
pub(super) fn timed(head: &Node) -> Vec<(&Node, u32, u32)> {
    let mut out = Vec::new();
    effects_in(head, 0, &mut out);
    out
}

/// Effects below a timing node that starts at `begin`: the nodes it runs in
/// parallel each start after their own delay.
fn effects_in<'a>(node: &'a Node, begin: u32, out: &mut Vec<(&'a Node, u32, u32)>) {
    let kids = node.kid("childTnLst").map_or(&[][..], |list| &list.kids);
    for kid in unwrapped(kids).into_iter().filter_map(|kid| kid.kid("cTn")) {
        let start = begin.saturating_add(delay_of(kid)).min(MAX_AT);
        if kid.attr("presetClass").is_some() {
            out.push((kid, start, length_of(kid)));
        } else {
            effects_in(kid, start, out);
        }
    }
}

/// Milliseconds a timing node waits once its parent starts; a wait for a
/// click counts as none.
pub(super) fn delay_of(node: &Node) -> u32 {
    node.kid("stCondLst")
        .into_iter()
        .flat_map(|conds| conds.named("cond"))
        .find_map(|cond| cond.attr("delay")?.parse::<u32>().ok())
        .unwrap_or(0)
}

/// How long an effect plays.
fn length_of(effect: &Node) -> u32 {
    let dur = |node: &Node| node.attr("dur").and_then(|d| d.parse::<u32>().ok());
    effect
        .all(&|n| n.name == "cTn")
        .into_iter()
        .skip(1)
        .filter_map(|behaviour| Some(delay_of(behaviour).saturating_add(dur(behaviour)?)))
        .fold(dur(effect).unwrap_or(0), u32::max)
        .min(MAX_DUR)
}

/// The effect an entrance or exit plays, by its preset and subtype; one
/// Wis does not play fades.
pub(super) fn effect_of(effect: &Node, entering: bool) -> Effect {
    let number = |name| effect.attr(name).and_then(|v| v.parse::<u32>().ok());
    let subtype = number("presetSubtype").unwrap_or(0);
    let side = side_of(subtype);
    match number("presetID") {
        Some(1) => Effect::Appear,
        Some(2) => Effect::Fly {
            side: side.unwrap_or(BOTTOM),
        },
        Some(22) => Effect::Wipe {
            side: side.filter(|side| side.contains(&0)).unwrap_or(BOTTOM),
        },
        Some(23) => Effect::Zoom {
            scale: zoom_scale(subtype, entering),
            fade: false,
        },
        Some(53) => Effect::Zoom {
            scale: 0.0,
            fade: true,
        },
        _ => Effect::Fade,
    }
}

/// PowerPoint's default side.
const BOTTOM: [i8; 2] = [0, 1];

/// The side a subtype names: top 1, right 2, bottom 4 and left 8, a
/// corner as the sum of its sides.
fn side_of(subtype: u32) -> Option<[i8; 2]> {
    let x = match subtype & 0b1010 {
        0 => 0,
        2 => 1,
        8 => -1,
        _ => return None,
    };
    let y = match subtype & 0b0101 {
        0 => 0,
        1 => -1,
        4 => 1,
        _ => return None,
    };
    (subtype <= 0b1111 && (x, y) != (0, 0)).then_some([x, y])
}

/// How big a zoom starts when it brings a part, or ends when it takes one.
fn zoom_scale(subtype: u32, entering: bool) -> f64 {
    let small = entering != (subtype & 32 != 0);
    match (small, subtype & 256 != 0) {
        (true, false) => 0.0,
        (true, true) => 2.0 / 3.0,
        (false, false) => 4.0,
        (false, true) => 4.0 / 3.0,
    }
}

#[cfg(test)]
mod tests {
    use super::super::pptx::tree;
    use super::*;

    /// The one element `xml` holds.
    fn node(xml: &str) -> Node {
        tree(xml).expect("parsed").kids.remove(0)
    }

    fn effect(preset: u32, subtype: u32) -> Node {
        let xml = format!(
            r#"<p:cTn xmlns:p="p" presetID="{preset}" presetClass="entr" presetSubtype="{subtype}"/>"#
        );
        node(&xml)
    }

    #[test]
    fn presets_play_as_their_effects() {
        let cases = [
            (1, 0, true, Effect::Appear),
            (1, 0, false, Effect::Appear),
            (10, 0, true, Effect::Fade),
            (2, 4, true, Effect::Fly { side: [0, 1] }),
            (2, 8, false, Effect::Fly { side: [-1, 0] }),
            (2, 9, true, Effect::Fly { side: [-1, -1] }),
            (2, 6, true, Effect::Fly { side: [1, 1] }),
            (2, 0, true, Effect::Fly { side: [0, 1] }),
            (2, 5, true, Effect::Fly { side: [0, 1] }),
            (22, 1, true, Effect::Wipe { side: [0, -1] }),
            (22, 2, false, Effect::Wipe { side: [1, 0] }),
            (22, 9, true, Effect::Wipe { side: [0, 1] }),
            (31, 0, true, Effect::Fade),
        ];
        for (preset, subtype, entering, played) in cases {
            assert_eq!(
                effect_of(&effect(preset, subtype), entering),
                played,
                "{preset} {subtype} {entering}"
            );
        }
        let bare = node(r#"<p:cTn xmlns:p="p" presetClass="exit"/>"#);
        assert_eq!(effect_of(&bare, false), Effect::Fade);
    }

    #[test]
    fn zooms_grow_or_shrink_as_their_subtype_says() {
        let zoom = |scale: f64| Effect::Zoom { scale, fade: false };
        let cases = [
            (16, true, zoom(0.0)),
            (32, true, zoom(4.0)),
            (272, true, zoom(2.0 / 3.0)),
            (288, true, zoom(4.0 / 3.0)),
            (528, true, zoom(0.0)),
            (16, false, zoom(4.0)),
            (32, false, zoom(0.0)),
            (272, false, zoom(4.0 / 3.0)),
            (288, false, zoom(2.0 / 3.0)),
        ];
        for (subtype, entering, played) in cases {
            assert_eq!(
                effect_of(&effect(23, subtype), entering),
                played,
                "{subtype} {entering}"
            );
        }
        for entering in [true, false] {
            assert_eq!(
                effect_of(&effect(53, 16), entering),
                Effect::Zoom {
                    scale: 0.0,
                    fade: true
                }
            );
        }
    }

    /// An effect waiting `delay` with behaviours of `(delay, dur)`.
    fn timed_effect(delay: &str, behaviours: &[(u32, &str)]) -> String {
        let behaviours: String = behaviours
            .iter()
            .map(|(delay, dur)| {
                format!(
                    r#"<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn id="9" dur="{dur}"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid="3"/></p:tgtEl></p:cBhvr></p:animEffect>"#
                )
            })
            .collect();
        format!(
            r#"<p:par><p:cTn id="5" presetID="10" presetClass="entr" presetSubtype="0" fill="hold" nodeType="clickEffect"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{behaviours}</p:childTnLst></p:cTn></p:par>"#
        )
    }

    /// A group waiting `delay`, holding parallel parts that wait their own.
    fn group(delay: &str, parts: &[(&str, String)]) -> Node {
        let parts: String = parts
            .iter()
            .map(|(delay, inner)| {
                format!(
                    r#"<p:par><p:cTn id="4" fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{inner}</p:childTnLst></p:cTn></p:par>"#
                )
            })
            .collect();
        let xml = format!(
            r#"<p:cTn xmlns:p="p" id="3" fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{parts}</p:childTnLst></p:cTn>"#
        );
        node(&xml)
    }

    fn times(head: &Node) -> Vec<(u32, u32)> {
        timed(head).iter().map(|&(_, at, dur)| (at, dur)).collect()
    }

    #[test]
    fn effects_with_the_click_start_together_and_after_it_once_the_one_before_ends() {
        let head = group(
            "indefinite",
            &[
                (
                    "0",
                    timed_effect("0", &[(0, "1"), (0, "500")]) + &timed_effect("0", &[(0, "750")]),
                ),
                ("750", timed_effect("250", &[(0, "1"), (0, "500")])),
            ],
        );
        assert_eq!(times(&head), vec![(0, 500), (0, 750), (1000, 500)]);
        assert_eq!(delay_of(&head), 0, "a wait for a click is no delay");
    }

    #[test]
    fn an_effect_lasts_until_its_last_behaviour_ends() {
        let head = group("0", &[("0", timed_effect("0", &[(200, "500"), (0, "1")]))]);
        assert_eq!(times(&head), vec![(0, 700)]);
        let endless = group("0", &[("0", timed_effect("0", &[(0, "indefinite")]))]);
        assert_eq!(times(&endless), vec![(0, 0)]);
    }

    #[test]
    fn long_waits_and_lengths_are_cut_to_their_limits() {
        let head = group(
            "0",
            &[("999999", timed_effect("999999", &[(999_999, "999999")]))],
        );
        assert_eq!(times(&head), vec![(MAX_AT, MAX_DUR)]);
        assert_eq!(delay_of(&group("2500", &[])), 2500);
    }

    #[test]
    fn a_group_powerpoint_starts_with_the_slide_waits_only_its_delay_after_it() {
        let xml = r#"<p:cTn xmlns:p="p" id="3" fill="hold"><p:stCondLst><p:cond delay="indefinite"/><p:cond evt="onBegin" delay="300"><p:tn val="2"/></p:cond></p:stCondLst></p:cTn>"#;
        assert_eq!(delay_of(&node(xml)), 300);
    }

    /// A group in the main sequence, started as `conds` say, of parallel
    /// parts that each wait their delay.
    fn par(conds: &str, parts: &[(&str, String)]) -> String {
        let parts: String = parts
            .iter()
            .map(|(delay, inner)| {
                format!(
                    r#"<p:par><p:cTn id="4" fill="hold"><p:stCondLst><p:cond delay="{delay}"/></p:stCondLst><p:childTnLst>{inner}</p:childTnLst></p:cTn></p:par>"#
                )
            })
            .collect();
        format!(
            r#"<p:par><p:cTn id="3" fill="hold"><p:stCondLst>{conds}</p:stCondLst><p:childTnLst>{parts}</p:childTnLst></p:cTn></p:par>"#
        )
    }

    const CLICK: &str = r#"<p:cond delay="indefinite"/>"#;

    fn main_of(groups: &[String]) -> Node {
        node(&format!(
            r#"<p:cTn xmlns:p="p" id="2" nodeType="mainSeq"><p:childTnLst>{}</p:childTnLst></p:cTn>"#,
            groups.concat()
        ))
    }

    fn wrapped(choice: &str, fallback: &str) -> String {
        format!(
            r#"<mc:AlternateContent xmlns:mc="mc"><mc:Choice Requires="p14">{choice}</mc:Choice><mc:Fallback>{fallback}</mc:Fallback></mc:AlternateContent>"#
        )
    }

    #[test]
    fn an_effect_or_group_in_a_compatibility_wrapper_counts_once_as_its_fallback() {
        let choice = timed_effect("0", &[(0, "900")]);
        let fallback = timed_effect("0", &[(0, "500")]);
        let head = group("indefinite", &[("0", wrapped(&choice, &fallback))]);
        assert_eq!(times(&head), vec![(0, 500)]);

        let click = |spid: &str| {
            let effect = timed_effect("0", &[(0, "500")])
                .replace(r#"spid="3""#, &format!(r#"spid="{spid}""#));
            par(CLICK, &[("0", effect)])
        };
        let spans = spans_of(&main_of(&[wrapped(&click("8"), &click("3"))]));
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].spid.as_str(), spans[0].from), ("3", Some(1)));
    }

    #[test]
    fn a_part_the_slide_brings_waits_the_delay_its_group_gives() {
        let on_begin = r#"<p:cond delay="indefinite"/><p:cond evt="onBegin" delay="400"><p:tn val="2"/></p:cond>"#;
        let spans = spans_of(&main_of(&[par(
            on_begin,
            &[("100", timed_effect("0", &[(0, "500")]))],
        )]));
        assert_eq!(spans[0].from, Some(0));
        assert_eq!(
            spans[0].enter,
            Some(Motion {
                effect: Effect::Fade,
                at: 500,
                dur: 500
            })
        );
    }

    #[test]
    fn a_group_after_a_long_one_starts_no_later_than_the_limit() {
        let other = timed_effect("0", &[(0, "500")]).replace(r#"spid="3""#, r#"spid="4""#);
        let spans = spans_of(&main_of(&[
            par(CLICK, &[("59000", timed_effect("0", &[(0, "5000")]))]),
            par(r#"<p:cond delay="10000"/>"#, &[("0", other)]),
        ]));
        assert_eq!(spans[0].enter.map(|m| (m.at, m.dur)), Some((59_000, 5000)));
        assert_eq!(spans[1].enter.map(|m| (m.at, m.dur)), Some((MAX_AT, 500)));
    }

    #[test]
    fn every_effect_read_is_one_the_parent_accepts() {
        for preset in 0..=64u32 {
            for subtype in 0..=1023u32 {
                let effect = Node {
                    name: "cTn".into(),
                    attrs: vec![
                        ("presetID".into(), preset.to_string()),
                        ("presetSubtype".into(), subtype.to_string()),
                    ],
                    ..Node::default()
                };
                for entering in [true, false] {
                    let motion = Motion {
                        effect: effect_of(&effect, entering),
                        at: MAX_AT,
                        dur: MAX_DUR,
                    };
                    assert!(motion.fits(), "{preset} {subtype} {entering}");
                }
            }
        }
    }
}
