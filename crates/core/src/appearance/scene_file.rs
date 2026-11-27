//! Drop-in scene files for the launchpad. A `.wisscene` is a GLSL `scene()` function for the scene renderer, the same
//! as the built-in scenes', after header comments that name it and give its glyph ramps:
//!
//! ```text
//! // wisscene 1
//! // name: Lava lamp
//! // ramp: " .:-=+*#%@"
//! // fine: 2
//! vec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) { ... }
//! ```
//!
//! The shader runs only on the GPU.

use serde::Serialize;
use uuid::Uuid;

use crate::appearance::reel_file::{parse_reel, ReelScene, MAX_REEL_FILE_BYTES};
use crate::error::{WisError, WisResult};

pub const SCENE_FILE_VERSION: u32 = 1;
pub const MAX_SCENE_FILE_BYTES: usize = 64 * 1024;
/// Drop-in scenes one profile keeps.
pub const MAX_SCENE_FILES: usize = 32;
const MAX_NAME_CHARS: usize = 64;
const MAX_RAMPS: usize = 4;
const MAX_RAMP_GLYPHS: usize = 64;
const MAX_FINE: u8 = 3;
const DROP_PREFIX: &str = "drop-";
const DROP_HEX: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ShaderScene {
    pub name: String,
    /// One to four, each a space and then glyphs from faint to bright.
    pub ramps: Vec<String>,
    /// Backdrop samples per cell side.
    pub fine: u8,
    /// The whole file: its header lines are GLSL comments.
    pub glsl: String,
}

/// Parses and checks a `.wisscene` file. It cannot check the GLSL itself; the shell compiles it before keeping it.
pub fn parse_shader_scene(text: &str) -> WisResult<ShaderScene> {
    if text.len() > MAX_SCENE_FILE_BYTES {
        return Err(invalid("scene file is too large"));
    }
    if text.contains('\0') {
        return Err(invalid("scene file is not text"));
    }

    let mut lines = text.lines().map(str::trim).skip_while(|l| l.is_empty());
    let version = lines
        .next()
        .and_then(|l| l.strip_prefix("//"))
        .and_then(|l| l.trim().strip_prefix("wisscene "))
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|v| *v >= 1)
        .ok_or_else(|| invalid("not a scene file: it must start with // wisscene 1"))?;
    if version > SCENE_FILE_VERSION {
        return Err(invalid("scene file was made by a newer Wis"));
    }

    let (mut name, mut ramps, mut fine, mut body) = (None, Vec::new(), 1, false);
    for line in lines {
        let Some(comment) = line.strip_prefix("//") else {
            body |= !line.is_empty();
            continue;
        };
        if body {
            continue;
        }

        let Some((key, value)) = comment.split_once(':') else {
            continue;
        };
        match key.trim() {
            "name" => name = Some(value.trim().to_string()),
            "ramp" => ramps.push(ramp(value)?),
            "fine" => {
                fine = value
                    .trim()
                    .parse()
                    .ok()
                    .filter(|f| (1..=MAX_FINE).contains(f))
                    .ok_or_else(|| invalid("fine must be 1, 2 or 3"))?
            }
            _ => {}
        }
    }

    let name = checked_name(name)?;
    if ramps.is_empty() || ramps.len() > MAX_RAMPS {
        return Err(invalid("scene file needs one to four ramps"));
    }
    if !body {
        return Err(invalid("scene file has no shader"));
    }

    Ok(ShaderScene {
        name,
        ramps,
        fine,
        glsl: text.to_string(),
    })
}

fn ramp(value: &str) -> WisResult<String> {
    let glyphs = serde_json::from_str::<String>(value.trim())
        .ok()
        .filter(|r| r.starts_with(' ') && (2..=MAX_RAMP_GLYPHS).contains(&r.chars().count()))
        .filter(|r| !r.chars().any(char::is_control))
        .ok_or_else(|| invalid("each ramp is a quoted space and then up to 63 glyphs"))?;
    Ok(glyphs)
}

/// `drop-` and 12 lowercase hex digits.
pub fn is_drop_scene_id(id: &str) -> bool {
    id.strip_prefix(DROP_PREFIX).is_some_and(|hex| {
        hex.len() == DROP_HEX
            && hex
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}

pub fn new_drop_scene_id() -> String {
    format!(
        "{DROP_PREFIX}{}",
        &Uuid::new_v4().simple().to_string()[..DROP_HEX]
    )
}

/// A scene file's name: given, and up to 64 characters on one line.
pub(crate) fn checked_name(name: Option<String>) -> WisResult<String> {
    let name = name
        .filter(|n| !n.is_empty())
        .ok_or_else(|| invalid("scene file needs a name"))?;
    if name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(invalid(
            "scene name must be up to 64 characters on one line",
        ));
    }

    Ok(name)
}

/// A drop-in scene of either kind, as the library keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SceneFile {
    Shader(ShaderScene),
    Reel(ReelScene),
}

impl SceneFile {
    pub fn name(&self) -> &str {
        match self {
            Self::Shader(scene) => &scene.name,
            Self::Reel(reel) => &reel.name,
        }
    }

    /// The extension its file is kept under.
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Shader(_) => SHADER_EXTENSION,
            Self::Reel(_) => REEL_EXTENSION,
        }
    }
}

pub const SHADER_EXTENSION: &str = "wisscene";
pub const REEL_EXTENSION: &str = "wisreel";
pub const SCENE_FILE_EXTENSIONS: [&str; 2] = [SHADER_EXTENSION, REEL_EXTENSION];

/// Parses a drop-in scene of either kind, told apart by its first line.
/// A leading byte order mark is skipped.
pub fn parse_scene_file(text: &str) -> WisResult<SceneFile> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if text.len() > MAX_REEL_FILE_BYTES {
        return Err(invalid("scene file is too large"));
    }

    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if first.starts_with("wisreel") {
        return parse_reel(text).map(SceneFile::Reel);
    }
    if first.starts_with("//") {
        return parse_shader_scene(text).map(SceneFile::Shader);
    }

    Err(invalid(
        "not a scene file: it must start with // wisscene 1 or wisreel 1",
    ))
}

pub(crate) fn invalid(message: &str) -> WisError {
    WisError::InvalidInput {
        message: message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAVA: &str = "// wisscene 1\n// name: Lava lamp\n// ramp: \" .:-=+*#%@\"\n// ramp: \" .o\"\n// fine: 2\n\
        // A plain comment.\nvec4 scene(vec2 cell, vec2 grid, float t, inout int ramp, inout vec3 back) {\n  \
        return vec4(1.0);\n}\n";

    fn refusal(text: &str) -> String {
        match parse_shader_scene(text) {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn with(header: &str) -> String {
        format!(
            "// wisscene 1\n{header}\n\
             vec4 scene(vec2 c, vec2 g, float t, inout int r, inout vec3 b) {{ return vec4(0.0); }}\n"
        )
    }

    #[test]
    fn a_scene_file_gives_its_name_ramps_fine_and_the_whole_text() {
        let scene = parse_shader_scene(LAVA).unwrap();
        assert_eq!(scene.name, "Lava lamp");
        assert_eq!(scene.ramps, [" .:-=+*#%@", " .o"]);
        assert_eq!(scene.fine, 2);
        assert_eq!(scene.glsl, LAVA);
    }

    #[test]
    fn blank_lines_may_come_first_fine_defaults_to_one_and_unknown_keys_are_skipped() {
        let scene = parse_shader_scene(&format!(
            "\n\n{}",
            with("// name: A\n// ramp: \" #\"\n// author: me")
        ))
        .unwrap();
        assert_eq!((scene.name.as_str(), scene.fine), ("A", 1));
    }

    #[test]
    fn a_file_saved_with_windows_line_endings_reads_the_same() {
        let scene = parse_shader_scene(&LAVA.replace('\n', "\r\n")).unwrap();
        assert_eq!(
            (scene.name.as_str(), scene.ramps.len(), scene.fine),
            ("Lava lamp", 2, 2)
        );
    }

    #[test]
    fn header_lines_after_the_shader_begins_are_only_comments() {
        let text = with("// name: A\n// ramp: \" #\"") + "// name: B\n// fine: 9\n";
        assert_eq!(parse_shader_scene(&text).unwrap().name, "A");
    }

    #[test]
    fn a_file_must_say_what_it_is_and_not_be_from_a_newer_wis() {
        for text in [
            "",
            "vec4 scene() {}",
            "// name: A",
            "// wisscene one\n// name: A",
            "// wisscene 0\n// name: A\n// ramp: \" #\"\nvoid x() {}",
        ] {
            assert_eq!(
                refusal(text),
                "not a scene file: it must start with // wisscene 1",
                "{text:?}"
            );
        }
        assert_eq!(
            refusal(&with("// name: A\n// ramp: \" #\"").replace("wisscene 1", "wisscene 2")),
            "scene file was made by a newer Wis"
        );
    }

    #[test]
    fn a_file_needs_a_short_name_on_one_line() {
        assert_eq!(refusal(&with("// ramp: \" #\"")), "scene file needs a name");
        assert_eq!(
            refusal(&with("// name:   \n// ramp: \" #\"")),
            "scene file needs a name"
        );
        // Characters, not bytes: 64 of them however many bytes each takes.
        let wide = "\u{6c34}".repeat(64);
        assert_eq!(
            parse_shader_scene(&with(&format!("// name: {wide}\n// ramp: \" #\"")))
                .unwrap()
                .name,
            wide
        );
        let long = "x".repeat(65);
        assert_eq!(
            refusal(&with(&format!("// name: {long}\n// ramp: \" #\""))),
            "scene name must be up to 64 characters on one line"
        );
        assert!(parse_shader_scene(&with(&format!(
            "// name: {}\n// ramp: \" #\"",
            "x".repeat(64)
        )))
        .is_ok());
    }

    #[test]
    fn ramps_are_quoted_start_with_a_space_and_fit_the_renderer() {
        let message = "each ramp is a quoted space and then up to 63 glyphs";
        for ramp in [
            "#",
            "\" \"",
            "\"#.\"",
            "\" #",
            "\" \\t#\"",
            &format!("\" {}\"", "#".repeat(64)),
        ] {
            assert_eq!(
                refusal(&with(&format!("// name: A\n// ramp: {ramp}"))),
                message,
                "{ramp}"
            );
        }
        assert!(parse_shader_scene(&with(&format!(
            "// name: A\n// ramp: \" {}\"",
            "#".repeat(63)
        )))
        .is_ok());
        assert_eq!(
            refusal(&with("// name: A")),
            "scene file needs one to four ramps"
        );
        let five = "// ramp: \" #\"\n".repeat(5);
        assert_eq!(
            refusal(&with(&format!("// name: A\n{five}"))),
            "scene file needs one to four ramps"
        );
    }

    #[test]
    fn fine_is_one_two_or_three() {
        for fine in ["0", "4", "two", ""] {
            assert_eq!(
                refusal(&with(&format!(
                    "// name: A\n// ramp: \" #\"\n// fine: {fine}"
                ))),
                "fine must be 1, 2 or 3"
            );
        }
        assert_eq!(
            parse_shader_scene(&with("// name: A\n// ramp: \" #\"\n// fine: 3"))
                .unwrap()
                .fine,
            3
        );
    }

    #[test]
    fn a_file_needs_a_shader_and_must_be_small_text() {
        assert_eq!(
            refusal("// wisscene 1\n// name: A\n// ramp: \" #\"\n\n"),
            "scene file has no shader"
        );
        assert_eq!(
            refusal(&(with("// name: A\n// ramp: \" #\"") + "\0")),
            "scene file is not text"
        );
        let big = with("// name: A\n// ramp: \" #\"") + &" ".repeat(MAX_SCENE_FILE_BYTES);
        assert_eq!(refusal(&big), "scene file is too large");
    }

    #[test]
    fn a_drop_in_is_a_shader_or_a_reel_by_its_first_line() {
        let shader = parse_scene_file(LAVA).unwrap();
        assert_eq!(
            (shader.name(), shader.extension()),
            ("Lava lamp", "wisscene")
        );
        let reel = parse_scene_file("\nwisreel 1\nname: Nap\n---\nzz\n").unwrap();
        assert_eq!((reel.name(), reel.extension()), ("Nap", "wisreel"));
        assert!(matches!(reel, SceneFile::Reel(_)));
        for text in ["", "lava", "# wisscene 1"] {
            match parse_scene_file(text) {
                Err(WisError::InvalidInput { message }) => {
                    assert_eq!(
                        message,
                        "not a scene file: it must start with // wisscene 1 or wisreel 1"
                    )
                }
                other => panic!("{text:?}: {other:?}"),
            }
        }
        assert_eq!(serde_json::to_value(&reel).unwrap()["reel"]["name"], "Nap");
    }

    #[test]
    fn each_kind_keeps_its_own_errors_and_size_cap() {
        let refused = |text: &str| match parse_scene_file(text) {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("{text:?}: {other:?}"),
        };
        assert_eq!(
            refused("// wisscene 2\n// name: A"),
            "scene file was made by a newer Wis"
        );
        assert!(refused("wisreel 1\nname: A").contains("no frames"));
        let pad = " ".repeat(100 * 1024);
        assert!(parse_scene_file(&format!("wisreel 1\nname: A\n---\nx{pad}")).is_ok());
        assert_eq!(refused(&format!("{LAVA}{pad}")), "scene file is too large");
    }

    #[test]
    fn a_leading_byte_order_mark_is_skipped() {
        assert_eq!(
            parse_scene_file(&format!("\u{feff}{LAVA}")).unwrap(),
            parse_scene_file(LAVA).unwrap()
        );
        let reel = parse_scene_file("\u{feff}wisreel 1\nname: Nap\n---\nzz\n").unwrap();
        assert_eq!(reel.name(), "Nap");
    }

    #[test]
    fn the_guide_s_examples_read() {
        let tide = parse_scene_file(include_str!(
            "../../../../docs/scene-examples/tide-pools.wisscene"
        ));
        let candle = parse_scene_file(include_str!(
            "../../../../docs/scene-examples/candle.wisreel"
        ));
        let (tide, candle) = (tide.unwrap(), candle.unwrap());
        assert_eq!((tide.name(), candle.name()), ("Tide pools", "Candle"));
        let guide = include_str!("../../../../docs/scene-files.md");
        assert!(guide.contains(include_str!(
            "../../../../docs/scene-examples/tide-pools.wisscene"
        )));
        assert!(matches!(candle, SceneFile::Reel(reel) if reel.frames.len() == 3 && reel.fps == 3));
    }

    #[test]
    fn drop_ids_are_drop_and_twelve_lowercase_hex_digits() {
        let id = new_drop_scene_id();
        assert!(is_drop_scene_id(&id), "{id}");
        assert_ne!(id, new_drop_scene_id());
        assert!(is_drop_scene_id("drop-0123456789ab"));
        for id in [
            "drop-0123456789a",
            "drop-0123456789abc",
            "drop-0123456789AB",
            "drop-0123456789ag",
            "drop-../../etc/x",
            "aurora",
            "drop-",
            "",
        ] {
            assert!(!is_drop_scene_id(id), "{id}");
        }
    }
}
