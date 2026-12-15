// SPDX-License-Identifier: AGPL-3.0-or-later
//! Shaping and drawing text.

use crate::draw::surface::Surface;
use std::path::PathBuf;
use swash::scale::{Render, ScaleContext, Source, StrikeWith, image::Content, image::Image};
use swash::shape::ShapeContext;
use swash::zeno::{Format, Vector};
use swash::{CacheKey, FontDataRef, FontRef, StringId};

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Regular,
    Medium,
}

struct Font {
    data: Vec<u8>,
    /// Which one, in a file with several.
    index: usize,
    key: CacheKey,
}

pub struct Text {
    fonts: [Font; 2],
    /// Colour pictures for what the letters' font has no shape for, if one is installed.
    emoji: Option<Font>,
    shape: ShapeContext,
    scale: ScaleContext,
    /// Its own, as both are used for one line.
    pictures: ScaleContext,
}

/// One line, ready to draw.
pub struct Line {
    /// Each shape, where it starts, and whether it comes from the emoji font.
    glyphs: Vec<(u16, f32, bool)>,
    pub width: f32,
    size: f32,
    weight: Weight,
}

/// A font the shell can use, the best first. Distributions put them in different folders.
fn find(name: &str) -> Option<Vec<u8>> {
    find_one(&[
        format!("Inter-{name}.otf"),
        format!("Inter-{name}.ttf"),
        "Inter.ttc".into(),
        format!("NotoSans-{name}.ttf"),
        format!("NotoSans-{name}.otf"),
        "NotoSans-Regular.ttf".into(),
        "DejaVuSans.ttf".into(),
        "LiberationSans-Regular.ttf".into(),
        "Arial.ttf".into(),
    ])
}

/// The first of these files found in the font folders.
fn find_one(wanted: &[String]) -> Option<Vec<u8>> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::var_os("PSHELL_FONTS")
        .map(PathBuf::from)
        .into_iter()
        .collect();
    dirs.extend([
        home.join(".local/share/fonts"),
        "/usr/share/fonts".into(),
        "/usr/local/share/fonts".into(),
        "/run/current-system/sw/share/X11/fonts".into(),
        "/System/Library/Fonts/Supplemental".into(),
    ]);
    let mut best: Option<(usize, PathBuf)> = None;
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(p);
            } else if let Some(i) = wanted
                .iter()
                .position(|w| e.file_name() == w.as_str())
                .filter(|i| best.as_ref().is_none_or(|b| *i <= b.0))
            {
                best = Some((i, p));
            }
        }
    }
    std::fs::read(best?.1).ok()
}

impl Text {
    pub fn new() -> Result<Text, String> {
        let load = |name: &str| {
            let data =
                find(name).ok_or("no font found: install Inter, Noto Sans or DejaVu Sans")?;
            let named = |f: &FontRef| {
                f.localized_strings()
                    .find_by_id(StringId::Full, None)
                    .is_some_and(|s| s.chars().eq(format!("Inter {name}").chars()))
            };
            let index = FontDataRef::new(&data)
                .and_then(|d| d.fonts().position(|f| named(&f)))
                .unwrap_or(0);
            let key = FontRef::from_index(&data, index)
                .ok_or("the font can't be read")?
                .key;
            Ok::<_, String>(Font { data, index, key })
        };
        // Noto's colour emoji, as Android has; Twemoji where that is what is installed.
        let emoji = find_one(&[
            "NotoColorEmoji.ttf".into(),
            "Twemoji.ttf".into(),
            "TwitterColorEmoji-SVGinOT.ttf".into(),
        ])
        .or_else(|| std::env::var_os("PSHELL_EMOJI").and_then(|p| std::fs::read(p).ok()))
        .and_then(|data| {
            let key = FontRef::from_index(&data, 0)?.key;
            Some(Font {
                data,
                index: 0,
                key,
            })
        });
        Ok(Text {
            fonts: [load("Regular")?, load("Medium")?],
            emoji,
            shape: ShapeContext::new(),
            scale: ScaleContext::new(),
            pictures: ScaleContext::new(),
        })
    }

    /// Whether emoji can be shown, in colour.
    pub fn has_emoji(&self) -> bool {
        self.emoji.is_some()
    }

    fn font(fonts: &[Font; 2], w: Weight) -> FontRef<'_> {
        Self::of(&fonts[w as usize])
    }
    fn of(f: &Font) -> FontRef<'_> {
        let mut r = FontRef::from_index(&f.data, f.index).expect("read once already");
        r.key = f.key;
        r
    }

    /// Cuts what doesn't fit in `max` and ends it with an ellipsis.
    pub fn line(&mut self, text: &str, size: f32, weight: Weight, max: f32) -> Line {
        let whole = self.shaped(text, size, weight);
        if whole.width <= max {
            return whole;
        }
        let mut s: Vec<char> = text.chars().collect();
        while s.pop().is_some() {
            let t: String = s.iter().collect::<String>().trim_end().to_owned() + "…";
            let l = self.shaped(&t, size, weight);
            if l.width <= max || s.is_empty() {
                return l;
            }
        }
        whole
    }

    /// Where the lines of a longer text start and end, in bytes. Breaks between words, or inside one that is too long.
    pub fn wrap(&mut self, text: &str, size: f32, weight: Weight, max: f32) -> Vec<(usize, usize)> {
        let mut out = vec![];
        let mut at = 0;
        for part in text.split('\n') {
            let end = at + part.len();
            let mut from = at;
            if self.shaped(part, size, weight).width > max {
                let (mut x, mut pos) = (0.0, at);
                for word in part.split_inclusive(' ') {
                    let w = self.shaped(word, size, weight).width;
                    let bare = self.shaped(word.trim_end(), size, weight).width;
                    if x + bare > max && pos > from {
                        out.push((from, pos));
                        (from, x) = (pos, 0.0);
                    }
                    if bare > max {
                        for (i, c) in word.char_indices() {
                            let cw = self.shaped(c.encode_utf8(&mut [0; 4]), size, weight).width;
                            if x + cw > max && pos + i > from {
                                out.push((from, pos + i));
                                (from, x) = (pos + i, 0.0);
                            }
                            x += cw;
                        }
                    } else {
                        x += w;
                    }
                    pos += word.len();
                }
            }
            out.push((from, end));
            at = end + 1;
        }
        out
    }

    /// Parts of the text and which font each needs: the emoji font for what the letters' font lacks, with what
    /// joins or changes an emoji kept beside it.
    fn runs<'a>(&self, text: &'a str, weight: Weight) -> Vec<(&'a str, bool)> {
        let Some(e) = &self.emoji else {
            return vec![(text, false)];
        };
        let (main, emoji) = (
            Self::font(&self.fonts, weight).charmap(),
            Self::of(e).charmap(),
        );
        let joins = |c: char| matches!(c as u32, 0x200D | 0xFE0F | 0x20E3 | 0x1F3FB..=0x1F3FF | 0xE0020..=0xE007F);
        let mut out: Vec<(&str, bool)> = vec![];
        let mut start = 0;
        let mut last: Option<bool> = None;
        for (i, c) in text.char_indices() {
            let is = match last {
                Some(true) if joins(c) => true,
                _ => {
                    main.map(c) == 0 && emoji.map(c) != 0
                        || (c as u32) >= 0x1F000 && emoji.map(c) != 0
                }
            };
            if last.is_some_and(|l| l != is) {
                out.push((&text[start..i], last.unwrap()));
                start = i;
            }
            last = Some(is);
        }
        out.push((&text[start..], last.unwrap_or(false)));
        out
    }

    fn shaped(&mut self, text: &str, size: f32, weight: Weight) -> Line {
        let (mut glyphs, mut x) = (Vec::new(), 0.0);
        for (part, emoji) in self.runs(text, weight) {
            let font = match (&self.emoji, emoji) {
                (Some(e), true) => Self::of(e),
                _ => Self::font(&self.fonts, weight),
            };
            let mut sh = self.shape.builder(font).size(size).build();
            sh.add_str(part);
            sh.shape_with(|c| {
                for g in c.glyphs {
                    glyphs.push((g.id, x + g.x, emoji));
                    x += g.advance;
                }
            });
        }
        Line {
            glyphs,
            width: x,
            size,
            weight,
        }
    }

    /// `y` is the baseline.
    pub fn draw(&mut self, s: &mut Surface, l: &Line, x: f32, y: f32, color: u32) {
        let mut scaler = self
            .scale
            .builder(Self::font(&self.fonts, l.weight))
            .size(l.size)
            .hint(false)
            .build();
        let mut pictures = self
            .emoji
            .as_ref()
            .map(|e| self.pictures.builder(Self::of(e)).size(l.size).build());
        for &(id, gx, emoji) in &l.glyphs {
            let at = x + gx;
            if emoji {
                // In colour, from the font's own pictures, made the size of the text.
                let Some(sc) = pictures.as_mut() else {
                    continue;
                };
                let mut img = Image::new();
                let ok = Render::new(&[
                    Source::ColorBitmap(StrikeWith::BestFit),
                    Source::ColorOutline(0),
                ])
                .format(Format::Subpixel)
                .render_into(sc, id, &mut img);
                if ok && img.placement.width > 0 && img.content == Content::Color {
                    let p = img.placement;
                    let pic = Surface::from_rgba(p.width as i32, p.height as i32, &img.data, false);
                    s.draw(
                        &pic,
                        pic.bounds(),
                        at.round() as i32 + p.left,
                        y.round() as i32 - p.top,
                        1.0,
                    );
                }
                continue;
            }
            let mut img = Image::new();
            let ok = Render::new(&[Source::Outline])
                .format(Format::Alpha)
                .offset(Vector::new(at.fract(), 0.0))
                .render_into(&mut scaler, id, &mut img);
            if ok && img.placement.width > 0 {
                let p = img.placement;
                s.mask(
                    at.floor() as i32 + p.left,
                    y.round() as i32 - p.top,
                    p.width as i32,
                    &img.data,
                    color,
                );
            }
        }
    }

    /// White text on a picture: a soft dark edge keeps it readable, as Trebuchet does.
    pub fn draw_shaded(
        &mut self,
        s: &mut Surface,
        l: &Line,
        x: f32,
        y: f32,
        color: u32,
        shade: bool,
    ) {
        if shade {
            for (dx, dy, a) in [
                (0.0, 1.0, 0.30),
                (-1.0, 1.0, 0.14),
                (1.0, 1.0, 0.14),
                (0.0, 2.0, 0.14),
            ] {
                self.draw(s, l, x + dx, y + dy, crate::draw::surface::color(0, a));
            }
        }
        self.draw(s, l, x, y, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs an emoji font: Noto Color Emoji, or one named by PSHELL_EMOJI.
    #[test]
    fn emoji_come_in_colour() {
        let Ok(mut t) = Text::new() else { return };
        if t.emoji.is_none() {
            return;
        }
        let l = t.line("Hi 👋🏽 🇵🇹 ok", 32.0, Weight::Regular, 1000.0);
        let mut s = Surface::new(400, 60);
        s.clear(s.bounds(), 0xffff_ffff);
        t.draw(&mut s, &l, 10.0, 44.0, 0xff00_0000);
        if let Some(p) = std::env::var_os("PSHELL_TEXT_PICTURE") {
            s.save(p.to_str().unwrap()).unwrap();
        }
        // Something neither black, white nor grey: the colour of a picture.
        let coloured = s.px.iter().any(|&p| {
            let (r, g, b) = ((p >> 16) & 255, (p >> 8) & 255, p & 255);
            r.max(g).max(b) - r.min(g).min(b) > 60
        });
        assert!(coloured);
        // The hand and its skin tone are one picture, as is the flag.
        assert_eq!(l.glyphs.iter().filter(|g| g.2).count(), 2, "{:?}", l.glyphs);
    }
}
