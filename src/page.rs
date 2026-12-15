// SPDX-License-Identifier: AGPL-3.0-or-later
//! A whole page of an app, drawn at once: the title and its buttons, the body, the side where there is
//! room, the foot, a dialog and the round button. pShellMaterial draws the same parts on layers of its own;
//! this is for a window, which can afford to draw everything again.

use crate::app::{Item, Look, View};
use crate::draw::surface::{Rect, Surface};
use crate::draw::text::{Text, Weight};
use crate::draw::theme::Theme;
use crate::pen::{Hit, PAD, Pen, What, joins, solid};

#[derive(Default)]
pub struct Page {
    pub view: View,
    /// How far the body is scrolled, and how far it can be.
    pub scroll: f32,
    pub max: f32,
    pub side_scroll: f32,
    pub side_max: f32,
    /// Where things can be touched, in the window, the last on top.
    pub hits: Vec<Hit>,
    pub viewport: Rect,
    pub side_view: Rect,
    pub focus: Option<u16>,
    pub cursor: usize,
    /// Draws a button that closes the window, for desktops that leave that to the window.
    pub close: bool,
    pub close_at: Option<Rect>,
    /// The items of the body on the screen.
    pub shown: std::ops::Range<usize>,
    drawn: bool,
}

/// What a page is drawn with.
pub struct Tools<'a> {
    pub text: &'a mut Text,
    pub theme: &'a Theme,
    /// Pixels to a dp, and how large text is.
    pub k: f32,
    pub f: f32,
}

impl Page {
    /// Shows another view, keeping where it was scrolled to.
    pub fn show(&mut self, v: View) {
        if v.title != self.view.title {
            self.scroll = 0.0;
            self.side_scroll = 0.0;
            self.drawn = false;
        }
        self.view = v;
    }

    pub fn draw(&mut self, s: &mut Surface, tools: Tools) {
        let Tools { text, theme, k, f } = tools;
        let px = |v: f32| (v * k).round() as i32;
        let area = s.bounds();
        let wide = area.w as f32 / k >= 700.0;
        let mut pen = Pen {
            logo: None,
            text,
            t: theme,
            k,
            f,
            focus: self.focus,
            cursor: self.cursor,
        };
        let v = &self.view;
        let pad = px(if wide { 24.0 } else { PAD - 2.0 });
        let top = px(64.0);
        let foot = if v.foot.is_empty() && v.said.is_empty() {
            0
        } else {
            px(68.0)
        };
        let side = if v.side.is_empty() || !wide {
            0
        } else {
            area.w
                * if v.side_part == 0 {
                    54
                } else {
                    v.side_part as i32
                }
                / 100
        };
        let room = area.w - side;
        let w = if v.full {
            room - 2 * pad
        } else {
            (room - 2 * pad).min(px(680.0))
        };
        let viewport = if v.picture.is_some() {
            Rect::new(0, top, area.w, area.h - top - foot)
        } else {
            Rect::new(side + (room - w) / 2, top, w, area.h - top - foot)
        };
        let dark = v.picture.is_some();
        let (back, ink) = if dark {
            (0xff00_0000, 0xffffff)
        } else {
            (solid(theme.surface), theme.text)
        };
        let mut hits = vec![];
        s.clear(area, back);

        // --- the title and its buttons
        let mid = px(32.0);
        let d = px(48.0);
        let mut x = pad;
        if v.back {
            let b = Rect::new(px(4.0), mid - d / 2, d, d);
            pen.glyph(s, "arrow_back", 24.0, b.x + d / 2, mid, ink);
            hits.push(hit(b, What::Back, false));
            x = px(60.0);
        }
        let mut right = area.w - px(8.0);
        self.close_at = None;
        if self.close {
            right -= d;
            pen.glyph(s, "close", 24.0, right + d / 2, mid, ink);
            self.close_at = Some(Rect::new(right, mid - d / 2, d, d));
        }
        for (g, m) in v.actions.iter().rev() {
            right -= d;
            pen.glyph(s, g, 24.0, right + d / 2, mid, ink);
            hits.push(hit(
                Rect::new(right, mid - d / 2, d, d),
                What::Tap(*m),
                false,
            ));
        }
        pen.say(
            s,
            x,
            mid + (8.0 * f) as i32,
            right - x - px(8.0),
            22.0,
            &v.title,
            ink,
            Weight::Medium,
            false,
        );

        // --- the side, scrolled on its own
        self.side_view = Rect::new(0, top, side, area.h - foot - top);
        if side > 0 {
            let w = side - pad - px(8.0);
            let (total, places) = lay(&mut pen, &v.side, w, px);
            self.side_max = (total - self.side_view.h).max(0) as f32;
            self.side_scroll = self.side_scroll.clamp(0.0, self.side_max);
            let mut pic = Surface::new(side, self.side_view.h.max(1));
            pic.clear(pic.bounds(), back);
            let at = self.side_scroll as i32;
            let mut mine = vec![];
            for (i, it) in v.side.iter().enumerate() {
                let p = places[i].0;
                let r = Rect::new(pad, p.y - at, w, p.h);
                let seen = r.y < pic.h && r.y + r.h > 0;
                pen.draw(&mut pic, it, r, places[i].1, &mut mine, false, seen);
            }
            s.draw(&pic, pic.bounds(), 0, top, 1.0);
            hits.extend(within(mine, self.side_view, 0, top));
        }

        // --- the foot
        if foot > 0 {
            let r = Rect::new(0, area.h - foot, area.w, foot);
            let steps = v.steps.1 > 0;
            if !dark {
                s.clear(
                    r,
                    solid(if steps {
                        theme.surface
                    } else {
                        theme.container
                    }),
                );
            }
            let w = if v.foot.is_empty() { 0 } else { r.w - 2 * pad };
            if !v.said.is_empty() {
                let room = r.w - 2 * pad - if v.foot.is_empty() { 0 } else { r.w / 2 };
                let y = r.y + foot / 2 + (5.0 * f) as i32;
                pen.say(s, pad, y, room, 15.0, &v.said, ink, Weight::Regular, false);
            }
            let (quiet, rest): (Vec<_>, Vec<_>) = v
                .foot
                .iter()
                .cloned()
                .partition(|b| steps && b.1 == Look::Quiet);
            if steps {
                let (on, n) = (v.steps.0 as i32, v.steps.1 as i32);
                let (d, gap) = (px(8.0), px(6.0));
                let mut x = area.w / 2 - (n * d + (n - 1) * gap + px(16.0)) / 2;
                let y = r.y + px(34.0) - d / 2;
                for i in 0..n {
                    let wide = if i == on { px(24.0) } else { d };
                    let c = if i == on {
                        theme.primary
                    } else {
                        theme.outline
                    };
                    s.round(Rect::new(x, y, wide, d), d as f32 / 2.0, solid(c));
                    x += wide + gap;
                }
                for (i, b) in quiet.into_iter().enumerate() {
                    let bw = pen
                        .text
                        .line(&b.0, 15.0 * f, Weight::Medium, w as f32)
                        .width as i32
                        + px(44.0);
                    let at = Rect::new(pad - px(12.0) + i as i32 * bw, r.y + px(6.0), bw, px(56.0));
                    pen.draw(
                        s,
                        &Item::Buttons(vec![b]),
                        at,
                        (true, true),
                        &mut hits,
                        false,
                        true,
                    );
                }
            }
            let at = Rect::new(pad, r.y + px(6.0), w, px(56.0));
            pen.draw(
                s,
                &Item::Buttons(rest),
                at,
                (true, true),
                &mut hits,
                false,
                true,
            );
        }

        // --- the body
        let (total, places) = lay(&mut pen, &v.body, viewport.w, px);
        let total = if v.body.is_empty() {
            0
        } else {
            total + px(4.0)
        };
        let was_end = self.scroll >= self.max - 2.0;
        self.max = (total - viewport.h).max(0) as f32;
        if v.bottom && (!self.drawn || was_end) {
            self.scroll = self.max;
        }
        self.scroll = self.scroll.clamp(0.0, self.max);
        if let Some(p) = &v.picture {
            let p = &p.0;
            let z = (viewport.w as f32 / p.w as f32).min(viewport.h as f32 / p.h as f32);
            let fit = p.resized((p.w as f32 * z) as i32, (p.h as f32 * z) as i32);
            let (x, y) = (
                viewport.x + (viewport.w - fit.w) / 2,
                viewport.y + (viewport.h - fit.h) / 2,
            );
            s.draw(&fit, fit.bounds(), x, y, 1.0);
            hits.push(hit(viewport, What::Wall, false));
        } else if viewport.w > 0 && viewport.h > 0 {
            let mut body = Surface::new(viewport.w, viewport.h);
            body.clear(body.bounds(), back);
            let at = self.scroll as i32;
            let mut mine = vec![];
            let mut shown: Option<(usize, usize)> = None;
            for (i, it) in v.body.iter().enumerate() {
                let p = places[i].0;
                let r = Rect::new(0, p.y + px(4.0) - at, p.w, p.h);
                let seen = r.y < body.h && r.y + r.h > 0;
                if seen {
                    shown = Some((shown.map_or(i, |s| s.0), i + 1));
                }
                pen.draw(&mut body, it, r, places[i].1, &mut mine, true, seen);
            }
            s.draw(&body, body.bounds(), viewport.x, viewport.y, 1.0);
            self.shown = shown.map_or(0..0, |(a, b)| a..b);
            hits.extend(within(mine, viewport, viewport.x, viewport.y));
        }
        if let Some((g, t)) = &v.empty {
            let (cx, cy) = (viewport.x + viewport.w / 2, viewport.y + viewport.h * 2 / 5);
            pen.glyph(s, g, 48.0, cx, cy - px(24.0), theme.text_dim);
            let y = cy + px(28.0);
            pen.say(
                s,
                viewport.x,
                y,
                viewport.w,
                16.0,
                t,
                theme.text_dim,
                Weight::Regular,
                true,
            );
        }

        // --- something to answer first
        if let Some(q) = &v.dialog {
            hits.clear();
            let w = (area.w - 2 * px(20.0)).min(px(440.0));
            let inner = w - 2 * px(24.0);
            let heights: Vec<i32> = q.body.iter().map(|i| pen.height(i, inner)).collect();
            let high = px(44.0)
                + (28.0 * f) as i32
                + heights.iter().sum::<i32>()
                + q.body.len() as i32 * px(8.0);
            let r = Rect::new(
                (area.w - w) / 2,
                px(40.0).min((area.h - high).max(0) / 2),
                w,
                high,
            );
            s.fill(area, 0x6600_0000);
            let face = if theme.dark {
                theme.container_high
            } else {
                theme.surface
            };
            s.round(r, 28.0 * k, solid(face));
            hits.push(hit(area, What::Leave, false));
            hits.push(hit(r, What::Wall, false));
            let mut y = r.y + px(24.0);
            let x = r.x + px(24.0);
            pen.say(
                s,
                x,
                y + (20.0 * f) as i32,
                inner,
                20.0,
                &q.title,
                theme.text,
                Weight::Medium,
                false,
            );
            y += (28.0 * f) as i32 + px(8.0);
            for (i, (it, high)) in q.body.iter().zip(heights).enumerate() {
                let e = (
                    i == 0 || !joins(&q.body[i - 1]),
                    q.body.get(i + 1).is_none_or(|n| !joins(n)),
                );
                pen.draw(
                    s,
                    it,
                    Rect::new(x, y, inner, high),
                    e,
                    &mut hits,
                    false,
                    true,
                );
                y += high + px(8.0);
            }
        } else if let Some((g, m)) = v.fab {
            let d = px(60.0);
            let r = Rect::new(area.w - d - px(20.0), area.h - d - px(16.0) - foot, d, d);
            s.shadow(r, 18.0 * k, 5.0 * k, 2, 0.35);
            s.round(r, 18.0 * k, solid(theme.primary_container));
            pen.glyph(
                s,
                g,
                26.0,
                r.x + d / 2,
                r.y + d / 2,
                theme.on_primary_container,
            );
            hits.push(hit(r, What::Tap(m), false));
        }
        self.viewport = viewport;
        self.hits = hits;
        self.drawn = true;
    }

    /// What is at a point of the window: the last drawn first.
    pub fn at(&self, x: f32, y: f32) -> Option<&Hit> {
        let inside = |r: &Rect| {
            x >= r.x as f32 && y >= r.y as f32 && x < (r.x + r.w) as f32 && y < (r.y + r.h) as f32
        };
        self.hits.iter().rev().find(|h| inside(&h.r))
    }

    /// Scrolls what is under the point. True when anything moved.
    pub fn scroll_by(&mut self, dy: f32, x: f32) -> bool {
        let (at, max) = if x < self.side_view.w as f32 {
            (&mut self.side_scroll, self.side_max)
        } else {
            (&mut self.scroll, self.max)
        };
        let was = *at;
        *at = (*at + dy).clamp(0.0, max);
        *at != was
    }

    /// The text of a field, if it is on the page.
    pub fn field(&self, id: u16) -> Option<&str> {
        let v = &self.view;
        let items = v.body.iter().chain(&v.side);
        let dialog = v.dialog.iter().flat_map(|d| &d.body);
        items.chain(dialog).find_map(|i| match i {
            Item::Field { id: f, text, .. } if *f == id => Some(text.as_str()),
            _ => None,
        })
    }
}

fn hit(r: Rect, what: What, body: bool) -> Hit {
    Hit {
        r,
        what,
        body,
        radius: 0.0,
    }
}

/// Where each item goes, whether it joins those around it, and how tall all are.
type Places = Vec<(Rect, (bool, bool))>;

fn lay(pen: &mut Pen, items: &[Item], w: i32, px: impl Fn(f32) -> i32) -> (i32, Places) {
    let mut y = 0;
    let mut places = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let high = pen.height(it, w);
        let e = (
            i == 0 || !joins(&items[i - 1]),
            items.get(i + 1).is_none_or(|n| !joins(n)),
        );
        places.push((Rect::new(0, y, w, high), e));
        y += high + if joins(it) && !e.1 { px(2.0) } else { px(8.0) };
    }
    (y + px(8.0), places)
}

/// Hits drawn on a part of the window, moved to where that part is and cut to it.
fn within(hits: Vec<Hit>, view: Rect, x: i32, y: i32) -> impl Iterator<Item = Hit> {
    hits.into_iter().filter_map(move |mut h| {
        h.r.x += x;
        h.r.y += y;
        let r = h.r.clip(&view);
        (!r.empty()).then_some(Hit { r, ..h })
    })
}

/// An app's page as a picture: `size` in dp, `k` pixels to a dp. For tests, and pictures of apps.
pub fn picture(mut app: Box<dyn crate::app::App>, size: (i32, i32), k: f32) -> Surface {
    let (send, _jobs) = std::sync::mpsc::channel();
    let mut cfg =
        crate::settings::Settings::load(std::path::Path::new("/nonexistent"), Default::default());
    let cx = crate::app::Cx {
        cfg: &mut cfg,
        wide: size.0 >= 700,
        size: (size.0 as f32, size.1 as f32),
        k,
        out: vec![],
        jobs: &send,
        id: "picture",
        started: 0,
    };
    let mut page = Page::default();
    page.show(app.view(&cx));
    let mut s = Surface::new((size.0 as f32 * k) as i32, (size.1 as f32 * k) as i32);
    let theme = Theme::new(0x4285f4, false, "tonal");
    let mut text = Text::new().expect("fonts");
    page.draw(
        &mut s,
        Tools {
            text: &mut text,
            theme: &theme,
            k,
            f: k,
        },
    );
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::View;

    #[test]
    fn a_page_says_what_can_be_touched() {
        let mut page = Page::default();
        let rows = (0..30)
            .map(|i| Item::row("info", format!("Row {i}"), "", (1, i)))
            .collect();
        page.show(View {
            title: "Test".into(),
            back: true,
            body: rows,
            ..Default::default()
        });
        let theme = Theme::new(0x4285f4, false, "tonal");
        let mut text = Text::new().expect("fonts");
        let mut s = Surface::new(400, 700);
        page.draw(
            &mut s,
            Tools {
                text: &mut text,
                theme: &theme,
                k: 1.0,
                f: 1.0,
            },
        );
        assert!(matches!(
            page.at(20.0, 30.0).map(|h| &h.what),
            Some(What::Back)
        ));
        let first = page.viewport.y as f32 + 20.0;
        assert!(matches!(
            page.at(200.0, first).map(|h| &h.what),
            Some(What::Tap((1, 0)))
        ));
        assert_eq!(page.shown.start, 0);
        assert!(page.shown.end < 30, "only some rows are on the screen");
        // Scrolled to the end, the last row is there and nothing is under the title.
        assert!(page.scroll_by(1e9, 200.0));
        page.draw(
            &mut s,
            Tools {
                text: &mut text,
                theme: &theme,
                k: 1.0,
                f: 1.0,
            },
        );
        assert_eq!(page.shown.end, 30);
        assert!(
            page.hits
                .iter()
                .all(|h| h.what == What::Back || h.r.y >= page.viewport.y)
        );
    }
}
