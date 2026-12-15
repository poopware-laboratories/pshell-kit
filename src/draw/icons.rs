// SPDX-License-Identifier: AGPL-3.0-or-later
//! Material glyphs, shapes and plates for icons.

use crate::draw::surface::{Rect, Surface};
use resvg::{tiny_skia, usvg};

const GLYPHS: &str = include_str!("../../data/glyphs.txt");

pub fn path(name: &str) -> Option<&'static str> {
    GLYPHS
        .lines()
        .find_map(|l| l.strip_prefix(name)?.strip_prefix(' '))
}

pub fn svg(text: &[u8], px: i32) -> Option<Surface> {
    let t = usvg::Tree::from_data(text, &usvg::Options::default(), &Default::default()).ok()?;
    let mut p = tiny_skia::Pixmap::new(px as u32, px as u32)?;
    let k = px as f32 / t.size().width().max(t.size().height());
    let move_to = |v: f32| (px as f32 - v * k) / 2.0;
    let at = tiny_skia::Transform::from_row(
        k,
        0.0,
        0.0,
        k,
        move_to(t.size().width()),
        move_to(t.size().height()),
    );
    resvg::render(&t, at, &mut p.as_mut());
    Some(Surface::from_rgba(px, px, p.data(), true))
}

/// A glyph in one colour.
pub fn glyph(name: &str, px: i32, rgb: u32) -> Surface {
    let d = path(name).or_else(|| path("apps")).unwrap_or("");
    svg(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#{rgb:06x}" d="{d}"/></svg>"##).as_bytes(), px).unwrap_or_else(|| Surface::new(px, px))
}

/// A circle with soft lobes.
pub fn cookie(px: i32, lobes: f32, depth: f32, rgb: u32) -> Surface {
    turned_cookie(px, lobes, depth, 0.0, rgb)
}
/// The same, turned by `degrees`.
pub fn turned_cookie(px: i32, lobes: f32, depth: f32, degrees: f32, rgb: u32) -> Surface {
    let mut d = String::new();
    let turn = degrees.to_radians();
    for i in 0..180 {
        let a = i as f32 / 180.0 * std::f32::consts::TAU;
        let r = 50.0 * (1.0 - depth + depth * (lobes * (a - turn)).cos());
        d += &format!(
            "{}{:.2} {:.2}",
            if i == 0 { "M" } else { "L" },
            50.0 + r * a.sin(),
            50.0 - r * a.cos()
        );
    }
    svg(format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path fill="#{rgb:06x}" d="{d}Z"/></svg>"##).as_bytes(), px).unwrap_or_else(|| Surface::new(px, px))
}

pub fn plate(shape: &str, px: i32, rgb: u32) -> Surface {
    if shape == "cookie" {
        return cookie(px, 9.0, 0.06, rgb);
    }
    let r = match shape {
        "squircle" => 0.36,
        "rounded" => 0.22,
        "square" => 0.06,
        _ => 0.5,
    };
    let mut s = Surface::new(px, px);
    s.round(Rect::new(0, 0, px, px), px as f32 * r, 0xff00_0000 | rgb);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyphs_and_shapes() {
        for g in [
            "search",
            "apps",
            "settings",
            "music_note",
            "video_library",
            "play_arrow",
        ] {
            assert!(path(g).is_some(), "{g}");
            assert!(glyph(g, 24, 0xffffff).px.iter().any(|&p| p != 0), "{g}");
        }
        for shape in ["circle", "squircle", "rounded", "square", "cookie"] {
            assert!(
                plate(shape, 48, 0x336699).px.iter().any(|&p| p != 0),
                "{shape}"
            );
        }
    }
}
