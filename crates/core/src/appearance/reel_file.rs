//! Drop-in text reels for the launchpad. A `.wisreel` holds frames of plain text, shown one after another in one
//! colour over one background, centred on the window:
//!
//! ```text
//! wisreel 1
//! name: Cat nap
//! fps: 4
//! colour: #e8e3d8
//! background: #0b0d12
//! ---
//!  /\_/\
//! ( -.- )
//! ---
//!  /\_/\
//! ( o.o )
//! ```
//!
//! A line of three dashes starts each frame; `separator:` names another line for art that needs dashes.

use std::collections::HashSet;

use serde::Serialize;

use crate::appearance::background::is_valid_hex_color;
use crate::appearance::scene_file::{checked_name, invalid};
use crate::error::WisResult;

pub const REEL_FILE_VERSION: u32 = 1;
pub const MAX_REEL_FILE_BYTES: usize = 1024 * 1024;
const MAX_FRAMES: usize = 1000;
const MAX_COLUMNS: usize = 400;
const MAX_ROWS: usize = 200;
/// Four ramps of 63 glyphs.
pub const MAX_REEL_GLYPHS: usize = 252;
const MAX_FPS: u8 = 15;
const DEFAULT_FPS: u8 = 8;
const DEFAULT_COLOUR: &str = "#d8dde8";
const DEFAULT_BACKGROUND: &str = "#0b0d12";
const DEFAULT_SEPARATOR: &str = "---";
const MAX_SEPARATOR_CHARS: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReelScene {
    pub name: String,
    pub fps: u8,
    /// `#rrggbb`, lowercase.
    pub colour: String,
    pub background: String,
    /// Each frame's lines, without trailing spaces.
    pub frames: Vec<Vec<String>>,
}

/// Parses and checks a `.wisreel` file.
pub fn parse_reel(text: &str) -> WisResult<ReelScene> {
    if text.len() > MAX_REEL_FILE_BYTES {
        return Err(invalid("reel file is too large"));
    }
    if text.contains('\0') {
        return Err(invalid("reel file is not text"));
    }

    let mut lines = text.lines().skip_while(|l| l.trim().is_empty());
    let version = lines
        .next()
        .and_then(|l| l.trim().strip_prefix("wisreel "))
        .and_then(|v| v.trim().parse::<u32>().ok())
        .filter(|v| *v >= 1)
        .ok_or_else(|| invalid("not a reel file: it must start with wisreel 1"))?;
    if version > REEL_FILE_VERSION {
        return Err(invalid("reel file was made by a newer Wis"));
    }

    let (mut name, mut fps, mut separator) = (None, DEFAULT_FPS, DEFAULT_SEPARATOR.to_string());
    let (mut colour, mut background) = (DEFAULT_COLOUR.to_string(), DEFAULT_BACKGROUND.to_string());
    let mut started = false;
    for line in lines.by_ref() {
        let line = line.trim();
        if line == separator {
            started = true;
            break;
        }

        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "name" => name = Some(value.to_string()),
            "fps" => {
                fps = value
                    .parse()
                    .ok()
                    .filter(|f| (1..=MAX_FPS).contains(f))
                    .ok_or_else(|| invalid("fps must be 1 to 15"))?
            }
            "colour" | "color" => colour = hex(value)?,
            "background" => background = hex(value)?,
            "separator" => separator = separator_line(value)?,
            _ => {}
        }
    }

    let name = checked_name(name)?;
    if !started {
        return Err(invalid(&format!(
            "reel file has no frames: start each with a line of {separator}"
        )));
    }

    Ok(ReelScene {
        name,
        fps,
        colour,
        background,
        frames: frames(lines, &separator)?,
    })
}

fn hex(value: &str) -> WisResult<String> {
    if value.len() == 7 && is_valid_hex_color(value) {
        Ok(value.to_lowercase())
    } else {
        Err(invalid("reel colours are #rrggbb"))
    }
}

fn separator_line(value: &str) -> WisResult<String> {
    if (1..=MAX_SEPARATOR_CHARS).contains(&value.chars().count())
        && !value.chars().any(char::is_whitespace)
    {
        Ok(value.to_string())
    } else {
        Err(invalid("a separator is 1 to 16 characters without spaces"))
    }
}

/// The frames after the header, each up to the next separator line. Blank lines ending the file are not part of
/// the last frame, nor is an empty last frame they leave.
fn frames<'a>(
    lines: impl Iterator<Item = &'a str>,
    separator: &str,
) -> WisResult<Vec<Vec<String>>> {
    let mut frames = vec![Vec::new()];
    let mut glyphs = HashSet::new();
    for line in lines {
        if line.trim() == separator {
            if frames.len() > MAX_FRAMES {
                return Err(invalid("a reel may have up to 1000 frames"));
            }

            frames.push(Vec::new());
            continue;
        }

        let line = line.trim_end();
        if line.contains('\t') {
            return Err(invalid("reel frames use spaces, not tabs"));
        }
        if line.chars().any(char::is_control) {
            return Err(invalid("reel frames are plain text"));
        }

        let frame = frames.last_mut().expect("frames starts with one");
        if line.chars().count() > MAX_COLUMNS || frame.len() == MAX_ROWS {
            return Err(invalid(
                "reel frames may be up to 400 characters wide and 200 lines tall",
            ));
        }

        glyphs.extend(line.chars().filter(|c| *c != ' '));
        if glyphs.len() > MAX_REEL_GLYPHS {
            return Err(invalid("a reel may use up to 252 different characters"));
        }

        frame.push(line.to_string());
    }

    let last = frames.last_mut().expect("frames starts with one");
    while last.last().is_some_and(String::is_empty) {
        last.pop();
    }

    if frames.len() > 1 && frames.last().is_some_and(Vec::is_empty) {
        frames.pop();
    }
    if frames.len() > MAX_FRAMES {
        return Err(invalid("a reel may have up to 1000 frames"));
    }
    if glyphs.is_empty() {
        return Err(invalid("a reel needs something to show"));
    }

    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::WisError;

    const NAP: &str = "wisreel 1\nname: Cat nap\nfps: 4\ncolour: #E8E3D8\nbackground: #0b0d12\n---\n /\\_/\\\n( -.- )  \n\
        ---\n /\\_/\\\n( o.o )\n";

    fn refusal(text: &str) -> String {
        match parse_reel(text) {
            Err(WisError::InvalidInput { message }) => message,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn with(header: &str, body: &str) -> String {
        format!("wisreel 1\nname: A\n{header}\n---\n{body}")
    }

    #[test]
    fn a_reel_gives_its_name_rate_colours_and_frames() {
        let reel = parse_reel(NAP).unwrap();
        assert_eq!(reel.name, "Cat nap");
        assert_eq!(reel.fps, 4);
        assert_eq!(
            (reel.colour.as_str(), reel.background.as_str()),
            ("#e8e3d8", "#0b0d12")
        );
        assert_eq!(
            reel.frames,
            [[" /\\_/\\", "( -.- )"], [" /\\_/\\", "( o.o )"]]
        );
    }

    #[test]
    fn defaults_fill_what_the_header_leaves_out() {
        let reel = parse_reel(&with("", "#")).unwrap();
        assert_eq!(
            (reel.fps, reel.colour.as_str(), reel.background.as_str()),
            (8, "#d8dde8", "#0b0d12")
        );
    }

    #[test]
    fn blank_lines_and_empty_frames_keep_their_place_but_a_final_separator_adds_none() {
        let reel = parse_reel(&with("", "\n  x\n\n---\n---\ny\n---\n")).unwrap();
        assert_eq!(reel.frames, [vec!["", "  x", ""], vec![], vec!["y"]]);
    }

    #[test]
    fn blank_lines_ending_the_file_add_no_blank_frame_and_no_height() {
        let ends = ["x\n---\n\n", "x\n---\n   \n", "x\n\n  \n"];
        for body in ends {
            assert_eq!(
                parse_reel(&with("", body)).unwrap().frames,
                [["x"]],
                "{body:?}"
            );
        }
    }

    #[test]
    fn a_reel_needs_something_to_show() {
        for text in [
            "wisreel 1\nname: A\n---",
            "wisreel 1\nname: A\n---\n   \n---\n\n",
        ] {
            assert_eq!(refusal(text), "a reel needs something to show", "{text:?}");
        }
    }

    #[test]
    fn a_separator_can_be_named_for_art_with_dashes() {
        let reel = parse_reel("wisreel 1\nname: A\nseparator: ===\n===\n---\n===\n- -\n").unwrap();
        assert_eq!(reel.frames, [["---"], ["- -"]]);
        for bad in ["", "a b", &"=".repeat(17)] {
            assert_eq!(
                refusal(&format!("wisreel 1\nname: A\nseparator: {bad}\n---\nx")),
                "a separator is 1 to 16 characters without spaces",
                "{bad:?}"
            );
        }
    }

    #[test]
    fn windows_line_endings_read_the_same() {
        assert_eq!(
            parse_reel(&NAP.replace('\n', "\r\n")).unwrap(),
            parse_reel(NAP).unwrap()
        );
    }

    #[test]
    fn a_file_must_say_what_it_is_and_not_be_from_a_newer_wis() {
        for text in [
            "",
            "name: A\n---\nx",
            "wisreel one\n---\nx",
            "wisreel 0\nname: A\n---\nx",
        ] {
            assert_eq!(
                refusal(text),
                "not a reel file: it must start with wisreel 1",
                "{text:?}"
            );
        }
        assert_eq!(
            refusal(&with("", "x").replace("wisreel 1", "wisreel 2")),
            "reel file was made by a newer Wis"
        );
    }

    #[test]
    fn a_reel_needs_a_name_and_frames() {
        assert_eq!(refusal("wisreel 1\n---\nx"), "scene file needs a name");
        assert_eq!(
            refusal("wisreel 1\nname: A\nseparator: ===\n---\nx"),
            "reel file has no frames: start each with a line of ==="
        );
        assert_eq!(
            refusal("wisreel 1\nname: A\nx"),
            "reel file has no frames: start each with a line of ---"
        );
    }

    #[test]
    fn rate_and_colours_are_checked() {
        for fps in ["0", "16", "fast"] {
            assert_eq!(
                refusal(&with(&format!("fps: {fps}"), "x")),
                "fps must be 1 to 15",
                "{fps}"
            );
        }
        assert_eq!(parse_reel(&with("fps: 15", "x")).unwrap().fps, 15);
        for colour in ["red", "#fff", "#11223344", "#12345g"] {
            assert_eq!(
                refusal(&with(&format!("colour: {colour}"), "x")),
                "reel colours are #rrggbb",
                "{colour}"
            );
            assert_eq!(
                refusal(&with(&format!("background: {colour}"), "x")),
                "reel colours are #rrggbb",
                "{colour}"
            );
        }
        assert_eq!(
            parse_reel(&with("color: #ABCDEF", "x")).unwrap().colour,
            "#abcdef"
        );
    }

    #[test]
    fn frames_are_plain_text_within_the_limits() {
        assert_eq!(
            refusal(&with("", "a\tb")),
            "reel frames use spaces, not tabs"
        );
        assert_eq!(
            refusal(&with("", "a\u{1b}[31mb")),
            "reel frames are plain text"
        );
        let size = "reel frames may be up to 400 characters wide and 200 lines tall";
        assert_eq!(refusal(&with("", &"x".repeat(401))), size);
        assert!(parse_reel(&with("", &"x".repeat(400))).is_ok());
        assert_eq!(refusal(&with("", &"x\n".repeat(201))), size);
        assert!(parse_reel(&with("", &"x\n".repeat(200))).is_ok());
        assert_eq!(
            refusal(&with("", &"x\n---\n".repeat(1001))),
            "a reel may have up to 1000 frames"
        );
        assert_eq!(
            parse_reel(&with("", &"x\n---\n".repeat(1000)))
                .unwrap()
                .frames
                .len(),
            1000
        );
    }

    #[test]
    fn a_reel_uses_at_most_what_the_renderer_tells_apart() {
        let glyphs = |n: u32| {
            (0..n)
                .map(|i| char::from_u32(0x4e00 + i).unwrap())
                .collect::<String>()
        };
        assert!(parse_reel(&with("", &glyphs(252))).is_ok());
        // Spaces are not glyphs.
        assert!(parse_reel(&with("", &format!(" {}", glyphs(252)))).is_ok());
        assert_eq!(
            refusal(&with("", &glyphs(253))),
            "a reel may use up to 252 different characters"
        );
        assert_eq!(
            refusal(&(with("", "x") + &" ".repeat(MAX_REEL_FILE_BYTES))),
            "reel file is too large"
        );
        assert_eq!(refusal(&with("", "a\0")), "reel file is not text");
    }
}
