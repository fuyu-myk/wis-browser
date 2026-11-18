//! A slide's transition, read from the slide's part. Fade, push and wipe
//! play as configured. Other transitions besides no kind and cut fade in.

use super::layers::{Change, Transition, MAX_DUR};
use super::pptx::Node;

/// The transition of a slide whose parsed part is `root`.
pub(super) fn transition_of(root: &Node) -> Option<Transition> {
    let transition = root
        .kid("sld")?
        .kids
        .iter()
        .find_map(|kid| match kid.name.as_str() {
            "transition" => Some(kid),
            "AlternateContent" => kid
                .named("Choice")
                .into_iter()
                .chain(kid.kid("Fallback"))
                .find_map(|branch| branch.kid("transition")),
            _ => None,
        })?;
    let kind = transition
        .kids
        .iter()
        .find(|kid| !matches!(kid.name.as_str(), "sndAc" | "extLst"))?;
    let effect = match kind.name.as_str() {
        "cut" => return None,
        "push" => Change::Push {
            toward: toward_of(kind.attr("dir")),
        },
        "wipe" => Change::Wipe {
            toward: toward_of(kind.attr("dir")),
        },
        _ => Change::Fade,
    };
    Some(Transition {
        effect,
        dur: length_of(transition),
    })
}

/// The way a push or wipe moves: left unless the file says otherwise.
fn toward_of(dir: Option<&str>) -> [i8; 2] {
    match dir {
        Some("r") => [1, 0],
        Some("u") => [0, -1],
        Some("d") => [0, 1],
        _ => [-1, 0],
    }
}

/// Milliseconds a transition takes, else by its speed, fast unless
/// the file says otherwise.
fn length_of(transition: &Node) -> u32 {
    let given = transition.attr("dur").and_then(|d| d.parse::<u32>().ok());
    let by_speed = match transition.attr("spd") {
        Some("slow") => 1000,
        Some("med") => 750,
        _ => 500,
    };
    given.unwrap_or(by_speed).min(MAX_DUR)
}

#[cfg(test)]
mod tests {
    use super::super::pptx::tree;
    use super::*;

    fn slide(transition: &str) -> Option<Transition> {
        let xml = format!(
            r#"<p:sld xmlns:p="p" xmlns:p14="p14" xmlns:mc="mc"><p:cSld><p:spTree/></p:cSld><p:clrMapOvr/>{transition}<p:timing/></p:sld>"#
        );
        transition_of(&tree(&xml).expect("parsed"))
    }

    fn played(effect: Change, dur: u32) -> Option<Transition> {
        Some(Transition { effect, dur })
    }

    #[test]
    fn fades_push_and_wipes_play_the_way_the_file_says() {
        assert_eq!(
            slide(r#"<p:transition><p:fade/></p:transition>"#),
            played(Change::Fade, 500)
        );
        assert_eq!(
            slide(r#"<p:transition spd="med"><p:push dir="u"/></p:transition>"#),
            played(Change::Push { toward: [0, -1] }, 750)
        );
        assert_eq!(
            slide(r#"<p:transition spd="slow"><p:wipe dir="d"/></p:transition>"#),
            played(Change::Wipe { toward: [0, 1] }, 1000)
        );
        assert_eq!(
            slide(r#"<p:transition><p:wipe dir="r"/></p:transition>"#),
            played(Change::Wipe { toward: [1, 0] }, 500)
        );
    }

    #[test]
    fn a_push_or_wipe_without_a_way_moves_left() {
        assert_eq!(
            slide(r#"<p:transition><p:push/></p:transition>"#),
            played(Change::Push { toward: [-1, 0] }, 500)
        );
        assert_eq!(
            slide(r#"<p:transition><p:wipe dir="sideways"/></p:transition>"#),
            played(Change::Wipe { toward: [-1, 0] }, 500)
        );
    }

    #[test]
    fn any_other_transition_fades_and_a_cut_or_none_just_shows_the_slide() {
        assert_eq!(
            slide(r#"<p:transition spd="slow"><p:split orient="vert" dir="in"/></p:transition>"#),
            played(Change::Fade, 1000)
        );
        assert_eq!(slide(r#"<p:transition><p:cut/></p:transition>"#), None);
        assert_eq!(slide(r#"<p:transition advTm="3000"/>"#), None);
        assert_eq!(slide(""), None);
    }

    #[test]
    fn a_sound_with_the_transition_is_passed_over() {
        let sound = r#"<p:sndAc><p:stSnd><p:snd r:embed="rId2" name="chime"/></p:stSnd></p:sndAc>"#;
        assert_eq!(
            slide(&format!(
                r#"<p:transition>{sound}<p:wipe dir="u"/></p:transition>"#
            )),
            played(Change::Wipe { toward: [0, -1] }, 500)
        );
    }

    #[test]
    fn the_choice_of_a_compatibility_wrapper_gives_the_kind_and_exact_length() {
        let wrapped = |choice: &str, fallback: &str| {
            format!(
                r#"<mc:AlternateContent><mc:Choice Requires="p14"><p:transition spd="slow" p14:dur="1250">{choice}</p:transition></mc:Choice><mc:Fallback><p:transition spd="slow">{fallback}</p:transition></mc:Fallback></mc:AlternateContent>"#
            )
        };
        assert_eq!(
            slide(&wrapped(r#"<p:push dir="u"/>"#, r#"<p:push dir="u"/>"#)),
            played(Change::Push { toward: [0, -1] }, 1250)
        );
        assert_eq!(
            slide(&wrapped(r#"<p14:vortex dir="r"/>"#, "<p:fade/>")),
            played(Change::Fade, 1250)
        );
        let fallback_only = r#"<mc:AlternateContent><mc:Fallback><p:transition spd="med"><p:wipe/></p:transition></mc:Fallback></mc:AlternateContent>"#;
        assert_eq!(
            slide(fallback_only),
            played(Change::Wipe { toward: [-1, 0] }, 750)
        );
    }

    #[test]
    fn a_long_transition_is_cut_to_the_limit() {
        assert_eq!(
            slide(r#"<p:transition p14:dur="999999"><p:fade/></p:transition>"#),
            played(Change::Fade, MAX_DUR)
        );
    }

    #[test]
    fn a_sound_alone_a_bad_length_or_an_empty_choice_are_read_sensibly() {
        let sound = r#"<p:sndAc><p:endSnd/></p:sndAc>"#;
        assert_eq!(
            slide(&format!("<p:transition>{sound}</p:transition>")),
            None
        );
        assert_eq!(
            slide(r#"<p:transition spd="slow" p14:dur="soon"><p:fade/></p:transition>"#),
            played(Change::Fade, 1000)
        );
        let empty_choice = r#"<mc:AlternateContent><mc:Choice Requires="p14"/><mc:Fallback><p:transition><p:push dir="d"/></p:transition></mc:Fallback></mc:AlternateContent>"#;
        assert_eq!(
            slide(empty_choice),
            played(Change::Push { toward: [0, 1] }, 500)
        );
    }

    #[test]
    fn every_transition_read_is_one_the_parent_accepts() {
        let kinds = ["fade", "push", "wipe", "split", "p14:vortex", "cut"];
        let dirs = [
            "",
            r#" dir="l""#,
            r#" dir="r""#,
            r#" dir="u""#,
            r#" dir="d""#,
            r#" dir="lu""#,
            r#" dir="x""#,
        ];
        let lengths = [
            "",
            r#" spd="slow""#,
            r#" p14:dur="0""#,
            r#" p14:dur="4294967295""#,
        ];
        for kind in kinds {
            for dir in dirs {
                for length in lengths {
                    let xml = format!("<p:transition{length}><{kind}{dir}/></p:transition>");
                    if let Some(read) = slide(&xml) {
                        assert!(read.fits(), "{xml}");
                    }
                }
            }
        }
    }
}
