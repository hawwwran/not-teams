//! Reaction icons from Microsoft's Fluent Emoji, Flat style (MIT licence, see
//! assets/emoji/LICENSE), bundled into the program and rasterised once at a size that stays
//! sharp on high-density screens.
//!
//! The whole set is bundled too (assets/emoji/all.bin, built by tools/emoji_bundle.py), so
//! emoji characters in text are drawn in colour: egui's fonts only have black-and-white ones.

use std::collections::HashMap;

use eframe::egui::{self, ColorImage, TextureHandle};

/// Pixels per side the SVGs are rendered at; they're shown at 14-24 px.
const RASTER: u32 = 64;

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        fn svg(name: &str) -> Option<&'static [u8]> {
            match name {
                $($name => Some(include_bytes!(concat!("../assets/emoji/", $name, ".svg"))),)*
                _ => None,
            }
        }
    };
}

icons!(
    "like",
    "heart",
    "laugh",
    "surprised",
    "sad",
    "angry",
    "muscle",
    "check",
    "fire",
    "clap",
    "party",
    "smile",
    "wink",
    "cry",
    "thinking",
    "ok",
    "pray",
    "eyes",
    "hundred",
    "rofl",
    // Unicorn mode's friends (src/unicorn.rs).
    "unicorn",
    "rainbow",
    "sparkles",
    "rocket",
    "trex",
    "cat",
    // ...and its friends after dark.
    "skull",
    "ghost",
    "bat",
    "spider",
    "spider_web",
    "crescent_moon",
    "candle",
    "coffin",
    "eye",
    "black_cat",
    "broken_heart",
    "wilted_flower",
    // The unicorn recoloured, with red eyes.
    "nightmare",
);

/// Which bundled icon a Teams reaction key uses. Keys are names ("like") or
/// "<hex codepoints>_<name>" ("2714_heavycheckmark", "1f44d-1f3fb_thumbsup").
pub fn icon_name(key: &str) -> Option<&'static str> {
    let by_name = match key {
        "like" | "yes" | "thumbsup" => Some("like"),
        "heart" => Some("heart"),
        "laugh" => Some("laugh"),
        "surprised" => Some("surprised"),
        "sad" => Some("sad"),
        "angry" => Some("angry"),
        "muscle" => Some("muscle"),
        "check" | "heavycheckmark" => Some("check"),
        "fire" => Some("fire"),
        "clap" => Some("clap"),
        "party" => Some("party"),
        "smile" => Some("smile"),
        "wink" => Some("wink"),
        "cry" => Some("cry"),
        "thinking" => Some("thinking"),
        "ok" => Some("ok"),
        "pray" => Some("pray"),
        "eyes" => Some("eyes"),
        "100" | "hundred" => Some("hundred"),
        "rofl" => Some("rofl"),
        _ => None,
    };
    if by_name.is_some() {
        return by_name;
    }
    let first = key.split('_').next()?.split('-').next()?;
    match first {
        "1f44d" => Some("like"),
        "2764" => Some("heart"),
        "1f606" | "1f604" | "1f602" => Some("laugh"),
        "1f62e" | "1f62f" => Some("surprised"),
        "1f622" | "1f641" | "2639" => Some("sad"),
        "1f620" | "1f621" => Some("angry"),
        "1f4aa" => Some("muscle"),
        "2714" | "2705" => Some("check"),
        "1f525" => Some("fire"),
        "1f44f" => Some("clap"),
        "1f389" => Some("party"),
        "1f642" | "1f60a" => Some("smile"),
        "1f609" => Some("wink"),
        "1f62d" => Some("cry"),
        "1f914" => Some("thinking"),
        "1f44c" => Some("ok"),
        "1f64f" => Some("pray"),
        "1f440" => Some("eyes"),
        "1f4af" => Some("hundred"),
        "1f923" => Some("rofl"),
        _ => None,
    }
}

/// Every Fluent emoji, keyed by its code points (see [`key_of`]).
struct Set {
    bytes: Vec<u8>,
    index: HashMap<String, std::ops::Range<usize>>,
    /// The first character of every emoji, to pass over all others without building a key.
    firsts: std::collections::HashSet<char>,
}

fn set() -> &'static Set {
    static SET: std::sync::OnceLock<Set> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        use std::io::Read;
        let mut bytes = Vec::new();
        let read = flate2::read::ZlibDecoder::new(&include_bytes!("../assets/emoji/all.bin")[..])
            .read_to_end(&mut bytes);
        let mut index = HashMap::new();
        if read.is_ok() && bytes.starts_with(b"NTEMOJI1") {
            let mut at = 8;
            while at < bytes.len() {
                let key_len = bytes[at] as usize;
                let Some(key) = bytes.get(at + 1..at + 1 + key_len) else {
                    break;
                };
                let len_at = at + 1 + key_len;
                let Some(len) = bytes.get(len_at..len_at + 4) else {
                    break;
                };
                let start = len_at + 4;
                let end = start + u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
                if end > bytes.len() {
                    break;
                }
                index.insert(String::from_utf8_lossy(key).into_owned(), start..end);
                at = end;
            }
        }
        let firsts = index
            .keys()
            .filter_map(|k| u32::from_str_radix(k.split('-').next()?, 16).ok())
            .filter_map(char::from_u32)
            .collect();
        Set {
            bytes,
            index,
            firsts,
        }
    })
}

/// The set's key for an emoji's characters: hex code points joined by "-", without the
/// emoji-style selector (U+FE0F) or skin tones (only the default tone is bundled).
fn key_of(chars: impl Iterator<Item = char>) -> String {
    chars
        .filter(|c| *c != '\u{FE0F}' && !SKIN_TONES.contains(c))
        .map(|c| format!("{:04x}", c as u32))
        .collect::<Vec<_>>()
        .join("-")
}

const SKIN_TONES: std::ops::RangeInclusive<char> = '\u{1F3FB}'..='\u{1F3FF}';

/// Characters below U+1F000 that show as emoji without U+FE0F after them (Unicode's
/// Emoji_Presentation); the rest of that range (©, ☺, ❤...) stays text unless asked for.
fn emoji_by_default(c: char) -> bool {
    matches!(c as u32,
        0x231A..=0x231B | 0x23E9..=0x23EC | 0x23F0 | 0x23F3 | 0x25FD..=0x25FE | 0x2614..=0x2615
        | 0x2648..=0x2653 | 0x267F | 0x2693 | 0x26A1 | 0x26AA..=0x26AB | 0x26BD..=0x26BE
        | 0x26C4..=0x26C5 | 0x26CE | 0x26D4 | 0x26EA | 0x26F2..=0x26F3 | 0x26F5 | 0x26FA | 0x26FD
        | 0x2705 | 0x270A..=0x270B | 0x2728 | 0x274C | 0x274E | 0x2753..=0x2755 | 0x2757
        | 0x2795..=0x2797 | 0x27B0 | 0x27BF | 0x2B1B..=0x2B1C | 0x2B50 | 0x2B55)
}

/// Where the first emoji with a bundled picture is in `text` (a byte range), if any.
pub fn find(text: &str) -> Option<std::ops::Range<usize>> {
    for (start, base) in text.char_indices() {
        // Letters (Czech ones too) are never emoji; skip them before any lookup.
        if ((base as u32) < 0x2000 && !matches!(base, '0'..='9' | '#' | '*' | '\u{A9}' | '\u{AE}'))
            || !set().firsts.contains(&base)
        {
            continue;
        }
        // The cluster: the base, its selectors, skin tone and keycap mark, and further emoji
        // joined to it with U+200D; `first_end` is where it ends before the first join.
        let regional = |c: char| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
        let base_end = start + base.len_utf8();
        let mut end = base_end;
        let mut first_end = None;
        let mut rest = text[base_end..].chars().peekable();
        while let Some(&c) = rest.peek() {
            if c == '\u{FE0F}'
                || c == '\u{20E3}'
                || SKIN_TONES.contains(&c)
                || ('\u{E0020}'..='\u{E007F}').contains(&c)
            {
                end += c.len_utf8();
                rest.next();
            } else if c == '\u{200D}' {
                rest.next();
                let Some(next) = rest.next() else { break };
                first_end.get_or_insert(end);
                end += c.len_utf8() + next.len_utf8();
            } else if regional(base) && regional(c) && end == base_end {
                end += c.len_utf8();
                rest.next();
            } else {
                break;
            }
        }
        let joined = first_end.is_some();
        let first_end = first_end.unwrap_or(end);
        let found = if set().index.contains_key(&key_of(text[start..end].chars())) {
            Some(end)
        } else if joined
            && set()
                .index
                .contains_key(&key_of(text[start..first_end].chars()))
        {
            Some(first_end)
        } else {
            None
        };
        if let Some(end) = found {
            let piece = &text[start..end];
            let shown_as_emoji = if base.is_ascii() {
                piece.contains('\u{20E3}')
            } else {
                base as u32 >= 0x1F000
                    || emoji_by_default(base)
                    || piece.contains('\u{FE0F}')
                    || piece.chars().any(|c| SKIN_TONES.contains(&c))
            };
            if shown_as_emoji {
                return Some(start..end);
            }
        }
    }
    None
}

fn rasterise(bytes: &[u8]) -> Option<ColorImage> {
    let tree = resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = RASTER as f32 / size.width().max(size.height());
    let mut pixmap = resvg::tiny_skia::Pixmap::new(RASTER, RASTER)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia stores premultiplied RGBA, which is what egui's ColorImage holds too.
    let pixels = pixmap
        .pixels()
        .iter()
        .map(|p| egui::Color32::from_rgba_premultiplied(p.red(), p.green(), p.blue(), p.alpha()))
        .collect();
    Some(ColorImage::new([RASTER as usize, RASTER as usize], pixels))
}

/// Textures of the icons drawn so far, made on first use.
#[derive(Default)]
pub struct Icons {
    textures: HashMap<&'static str, Option<TextureHandle>>,
    characters: HashMap<String, Option<TextureHandle>>,
}

impl Icons {
    /// The icon for a reaction key, if one is bundled for it.
    pub fn get(&mut self, ctx: &egui::Context, key: &str) -> Option<TextureHandle> {
        self.named(ctx, icon_name(key)?)
    }

    /// A bundled icon by its file name ("unicorn").
    pub fn named(&mut self, ctx: &egui::Context, name: &'static str) -> Option<TextureHandle> {
        self.textures
            .entry(name)
            .or_insert_with(|| {
                let image = rasterise(svg(name)?)?;
                Some(ctx.load_texture(format!("emoji-{name}"), image, crate::theme::SMOOTH))
            })
            .clone()
    }

    /// The picture of an emoji written as characters (a piece [`find`] found).
    pub fn character(&mut self, ctx: &egui::Context, emoji: &str) -> Option<TextureHandle> {
        let key = key_of(emoji.chars());
        self.characters
            .entry(key)
            .or_insert_with_key(|key| {
                let svg = &set().bytes[set().index.get(key)?.clone()];
                Some(ctx.load_texture(
                    format!("emoji-{key}"),
                    rasterise(svg)?,
                    crate::theme::SMOOTH,
                ))
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bundled_icon_renders() {
        for name in [
            "like",
            "heart",
            "laugh",
            "surprised",
            "sad",
            "angry",
            "muscle",
            "check",
            "fire",
            "clap",
            "party",
            "smile",
            "wink",
            "cry",
            "thinking",
            "ok",
            "pray",
            "eyes",
            "hundred",
            "rofl",
            "unicorn",
            "rainbow",
            "sparkles",
            "rocket",
            "trex",
            "cat",
            "skull",
            "ghost",
            "bat",
            "spider",
            "spider_web",
            "crescent_moon",
            "candle",
            "coffin",
            "eye",
            "black_cat",
            "broken_heart",
            "wilted_flower",
            "nightmare",
        ] {
            let img =
                rasterise(svg(name).unwrap()).unwrap_or_else(|| panic!("{name} didn't render"));
            assert!(img.pixels.iter().any(|p| p.a() > 0), "{name} is empty");
        }
    }

    #[test]
    fn whole_set_loads_and_renders() {
        assert!(set().index.len() > 1500);
        for key in ["1f600", "2764", "1f468-200d-1f4bb", "0031-20e3"] {
            let range = set()
                .index
                .get(key)
                .unwrap_or_else(|| panic!("{key} missing"))
                .clone();
            assert!(
                rasterise(&set().bytes[range]).is_some(),
                "{key} didn't render"
            );
        }
    }

    #[test]
    fn finds_emoji_in_text() {
        let found = |t: &'static str| find(t).map(|r| &t[r]);
        assert_eq!(found("hi 🍎 there"), Some("🍎"));
        assert_eq!(found("ok 👍🏽!"), Some("👍🏽"));
        assert_eq!(found("dev 👨‍💻 yes"), Some("👨‍💻"));
        assert_eq!(found("love ❤️"), Some("❤️"));
        assert_eq!(found("key 1️⃣"), Some("1️⃣"));
        assert_eq!(found("peace ✌🏽"), Some("✌🏽"));
        // Text-style symbols and plain digits stay text.
        assert_eq!(found("© 2026 ❤ 42 ✓ příliš"), None);
        // A joined sequence the set lacks falls back to its first emoji.
        assert_eq!(found("🦄‍🍎"), Some("🦄"));
    }

    #[test]
    fn keys_map_to_icons() {
        assert_eq!(icon_name("like"), Some("like"));
        assert_eq!(icon_name("2714_heavycheckmark"), Some("check"));
        assert_eq!(icon_name("1f44d-1f3fb_thumbsup"), Some("like"));
        assert_eq!(icon_name("1f9a5_sloth"), None);
    }
}
