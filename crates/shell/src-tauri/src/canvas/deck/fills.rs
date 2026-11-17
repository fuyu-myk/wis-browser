//! Shapes filled with a stretched picture, for each slide Quick Look shows.
//! Tiled fills are left as Quick Look draws them.

use std::collections::HashMap;

use super::notes::part;
use super::pptx::{
    self, find_place, from_layouts, inherited, place_of, placeholder, top_shapes, tree, Node,
    Placed, Presentation,
};

/// Stretched fills one slide may list.
const MAX_FILLS: usize = 40;

#[derive(Debug, PartialEq)]
pub(super) struct Fills {
    /// Slides the file shows, which must match what Quick Look drew.
    pub shown: usize,
    /// The places of the first [`super::MAX_SLIDES`] of them, as
    /// fractions of the slide.
    pub slides: Vec<Vec<[f64; 4]>>,
}

/// The stretched fills of the shown slides, their layouts' and masters'
/// too, or None when the file cannot be read as a presentation.
pub(super) fn stretched_fills(bytes: &[u8]) -> Option<Fills> {
    let Presentation {
        mut file,
        size,
        shown,
        slides,
    } = pptx::open(bytes)?;
    let (mut places, mut layouts) = (HashMap::new(), HashMap::new());
    let slides = slides
        .iter()
        .map(|slide| {
            let mut fills = from_layouts(&mut file, slide, &mut layouts, |root| {
                stretched(root, &[], size)
            });
            if let Some(root) = part(&mut file, slide)
                .filter(|xml| xml.contains("blipFill"))
                .and_then(|xml| tree(&xml))
            {
                let inherited = inherited(&mut file, slide, size, &mut places);
                fills.extend(stretched(&root, &inherited, size));
            }
            fills.truncate(MAX_FILLS);
            fills
        })
        .collect();
    Some(Fills { shown, slides })
}

/// The places of a part's top-level shapes filled with a stretched picture.
fn stretched(root: &Node, inherited: &[Placed], size: [f64; 2]) -> Vec<[f64; 4]> {
    top_shapes(root)
        .into_iter()
        .filter(|shape| shape.name == "sp")
        .filter(|shape| {
            let fill = shape.kid("spPr").and_then(|props| props.kid("blipFill"));
            fill.is_some_and(|fill| fill.kid("stretch").is_some())
        })
        .filter_map(|shape| {
            place_of(shape, size).or_else(|| {
                let (kind, index) = placeholder(shape.kids.first()?)?;
                find_place(inherited, &kind, index.as_deref())
            })
        })
        .take(MAX_FILLS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::pptx::tree;
    use super::*;

    const SIZE: [f64; 2] = [9_144_000.0, 6_858_000.0];

    fn filled(id: u32, fill: &str, at: Option<[i64; 4]>, ph: Option<(&str, &str)>) -> String {
        let place = at.map_or(String::new(), |[x, y, w, h]| {
            format!(r#"<a:xfrm><a:off x="{x}" y="{y}"/><a:ext cx="{w}" cy="{h}"/></a:xfrm>"#)
        });
        let ph = ph.map_or(String::new(), |(kind, idx)| {
            format!(r#"<p:ph type="{kind}" idx="{idx}"/>"#)
        });
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="S"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{place}{fill}</p:spPr></p:sp>"#
        )
    }

    const STRETCH: &str =
        r#"<a:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#;
    const TILE: &str = r#"<a:blipFill><a:blip r:embed="rId2"/><a:tile tx="0" ty="0" sx="50000" sy="50000"/></a:blipFill>"#;
    const SOLID: &str = r#"<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill>"#;

    fn part(shapes: &[String]) -> Node {
        tree(&format!(
            r#"<p:sld xmlns:a="a" xmlns:p="p" xmlns:r="r"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/></p:nvGrpSpPr><p:grpSpPr/>{}</p:spTree></p:cSld></p:sld>"#,
            shapes.concat()
        ))
        .unwrap()
    }

    const BOX: Option<[i64; 4]> = Some([914_400, 685_800, 4_572_000, 1_371_600]);

    #[test]
    fn a_shape_filled_with_a_stretched_picture_is_listed_by_its_place() {
        let root = part(&[
            filled(2, STRETCH, BOX, None),
            filled(3, TILE, BOX, None),
            filled(4, SOLID, BOX, None),
        ]);
        assert_eq!(stretched(&root, &[], SIZE), vec![[0.1, 0.1, 0.5, 0.2]]);
    }

    #[test]
    fn a_filled_placeholder_takes_its_layout_s_place() {
        let root = part(&[filled(2, STRETCH, None, Some(("pic", "13")))]);
        let inherited = [Placed {
            kind: "pic".into(),
            index: Some("13".into()),
            at: [0.2, 0.3, 0.4, 0.5],
        }];
        assert_eq!(
            stretched(&root, &inherited, SIZE),
            vec![[0.2, 0.3, 0.4, 0.5]]
        );
        assert_eq!(stretched(&root, &[], SIZE), Vec::<[f64; 4]>::new());
    }

    #[test]
    fn a_wrapped_shape_counts_as_the_fallback_quick_look_draws() {
        let wrapped = format!(
            r#"<mc:AlternateContent xmlns:mc="mc"><mc:Choice Requires="a14">{}</mc:Choice><mc:Fallback>{}</mc:Fallback></mc:AlternateContent>"#,
            filled(5, SOLID, BOX, None),
            filled(5, STRETCH, Some([0, 0, 914_400, 685_800]), None),
        );
        assert_eq!(
            stretched(&part(&[wrapped]), &[], SIZE),
            vec![[0.0, 0.0, 0.1, 0.1]]
        );
        let choice_only = format!(
            r#"<mc:AlternateContent xmlns:mc="mc"><mc:Choice Requires="p14">{}</mc:Choice></mc:AlternateContent>"#,
            filled(6, STRETCH, BOX, None),
        );
        assert_eq!(
            stretched(&part(&[choice_only]), &[], SIZE),
            vec![[0.1, 0.1, 0.5, 0.2]]
        );
    }

    #[test]
    fn a_slide_lists_only_so_many() {
        let shapes: Vec<String> = (0..60)
            .map(|i| filled(10 + i, STRETCH, BOX, None))
            .collect();
        assert_eq!(stretched(&part(&shapes), &[], SIZE).len(), MAX_FILLS);
    }

    #[test]
    fn a_file_that_is_no_presentation_has_none() {
        assert_eq!(stretched_fills(b"not a zip"), None);
    }
}
