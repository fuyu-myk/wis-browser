//! Per-workspace backgrounds: a custom gradient, an imported wallpaper or an
//! animated scene.
//!
//! Pure data plus validation. Rendering happens in the chrome (the gradient
//! becomes a CSS `linear-gradient`; an image is served via the `wis-asset`
//! protocol from the content-addressed wallpaper store; a scene is drawn on
//! the launchpad). All inputs cross an IPC boundary, so every variant
//! validates before entering state.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::appearance::scene_file::is_drop_scene_id;
use crate::error::{WisError, WisResult};

/// Gradients keep a small, UI-manageable number of stops.
pub const MAX_GRADIENT_STOPS: usize = 8;
/// Image dim overlay cap (percent): full blackout is never useful.
pub const MAX_IMAGE_DIM: u8 = 80;
/// Image backdrop blur cap (px).
pub const MAX_IMAGE_BLUR: u8 = 40;
/// Scene dim cap (percent).
pub const MAX_SCENE_DIM: u8 = 80;
/// Scenes whose options one background remembers.
pub const MAX_OPTION_SCENES: usize = 16;
/// Options one scene remembers.
pub const MAX_SCENE_OPTIONS: usize = 8;
/// Longest scene, option or choice id in [`SceneBackground::options`], in bytes.
pub const MAX_OPTION_ID: usize = 32;

/// Every scene the launchpad can draw. Mirrors the shell's
/// `features/scenes/lib/catalogue.ts`.
pub const SCENES: &[&str] = &[
    "aurora",
    "night-sky",
    "marina-bay",
    "golden-gate",
    "yosemite",
    "fuji",
];

/// A workspace's background.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    Gradient(GradientSpec),
    Image(ImageBackground),
    Scene(SceneBackground),
}

/// A linear gradient: CSS angle + ordered colour stops.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradientSpec {
    /// Degrees, `0..=180` (CSS `linear-gradient` angle).
    pub angle: u16,
    /// `2..=MAX_GRADIENT_STOPS` stops, positions ascending.
    pub stops: Vec<GradientStop>,
    /// Whole-gradient opacity percent, `0..=100` (scales every stop's alpha
    /// at render time). Serde-defaults to fully opaque.
    #[serde(default = "default_gradient_opacity")]
    pub opacity: u8,
}

fn default_gradient_opacity() -> u8 {
    100
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradientStop {
    /// `#rrggbb` or `#rrggbbaa` hex colour.
    pub color: String,
    /// Percent along the gradient line, `0..=100`.
    pub position: u8,
}

/// How an imported wallpaper fills the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
    Tile,
}

/// An imported wallpaper, referenced by the sha256 of its bytes (the shell's
/// wallpaper store is content-addressed, like favicons).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageBackground {
    /// Lowercase sha256 hex of the asset file.
    pub asset: String,
    #[serde(default)]
    pub fit: ImageFit,
    /// Darkening overlay percent, `0..=MAX_IMAGE_DIM`.
    #[serde(default)]
    pub dim: u8,
    /// Backdrop blur px, `0..=MAX_IMAGE_BLUR`.
    #[serde(default)]
    pub blur: u8,
}

/// An animated scene on the launchpad.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneBackground {
    /// One of [`SCENES`], or a drop-in's id, whose file is checked where the scene is picked.
    pub scene: String,
    /// Darkening percent, `0..=MAX_SCENE_DIM`.
    #[serde(default)]
    pub dim: u8,
    /// The choice picked for each option, by scene and then option.
    /// Choices stay id strings.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, BTreeMap<String, String>>,
}

/// Last-configured settings for each background mode, kept so switching
/// between modes and back restores what the user built. The
/// active mode lives in [`crate::workspaces::workspace::Workspace::background`]; these
/// are the inactive modes' memories.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundDrafts {
    #[serde(default)]
    pub gradient: Option<GradientSpec>,
    #[serde(default)]
    pub image: Option<ImageBackground>,
    #[serde(default)]
    pub scene: Option<SceneBackground>,
}

impl BackgroundDrafts {
    pub fn is_empty(&self) -> bool {
        self.gradient.is_none() && self.image.is_none() && self.scene.is_none()
    }
}

/// `#rrggbb` or `#rrggbbaa` (lowercase or uppercase hex digits).
pub fn is_valid_hex_color(s: &str) -> bool {
    (s.len() == 7 || s.len() == 9)
        && s.starts_with('#')
        && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Background {
    /// Boundary validation for IPC-supplied values.
    pub fn validate(&self) -> WisResult<()> {
        match self {
            Background::Gradient(g) => g.validate(),
            Background::Image(img) => img.validate(),
            Background::Scene(scene) => scene.validate(),
        }
    }
}

impl GradientSpec {
    pub fn validate(&self) -> WisResult<()> {
        if self.angle > 180 {
            return Err(invalid("gradient angle must be 0..=180 degrees"));
        }
        if self.opacity > 100 {
            return Err(invalid("gradient opacity is 0..=100 percent"));
        }
        if self.stops.len() < 2 || self.stops.len() > MAX_GRADIENT_STOPS {
            return Err(invalid("gradient needs 2 to 8 stops"));
        }

        for stop in &self.stops {
            if !is_valid_hex_color(&stop.color) {
                return Err(invalid("gradient colours must be #rrggbb hex"));
            }
            if stop.position > 100 {
                return Err(invalid("gradient stop positions are 0..=100 percent"));
            }
        }
        if self.stops.windows(2).any(|w| w[0].position > w[1].position) {
            return Err(invalid("gradient stop positions must be ascending"));
        }

        Ok(())
    }
}

impl ImageBackground {
    pub fn validate(&self) -> WisResult<()> {
        let valid_asset =
            self.asset.len() == 64 && self.asset.chars().all(|c| c.is_ascii_hexdigit());
        if !valid_asset {
            return Err(invalid("image asset must be a sha256 hex digest"));
        }
        if self.dim > MAX_IMAGE_DIM {
            return Err(invalid("image dim is capped at 80 percent"));
        }
        if self.blur > MAX_IMAGE_BLUR {
            return Err(invalid("image blur is capped at 40 px"));
        }

        Ok(())
    }
}

impl SceneBackground {
    pub fn validate(&self) -> WisResult<()> {
        if !SCENES.contains(&self.scene.as_str()) && !is_drop_scene_id(&self.scene) {
            return Err(invalid("unknown scene"));
        }
        if self.dim > MAX_SCENE_DIM {
            return Err(invalid("scene dim is capped at 80 percent"));
        }
        if self.options.len() > MAX_OPTION_SCENES
            || self.options.values().any(|o| o.len() > MAX_SCENE_OPTIONS)
        {
            return Err(invalid("too many scene options"));
        }

        let bad_id = self
            .options
            .iter()
            .flat_map(|(scene, options)| {
                std::iter::once(scene).chain(options.iter().flat_map(|(o, c)| [o, c]))
            })
            .any(|id| !is_option_id(id));
        if bad_id {
            return Err(invalid("scene options must be short lowercase ids"));
        }

        Ok(())
    }
}

fn is_option_id(id: &str) -> bool {
    (1..=MAX_OPTION_ID).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn invalid(message: &str) -> WisError {
    WisError::InvalidInput {
        message: message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient() -> Background {
        Background::Gradient(GradientSpec {
            angle: 160,
            opacity: 100,
            stops: vec![
                GradientStop {
                    color: "#efe7ff".into(),
                    position: 0,
                },
                GradientStop {
                    color: "#f7f6f3".into(),
                    position: 100,
                },
            ],
        })
    }

    #[test]
    fn valid_gradient_passes() {
        gradient().validate().unwrap();
    }

    type GradientMutation = Box<dyn Fn(&mut GradientSpec)>;

    #[test]
    fn gradient_rejects_bad_inputs() {
        let cases: Vec<GradientMutation> = vec![
            Box::new(|g| g.angle = 181),
            Box::new(|g| g.opacity = 101),
            Box::new(|g| g.stops.truncate(1)),
            Box::new(|g| g.stops[0].color = "efe7ff".into()),
            Box::new(|g| g.stops[0].color = "#efe7fg".into()),
            Box::new(|g| g.stops[1].position = 101),
            Box::new(|g| {
                g.stops[0].position = 80;
                g.stops[1].position = 20;
            }),
        ];
        for mutate in cases {
            let Background::Gradient(mut g) = gradient() else {
                unreachable!()
            };
            mutate(&mut g);
            assert!(Background::Gradient(g).validate().is_err());
        }
    }

    #[test]
    fn image_validation_bounds() {
        let mut img = ImageBackground {
            asset: "a".repeat(64),
            fit: ImageFit::Cover,
            dim: 30,
            blur: 10,
        };
        Background::Image(img.clone()).validate().unwrap();

        img.asset = "zz".repeat(32);
        assert!(Background::Image(img.clone()).validate().is_err());
        img.asset = "a".repeat(64);
        img.dim = 81;
        assert!(Background::Image(img.clone()).validate().is_err());
        img.dim = 0;
        img.blur = 41;
        assert!(Background::Image(img).validate().is_err());
    }

    fn aurora(dim: u8) -> SceneBackground {
        SceneBackground {
            scene: "aurora".into(),
            dim,
            options: BTreeMap::new(),
        }
    }

    fn refusal(bg: SceneBackground) -> String {
        match Background::Scene(bg).validate() {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn with_options<S: AsRef<str>>(picks: &[(S, S, S)]) -> SceneBackground {
        let mut bg = aurora(0);
        for (scene, option, choice) in picks {
            bg.options
                .entry(scene.as_ref().into())
                .or_default()
                .insert(option.as_ref().into(), choice.as_ref().into());
        }
        bg
    }

    #[test]
    fn a_scene_must_be_one_this_build_draws_and_dim_is_capped() {
        Background::Scene(aurora(0)).validate().unwrap();
        Background::Scene(aurora(MAX_SCENE_DIM)).validate().unwrap();
        assert!(Background::Scene(aurora(MAX_SCENE_DIM + 1))
            .validate()
            .is_err());
        for scene in [
            "",
            "Aurora",
            "aurora ",
            "aurora/x",
            "lava",
            "drop-x",
            "drop-0123456789AB",
        ] {
            let bg = Background::Scene(SceneBackground {
                scene: scene.into(),
                ..aurora(0)
            });
            assert!(bg.validate().is_err(), "{scene}");
        }
    }

    #[test]
    fn a_drop_in_scene_is_checked_by_the_shape_of_its_id_alone() {
        let bg = Background::Scene(SceneBackground {
            scene: "drop-0123456789ab".into(),
            ..aurora(0)
        });
        bg.validate().unwrap();
    }

    #[test]
    fn a_scene_is_externally_tagged_and_dim_defaults_to_zero() {
        let bg: Background = serde_json::from_str(r#"{"scene":{"scene":"aurora"}}"#).unwrap();
        assert_eq!(bg, Background::Scene(aurora(0)));
        let json = serde_json::to_string(&Background::Scene(aurora(30))).unwrap();
        assert_eq!(json, r#"{"scene":{"scene":"aurora","dim":30}}"#);
        // A field a newer build adds is passed over, not refused.
        let newer: Background =
            serde_json::from_str(r#"{"scene":{"scene":"aurora","speed":2}}"#).unwrap();
        assert_eq!(newer, Background::Scene(aurora(0)));
    }

    #[test]
    fn scene_options_are_kept_per_scene() {
        let bg = with_options(&[
            ("golden-gate", "fog", "thick"),
            ("marina-bay", "clouds", "few"),
        ]);
        let json = serde_json::to_string(&Background::Scene(bg.clone())).unwrap();
        assert_eq!(
            json,
            r#"{"scene":{"scene":"aurora","dim":0,"options":{"golden-gate":{"fog":"thick"},"marina-bay":{"clouds":"few"}}}}"#
        );
        let back: Background = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Background::Scene(bg));
    }

    #[test]
    fn scene_options_are_short_lowercase_ids_within_the_caps() {
        let longest = "a".repeat(MAX_OPTION_ID);
        Background::Scene(with_options(&[
            ("golden-gate", "fog", "thick"),
            ("drop-in-2", "speed", longest.as_str()),
        ]))
        .validate()
        .unwrap();

        let too_long = "a".repeat(MAX_OPTION_ID + 1);
        for bad in ["", "Fog", "fog ", "fog/x", "f\u{f6}g", too_long.as_str()] {
            for at in 0..3 {
                let mut ids = ["golden-gate", "fog", "thick"];
                ids[at] = bad;
                let why = refusal(with_options(&[ids.into()]));
                assert_eq!(
                    why, "scene options must be short lowercase ids",
                    "{bad:?} as id {at}"
                );
            }
        }

        let options = |n: usize| -> Vec<(String, String, String)> {
            (0..n)
                .map(|i| ("fuji".into(), format!("o{i}"), "a".into()))
                .collect()
        };
        Background::Scene(with_options(&options(MAX_SCENE_OPTIONS)))
            .validate()
            .unwrap();
        assert_eq!(
            refusal(with_options(&options(MAX_SCENE_OPTIONS + 1))),
            "too many scene options"
        );

        let scenes = |n: usize| -> Vec<(String, String, String)> {
            (0..n)
                .map(|i| (format!("s{i}"), "fog".into(), "a".into()))
                .collect()
        };
        Background::Scene(with_options(&scenes(MAX_OPTION_SCENES)))
            .validate()
            .unwrap();
        assert_eq!(
            refusal(with_options(&scenes(MAX_OPTION_SCENES + 1))),
            "too many scene options"
        );
    }

    #[test]
    fn drafts_holding_only_a_scene_are_not_empty() {
        assert!(BackgroundDrafts::default().is_empty());
        let drafts = BackgroundDrafts {
            scene: Some(aurora(0)),
            ..Default::default()
        };
        assert!(!drafts.is_empty());
        let old: BackgroundDrafts =
            serde_json::from_str(r#"{"gradient":null,"image":null}"#).unwrap();
        assert_eq!(old.scene, None);
    }

    #[test]
    fn background_serde_round_trips() {
        let json = serde_json::to_string(&gradient()).unwrap();
        let back: Background = serde_json::from_str(&json).unwrap();
        assert_eq!(back, gradient());
        assert!(json.contains("\"gradient\""), "externally tagged: {json}");
    }

    #[test]
    fn hex_color_check() {
        assert!(is_valid_hex_color("#A1b2C3"));
        assert!(is_valid_hex_color("#a1b2c3ff"));
        assert!(!is_valid_hex_color("#a1b2c3f"));
        assert!(!is_valid_hex_color("#a1b2c"));
        assert!(!is_valid_hex_color("a1b2c3f"));
        assert!(!is_valid_hex_color("#a1b2cg"));
    }
}
