//! A presentation's theme as its shapes use it: the colour scheme, the names
//! the master maps onto it, the theme fonts, and the modifiers DrawingML
//! applies to a colour.

use std::collections::HashMap;
use std::rc::Rc;

use super::notes::{part, Archive};
use super::pptx::{layouts, theme_part, tree, Node};

/// Themes kept for a deck's slides to share.
const MAX_THEMES: usize = 8;

/// A colour in sRGB, each part from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rgba {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Rgba {
    /// As CSS: `#rrggbb`, or `rgba(...)` when it is not opaque.
    pub fn css(&self) -> String {
        let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        let (r, g, b) = (byte(self.r), byte(self.g), byte(self.b));
        if self.a >= 0.999 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("rgba({r},{g},{b},{:.3})", self.a.clamp(0.0, 1.0))
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Theme {
    scheme: HashMap<String, Rgba>,
    map: HashMap<String, String>,
    pub minor: Option<String>,
    pub major: Option<String>,
}

impl Theme {
    /// The theme part's scheme and fonts, with the master's colour map.
    pub fn read(theme: &Node, master: Option<&Node>) -> Self {
        let mut read = Self::default();
        if let Some(scheme) = theme.first(&|n| n.name == "clrScheme") {
            for slot in scheme
                .kids
                .iter()
                .filter(|k| SLOTS.contains(&k.name.as_str()))
            {
                if let Some(color) = slot.kids.first().and_then(plain) {
                    read.scheme.insert(slot.name.clone(), color);
                }
            }
        }
        let typeface = |font: &str| {
            let latin = theme.first(&|n| n.name == font)?.kid("latin")?;
            latin.attr("typeface").and_then(typeface)
        };
        read.minor = typeface("minorFont");
        read.major = typeface("majorFont");
        if let Some(map) = master.and_then(|m| m.first(&|n| n.name == "clrMap")) {
            read.map = map
                .attrs
                .iter()
                .filter(|(name, to)| {
                    MAPPED.contains(&name.as_str()) && SLOTS.contains(&to.as_str())
                })
                .cloned()
                .collect();
        }
        read
    }

    /// The colour an element holds: its first colour child, modified.
    pub fn color(&self, holder: &Node) -> Option<Rgba> {
        holder.kids.iter().find_map(|kid| {
            let base = if kid.name == "schemeClr" {
                let name = kid.attr("val")?;
                let slot = self.map.get(name).map_or(name, String::as_str);
                *self.scheme.get(slot)?
            } else {
                plain(kid)?
            };
            Some(modified(base, kid))
        })
    }

    /// A colour the scheme names, through the master's map.
    pub fn named(&self, name: &str) -> Option<Rgba> {
        let slot = self.map.get(name).map_or(name, String::as_str);
        self.scheme.get(slot).copied()
    }

    /// A typeface as the theme names it: `+mn-lt` is the minor font, `+mj-lt` the major.
    pub fn font(&self, name: &str) -> Option<String> {
        match name {
            "" => None,
            t if t.starts_with("+mn-") => self.minor.clone(),
            t if t.starts_with("+mj-") => self.major.clone(),
            t => typeface(t),
        }
    }
}

/// The theme of a slide's master, kept by theme part.
pub(super) fn theme_of(
    file: &mut Archive,
    slide: &str,
    themes: &mut HashMap<String, Rc<Theme>>,
) -> Rc<Theme> {
    let Some(master) = layouts(file, slide).pop() else {
        return Rc::new(Theme::default());
    };
    let Some(name) = theme_part(file, &master) else {
        return Rc::new(Theme::default());
    };
    if let Some(theme) = themes.get(&name) {
        return Rc::clone(theme);
    }

    let master_root = part(file, &master).and_then(|xml| tree(&xml));
    let theme = part(file, &name)
        .and_then(|xml| tree(&xml))
        .map(|root| Theme::read(&root, master_root.as_ref()))
        .unwrap_or_default();
    let theme = Rc::new(theme);
    if themes.len() < MAX_THEMES {
        themes.insert(name, Rc::clone(&theme));
    }

    theme
}

/// The colour slots a scheme has.
const SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];
/// The names a master maps onto slots.
const MAPPED: [&str; 12] = [
    "bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];
const MAX_TYPEFACE: usize = 64;

fn typeface(name: &str) -> Option<String> {
    (!name.is_empty() && name.chars().count() <= MAX_TYPEFACE).then(|| name.to_owned())
}

/// A colour given outright, before its modifiers.
fn plain(node: &Node) -> Option<Rgba> {
    let opaque = |[r, g, b]: [f64; 3]| Rgba { r, g, b, a: 1.0 };
    match node.name.as_str() {
        "srgbClr" => hex(node.attr("val")?).map(opaque),
        "sysClr" => hex(node.attr("lastClr")?).map(opaque),
        "scrgbClr" => {
            let part = |name| -> Option<f64> { Some(to_srgb(percent(node.attr(name)?)?)) };
            Some(opaque([part("r")?, part("g")?, part("b")?]))
        }
        "prstClr" => Some(opaque(match node.attr("val")? {
            "black" => [0.0, 0.0, 0.0],
            "white" => [1.0, 1.0, 1.0],
            "red" => [1.0, 0.0, 0.0],
            "green" => [0.0, 0.5, 0.0],
            "blue" => [0.0, 0.0, 1.0],
            "yellow" => [1.0, 1.0, 0.0],
            "gray" | "grey" => [0.5, 0.5, 0.5],
            _ => return None,
        })),
        _ => None,
    }
}

fn hex(text: &str) -> Option<[f64; 3]> {
    if text.len() != 6 || !text.is_ascii() {
        return None;
    }
    let part = |at: usize| {
        u8::from_str_radix(&text[at..at + 2], 16)
            .ok()
            .map(|v| f64::from(v) / 255.0)
    };
    Some([part(0)?, part(2)?, part(4)?])
}

/// A DrawingML percentage (100000 is 100%) as a fraction.
fn percent(text: &str) -> Option<f64> {
    let value: f64 = text.parse().ok()?;
    value.is_finite().then_some(value / 100_000.0)
}

fn to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f64) -> f64 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn to_hsl(c: Rgba) -> [f64; 3] {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let l = (max + min) / 2.0;
    if max - min < 1e-9 {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == c.r {
        (c.g - c.b) / d + if c.g < c.b { 6.0 } else { 0.0 }
    } else if max == c.g {
        (c.b - c.r) / d + 2.0
    } else {
        (c.r - c.g) / d + 4.0
    };
    [h / 6.0, s, l]
}

fn from_hsl([h, s, l]: [f64; 3], a: f64) -> Rgba {
    if s < 1e-9 {
        return Rgba {
            r: l,
            g: l,
            b: l,
            a,
        };
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |t: f64| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Rgba {
        r: channel(h + 1.0 / 3.0),
        g: channel(h),
        b: channel(h - 1.0 / 3.0),
        a,
    }
}

/// `color` with the modifiers `node` lists, in their order.
fn modified(mut color: Rgba, node: &Node) -> Rgba {
    for change in &node.kids {
        let Some(mut v) = change.attr("val").and_then(percent) else {
            continue;
        };
        if matches!(change.name.as_str(), "tint" | "shade") {
            v = v.clamp(0.0, 1.0);
        }
        match change.name.as_str() {
            "tint" | "shade" => {
                let blend = |c: f64| {
                    let lin = to_linear(c);
                    to_srgb(if change.name == "tint" {
                        lin * v + (1.0 - v)
                    } else {
                        lin * v
                    })
                };
                color = Rgba {
                    r: blend(color.r),
                    g: blend(color.g),
                    b: blend(color.b),
                    a: color.a,
                };
            }
            "lumMod" | "lumOff" | "satMod" | "satOff" | "hueOff" | "hueMod" => {
                let [mut h, mut s, mut l] = to_hsl(color);
                match change.name.as_str() {
                    "lumMod" => l *= v,
                    "lumOff" => l += v,
                    "satMod" => s *= v,
                    "satOff" => s += v,
                    // Hue offsets count 60000ths of a degree, not percent.
                    "hueOff" => h += v * 100_000.0 / 60_000.0 / 360.0,
                    _ => h *= v,
                }
                color = from_hsl([h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0)], color.a);
            }
            "alpha" => color.a = v,
            "alphaOff" => color.a += v,
            "alphaMod" => color.a *= v,
            _ => {}
        }
        color.a = color.a.clamp(0.0, 1.0);
    }
    color
}

#[cfg(test)]
mod tests {
    use super::super::pptx::tree;
    use super::*;

    const THEME: &str = r#"<a:theme xmlns:a="a"><a:themeElements><a:clrScheme name="Office">
        <a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
        <a:dk2><a:srgbClr val="0E2841"/></a:dk2><a:lt2><a:srgbClr val="E8E8E8"/></a:lt2>
        <a:accent1><a:srgbClr val="156082"/></a:accent1><a:accent2><a:srgbClr val="808080"/></a:accent2>
        </a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Aptos Display"/></a:majorFont>
        <a:minorFont><a:latin typeface="Aptos"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;
    const MASTER: &str = r#"<p:sldMaster xmlns:p="p"><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1"/></p:sldMaster>"#;

    fn theme() -> Theme {
        Theme::read(&tree(THEME).unwrap(), Some(&tree(MASTER).unwrap()))
    }

    fn color(xml: &str) -> Option<Rgba> {
        let document = tree(&format!(r#"<a:solidFill xmlns:a="a">{xml}</a:solidFill>"#)).unwrap();
        theme().color(&document.kids[0])
    }

    #[test]
    fn plain_scheme_mapped_and_system_colours_read_as_css() {
        assert_eq!(
            color(r#"<a:srgbClr val="FF8000"/>"#).unwrap().css(),
            "#ff8000"
        );
        assert_eq!(
            color(r#"<a:schemeClr val="accent1"/>"#).unwrap().css(),
            "#156082"
        );
        assert_eq!(
            color(r#"<a:schemeClr val="bg1"/>"#).unwrap().css(),
            "#ffffff"
        );
        assert_eq!(
            color(r#"<a:schemeClr val="tx1"/>"#).unwrap().css(),
            "#000000"
        );
        assert_eq!(
            color(r#"<a:scrgbClr r="100000" g="0" b="0"/>"#)
                .unwrap()
                .css(),
            "#ff0000"
        );
        assert_eq!(
            color(r#"<a:prstClr val="white"/>"#).unwrap().css(),
            "#ffffff"
        );
        assert_eq!(color(r#"<a:schemeClr val="accent9"/>"#), None);
        assert_eq!(color(""), None);
    }

    #[test]
    fn tint_lightens_towards_white_and_shade_darkens_towards_black() {
        let grey = color(r#"<a:schemeClr val="accent2"/>"#).unwrap();
        let tinted =
            color(r#"<a:schemeClr val="accent2"><a:tint val="50000"/></a:schemeClr>"#).unwrap();
        let shaded =
            color(r#"<a:schemeClr val="accent2"><a:shade val="50000"/></a:schemeClr>"#).unwrap();
        assert!(tinted.r > grey.r && tinted.r < 1.0, "{tinted:?}");
        assert!(shaded.r < grey.r && shaded.r > 0.0, "{shaded:?}");
        assert_eq!(
            color(r#"<a:schemeClr val="accent2"><a:tint val="0"/></a:schemeClr>"#)
                .unwrap()
                .css(),
            "#ffffff"
        );
        assert_eq!(
            color(r#"<a:schemeClr val="accent2"><a:shade val="0"/></a:schemeClr>"#)
                .unwrap()
                .css(),
            "#000000"
        );
    }

    #[test]
    fn luminance_and_alpha_change_as_drawingml_says() {
        let half = color(r#"<a:srgbClr val="FFFFFF"><a:lumMod val="50000"/></a:srgbClr>"#).unwrap();
        assert_eq!(half.css(), "#808080");
        let lifted = color(
            r#"<a:srgbClr val="000000"><a:lumMod val="50000"/><a:lumOff val="50000"/></a:srgbClr>"#,
        )
        .unwrap();
        assert_eq!(lifted.css(), "#808080");
        let seen = color(r#"<a:srgbClr val="FF0000"><a:alpha val="40000"/></a:srgbClr>"#).unwrap();
        assert_eq!(seen.css(), "rgba(255,0,0,0.400)");
        let same = color(
            r#"<a:schemeClr val="accent1"><a:hueOff val="0"/><a:satOff val="0"/><a:lumOff val="0"/><a:alphaOff val="0"/></a:schemeClr>"#,
        );
        assert_eq!(same.unwrap().css(), "#156082");
    }

    #[test]
    fn only_the_scheme_s_slots_and_known_map_names_are_kept_and_long_typefaces_dropped() {
        let odd = format!(
            r#"<a:theme xmlns:a="a"><a:clrScheme><a:junk><a:srgbClr val="FF0000"/></a:junk><a:accent1><a:srgbClr val="00FF00"/></a:accent1></a:clrScheme><a:fontScheme><a:minorFont><a:latin typeface="{}"/></a:minorFont></a:fontScheme></a:theme>"#,
            "F".repeat(100)
        );
        let master =
            r#"<p:sldMaster xmlns:p="p"><p:clrMap bg1="accent1" weird="accent1"/></p:sldMaster>"#;
        let theme = Theme::read(&tree(&odd).unwrap(), Some(&tree(master).unwrap()));
        assert_eq!(theme.named("junk"), None);
        assert_eq!(theme.named("weird"), None);
        assert_eq!(
            theme.named("bg1").map(|c| c.css()).as_deref(),
            Some("#00ff00")
        );
        assert_eq!(theme.minor, None);
        assert_eq!(theme.font(&"G".repeat(100)), None);
    }

    #[test]
    fn tint_and_shade_past_their_range_do_nothing_odd() {
        let plain = color(r#"<a:schemeClr val="accent2"/>"#).unwrap();
        let over = color(r#"<a:schemeClr val="accent2"><a:tint val="150000"/><a:shade val="150000"/></a:schemeClr>"#).unwrap();
        assert_eq!(over.css(), plain.css());
    }

    #[test]
    fn theme_fonts_stand_for_their_names() {
        let theme = theme();
        assert_eq!(theme.font("+mn-lt").as_deref(), Some("Aptos"));
        assert_eq!(theme.font("+mj-lt").as_deref(), Some("Aptos Display"));
        assert_eq!(theme.font("Arial").as_deref(), Some("Arial"));
    }
}
