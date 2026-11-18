//! A slide's builds between the renderer and the page: the slide drawn with
//! its animated parts left out, each part drawn alone over a clear ground,
//! and the click each comes and goes at. The renderer reads untrusted files,
//! so everything it sends is checked again here before it is kept.

use base64::Engine;
use serde::{Deserialize, Serialize};
use wis_core::canvas::image::{ImageBytes, ImageType};

use super::{SlideImage, FULL_SIDE, MAX_FULL_BYTES};

/// Clicks one slide's builds may take.
pub(super) const MAX_STEPS: usize = 60;
/// Parts one slide may animate.
pub(super) const MAX_LAYERS: usize = 40;
pub(super) const MAX_BUILD_BYTES: usize = 24 * 1024 * 1024;
/// Latest an effect may start after its click, in milliseconds.
pub(super) const MAX_AT: u32 = 60_000;
/// Duration an effect may take, in milliseconds.
pub(super) const MAX_DUR: u32 = 20_000;
/// Furthest a zoom may scale a part.
const MAX_SCALE: f64 = 4.0;

/// How a part comes or goes, and when after its click.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    #[serde(flatten)]
    pub effect: Effect,
    /// Milliseconds after the click it starts.
    pub at: u32,
    /// Milliseconds it takes.
    pub dur: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "lowercase")]
pub enum Effect {
    Appear,
    Fade,
    /// From or off the side `[x, y]` points at, each -1, 0 or 1.
    Fly {
        side: [i8; 2],
    },
    /// Shown or hidden from the side `[x, y]` points at.
    Wipe {
        side: [i8; 2],
    },
    /// From or to `scale` times its size, fading too when `fade`.
    Zoom {
        scale: f64,
        fade: bool,
    },
}

impl Motion {
    pub(super) fn fits(&self) -> bool {
        let unit = |n: i8| (-1..=1).contains(&n);
        let side = |[x, y]: [i8; 2]| unit(x) && unit(y) && (x, y) != (0, 0);
        self.at <= MAX_AT
            && self.dur <= MAX_DUR
            && match self.effect {
                Effect::Appear | Effect::Fade => true,
                Effect::Fly { side: s } => side(s),
                Effect::Wipe { side: s } => side(s) && s.contains(&0),
                Effect::Zoom { scale, .. } => (0.0..=MAX_SCALE).contains(&scale),
            }
    }
}

/// A slide's transition.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    #[serde(flatten)]
    pub effect: Change,
    /// In milliseconds.
    pub dur: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "effect", rename_all = "lowercase")]
pub enum Change {
    Fade,
    /// The way `[x, y]` the slides move, y down as on screen, one of them 0
    /// and the other -1 or 1.
    Push {
        toward: [i8; 2],
    },
    Wipe {
        toward: [i8; 2],
    },
}

impl Transition {
    pub(super) fn fits(&self) -> bool {
        let unit = |n: i8| (-1..=1).contains(&n);
        let straight = |[x, y]: [i8; 2]| unit(x) && unit(y) && (x == 0) != (y == 0);
        self.dur <= MAX_DUR
            && match self.effect {
                Change::Fade => true,
                Change::Push { toward } | Change::Wipe { toward } => straight(toward),
            }
    }
}

/// A slide's builds as the renderer writes them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct PageBuild {
    pub steps: usize,
    /// The slide without its animated parts: a JPEG the size of the slide.
    pub base: String,
    pub layers: Vec<PageLayer>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct PageLayer {
    /// The part alone over a clear ground: a PNG.
    pub png: String,
    /// Left, top, width and height as fractions of the slide.
    pub at: [f64; 4],
    pub from: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enter: Option<Motion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leave: Option<Motion>,
}

/// A slide's builds as the page gets them.
#[derive(Debug, PartialEq, Serialize)]
pub struct Build {
    pub steps: usize,
    pub base: SlideImage,
    pub layers: Vec<Layer>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Layer {
    pub image: SlideImage,
    pub at: [f64; 4],
    pub from: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enter: Option<Motion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leave: Option<Motion>,
}

/// The pictures of a build that passed its checks, to be kept.
#[derive(Debug)]
pub(super) struct Checked {
    pub steps: usize,
    pub base: ImageBytes,
    pub layers: Vec<(ImageBytes, (u32, u32), PageLayer)>,
}

impl Checked {
    pub fn bytes(&self) -> usize {
        self.base.bytes.len()
            + self
                .layers
                .iter()
                .map(|(image, ..)| image.bytes.len())
                .sum::<usize>()
    }
}

/// A build the renderer sent for a `w` by `h` slide; None when it is too big
/// to keep.
pub(super) fn checked(build: PageBuild, w: u32, h: u32) -> Result<Option<Checked>, &'static str> {
    if build.steps > MAX_STEPS || build.layers.is_empty() || build.layers.len() > MAX_LAYERS {
        return Err("it sent builds out of bounds");
    }

    let base = match picture(&build.base, ImageType::Jpeg) {
        Picture::TooBig => return Ok(None),
        Picture::Bad => None,
        Picture::Fine(base) => Some(base),
    }
    .filter(|base| super::jpeg_size(&base.bytes) == Some((w, h)))
    .ok_or("its slide without builds is not the slide's size")?;

    let mut total = base.bytes.len();
    let mut layers = Vec::with_capacity(build.layers.len());
    for layer in build.layers {
        let fits = |n: f64| n.is_finite() && (0.0..=1.0).contains(&n);
        let [x, y, lw, lh] = layer.at;
        let placed = layer.at.iter().all(|&n| fits(n))
            && lw > 0.0
            && lh > 0.0
            && x + lw <= 1.001
            && y + lh <= 1.001;
        let timed = layer.from <= build.steps
            && layer
                .until
                .is_none_or(|until| until > layer.from && until <= build.steps)
            && layer.enter.iter().chain(&layer.leave).all(Motion::fits)
            && (layer.leave.is_none() || layer.until.is_some());
        if !placed || !timed {
            return Err("it sent a part out of bounds");
        }

        let image = match picture(&layer.png, ImageType::Png) {
            Picture::TooBig => return Ok(None),
            Picture::Bad => return Err("it sent a part that is not a PNG"),
            Picture::Fine(image) => image,
        };
        let size = png_size(&image.bytes)
            .filter(|&(pw, ph)| pw.min(ph) >= 1 && pw.max(ph) <= FULL_SIDE)
            .ok_or("it sent a part of the wrong size")?;
        total += image.bytes.len();
        if total > MAX_BUILD_BYTES {
            return Ok(None);
        }

        layers.push((
            image,
            size,
            PageLayer {
                png: String::new(),
                ..layer
            },
        ));
    }

    Ok(Some(Checked {
        steps: build.steps,
        base,
        layers,
    }))
}

/// Keeps a checked build's pictures for a `w` by `h` slide.
pub(super) fn kept(
    build: Checked,
    w: u32,
    h: u32,
    keep: impl Fn(ImageBytes) -> wis_core::WisResult<String>,
) -> wis_core::WisResult<Build> {
    let base = SlideImage {
        id: keep(build.base)?,
        w,
        h,
    };
    let layers = build
        .layers
        .into_iter()
        .map(|(image, (lw, lh), layer)| {
            Ok(Layer {
                image: SlideImage {
                    id: keep(image)?,
                    w: lw,
                    h: lh,
                },
                at: layer.at,
                from: layer.from,
                until: layer.until,
                enter: layer.enter,
                leave: layer.leave,
            })
        })
        .collect::<wis_core::WisResult<Vec<_>>>()?;
    Ok(Build {
        steps: build.steps,
        base,
        layers,
    })
}

enum Picture {
    Fine(ImageBytes),
    TooBig,
    Bad,
}

/// A picture the renderer wrote, by its bytes: too big to keep, or not of `kind`.
fn picture(data: &str, kind: ImageType) -> Picture {
    if data.len() > MAX_FULL_BYTES.div_ceil(3) * 4 {
        return Picture::TooBig;
    }
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) else {
        return Picture::Bad;
    };
    if bytes.len() > MAX_FULL_BYTES {
        return Picture::TooBig;
    }
    match ImageBytes::read(bytes, MAX_FULL_BYTES) {
        Some(image) if image.kind == kind => Picture::Fine(image),
        _ => Picture::Bad,
    }
}

/// The width and height a PNG's header gives.
pub(super) fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    Some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    /// A JPEG whose frame header says `w` by `h`.
    fn jpeg(w: u16, h: u16) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
        out.extend(h.to_be_bytes());
        out.extend(w.to_be_bytes());
        out.extend([3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        out.extend([0xFF, 0xD9]);
        out
    }

    /// A PNG whose header says `w` by `h`.
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR".to_vec();
        out.extend(w.to_be_bytes());
        out.extend(h.to_be_bytes());
        out.extend([8, 6, 0, 0, 0]);
        out
    }

    fn layer(at: [f64; 4], from: usize, until: Option<usize>) -> PageLayer {
        PageLayer {
            png: b64(&png(200, 100)),
            at,
            from,
            until,
            enter: None,
            leave: None,
        }
    }

    fn moved(effect: Effect, at: u32, dur: u32) -> PageLayer {
        PageLayer {
            enter: Some(Motion { effect, at, dur }),
            ..layer([0.1, 0.1, 0.5, 0.2], 1, Some(2))
        }
    }

    #[test]
    fn a_motion_is_written_flat_with_its_effect_named() {
        let fly = Motion {
            effect: Effect::Fly { side: [-1, 1] },
            at: 500,
            dur: 750,
        };
        let json = serde_json::to_string(&fly).expect("written");
        assert_eq!(json, r#"{"effect":"fly","side":[-1,1],"at":500,"dur":750}"#);
        assert_eq!(serde_json::from_str::<Motion>(&json).expect("read"), fly);
        let zoom = r#"{"effect":"zoom","scale":0.0,"fade":true,"at":0,"dur":500}"#;
        assert_eq!(
            serde_json::from_str::<Motion>(zoom).expect("read").effect,
            Effect::Zoom {
                scale: 0.0,
                fade: true
            }
        );
        assert!(serde_json::from_str::<Motion>(r#"{"effect":"spin","at":0,"dur":1}"#).is_err());
    }

    #[test]
    fn a_transition_is_written_flat_and_kept_within_its_bounds() {
        let push = Transition {
            effect: Change::Push { toward: [0, -1] },
            dur: 1250,
        };
        let json = serde_json::to_string(&push).expect("written");
        assert_eq!(json, r#"{"effect":"push","toward":[0,-1],"dur":1250}"#);
        assert_eq!(
            serde_json::from_str::<Transition>(&json).expect("read"),
            push
        );
        let fits = |effect, dur| Transition { effect, dur }.fits();
        assert!(fits(Change::Fade, MAX_DUR));
        assert!(fits(Change::Wipe { toward: [1, 0] }, 0));
        assert!(!fits(Change::Fade, MAX_DUR + 1));
        for toward in [[0, 0], [1, 1], [2, 0], [i8::MIN, 0], [0, i8::MIN]] {
            assert!(!fits(Change::Push { toward }, 500), "{toward:?}");
            assert!(!fits(Change::Wipe { toward }, 500), "{toward:?}");
        }
        assert!(serde_json::from_str::<Transition>(r#"{"effect":"vortex","dur":1}"#).is_err());
    }

    #[test]
    fn motions_within_bounds_pass_with_their_part() {
        for effect in [
            Effect::Appear,
            Effect::Fade,
            Effect::Fly { side: [1, -1] },
            Effect::Wipe { side: [0, 1] },
            Effect::Zoom {
                scale: 4.0,
                fade: false,
            },
        ] {
            let mut part = moved(effect, MAX_AT, MAX_DUR);
            part.leave = part.enter;
            let kept = checked(build(vec![part]), 2048, 1152)
                .expect("checked")
                .expect("kept");
            let made = kept_build(kept);
            assert_eq!(made.layers[0].enter.map(|m| m.effect), Some(effect));
            assert_eq!(made.layers[0].leave.map(|m| m.dur), Some(MAX_DUR));
        }
    }

    fn kept_build(build: Checked) -> Build {
        let n = std::cell::Cell::new(0);
        kept(build, 2048, 1152, |_| {
            n.set(n.get() + 1);
            Ok(format!("{:032}", n.get()))
        })
        .expect("kept")
    }

    #[test]
    fn motions_out_of_bounds_are_refused() {
        for (effect, at, dur) in [
            (Effect::Fade, MAX_AT + 1, 500),
            (Effect::Fade, 0, MAX_DUR + 1),
            (Effect::Fly { side: [0, 0] }, 0, 500),
            (Effect::Fly { side: [2, 0] }, 0, 500),
            (Effect::Fly { side: [i8::MIN, 0] }, 0, 500),
            (Effect::Fly { side: [0, i8::MIN] }, 0, 500),
            (Effect::Wipe { side: [i8::MIN, 0] }, 0, 500),
            (Effect::Wipe { side: [1, 1] }, 0, 500),
            (
                Effect::Zoom {
                    scale: 4.5,
                    fade: false,
                },
                0,
                500,
            ),
            (
                Effect::Zoom {
                    scale: f64::NAN,
                    fade: false,
                },
                0,
                500,
            ),
        ] {
            let part = moved(effect, at, dur);
            assert!(
                checked(build(vec![part.clone()]), 2048, 1152).is_err(),
                "{part:?}"
            );
            let leaving = PageLayer {
                enter: None,
                leave: part.enter,
                ..part
            };
            assert!(checked(build(vec![leaving]), 2048, 1152).is_err());
        }
    }

    #[test]
    fn a_way_out_for_a_part_that_never_leaves_is_refused() {
        let fade = Motion {
            effect: Effect::Fade,
            at: 0,
            dur: 500,
        };
        let staying = PageLayer {
            leave: Some(fade),
            ..layer([0.1, 0.1, 0.5, 0.2], 1, None)
        };
        assert!(checked(build(vec![staying]), 2048, 1152).is_err());
    }

    fn build(layers: Vec<PageLayer>) -> PageBuild {
        PageBuild {
            steps: 2,
            base: b64(&jpeg(2048, 1152)),
            layers,
        }
    }

    #[test]
    fn a_build_with_its_slide_s_base_and_placed_parts_passes() {
        let kept = checked(
            build(vec![
                layer([0.1, 0.1, 0.5, 0.2], 1, None),
                layer([0.0, 0.0, 1.0, 1.0], 0, Some(2)),
            ]),
            2048,
            1152,
        )
        .expect("checked")
        .expect("kept");
        assert_eq!(kept.steps, 2);
        assert_eq!(kept.layers.len(), 2);
        assert_eq!(kept.layers[0].1, (200, 100));
        assert!(
            kept.layers.iter().all(|(_, _, l)| l.png.is_empty()),
            "the text is dropped once decoded"
        );
    }

    #[test]
    fn a_base_of_another_size_or_kind_is_refused() {
        let mut wrong = build(vec![layer([0.1, 0.1, 0.5, 0.2], 1, None)]);
        wrong.base = b64(&jpeg(1024, 576));
        assert!(checked(wrong, 2048, 1152).is_err());
        let mut png_base = build(vec![layer([0.1, 0.1, 0.5, 0.2], 1, None)]);
        png_base.base = b64(&png(2048, 1152));
        assert!(checked(png_base, 2048, 1152).is_err());
    }

    #[test]
    fn parts_out_of_place_or_time_are_refused() {
        for bad in [
            layer([0.1, 0.1, 0.95, 0.2], 1, None),
            layer([f64::NAN, 0.1, 0.5, 0.2], 1, None),
            layer([0.1, 0.1, 0.0, 0.2], 1, None),
            layer([0.1, 0.1, 0.5, 0.2], 3, None),
            layer([0.1, 0.1, 0.5, 0.2], 1, Some(1)),
            layer([0.1, 0.1, 0.5, 0.2], 1, Some(3)),
        ] {
            assert!(
                checked(build(vec![bad.clone()]), 2048, 1152).is_err(),
                "{bad:?}"
            );
        }
        let mut jpeg_part = layer([0.1, 0.1, 0.5, 0.2], 1, None);
        jpeg_part.png = b64(&jpeg(200, 100));
        assert!(checked(build(vec![jpeg_part]), 2048, 1152).is_err());
        let mut huge = layer([0.1, 0.1, 0.5, 0.2], 1, None);
        huge.png = b64(&png(4096, 100));
        assert!(checked(build(vec![huge]), 2048, 1152).is_err());
    }

    #[test]
    fn a_build_too_big_to_keep_is_left_out_not_refused() {
        let mut big = layer([0.1, 0.1, 0.5, 0.2], 1, None);
        big.png = b64(&vec![0u8; MAX_FULL_BYTES + 1]);
        assert!(matches!(checked(build(vec![big]), 2048, 1152), Ok(None)));
        let mut parts = Vec::new();
        for _ in 0..4 {
            let mut part = layer([0.1, 0.1, 0.5, 0.2], 1, None);
            let mut bytes = png(200, 100);
            bytes.resize(MAX_FULL_BYTES - 1, 0);
            part.png = b64(&bytes);
            parts.push(part);
        }
        assert!(matches!(checked(build(parts), 2048, 1152), Ok(None)));
    }

    #[test]
    fn steps_and_parts_stay_within_their_limits() {
        assert!(checked(build(vec![]), 2048, 1152).is_err());
        let many = (0..=MAX_LAYERS)
            .map(|_| layer([0.1, 0.1, 0.5, 0.2], 1, None))
            .collect();
        assert!(checked(build(many), 2048, 1152).is_err());
        let mut long = build(vec![layer([0.1, 0.1, 0.5, 0.2], 1, None)]);
        long.steps = MAX_STEPS + 1;
        assert!(checked(long, 2048, 1152).is_err());
    }
}
