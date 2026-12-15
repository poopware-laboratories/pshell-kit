// SPDX-License-Identifier: AGPL-3.0-or-later
//! Measures and draws the items of a [`View`](crate::app::View), and says where they can be touched.

use crate::app::{Cell, End, Item, Look, Msg, Row};
use crate::draw::icons;
use crate::draw::surface::{Rect, Surface, color};
use crate::draw::text::{Text, Weight};
use crate::draw::theme::Theme;

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Tap(Msg),
    Slide(Msg),
    Field(u16),
    Back,
    /// Nothing, but keeps what is below from being touched.
    Wall,
    Leave,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub r: Rect,
    pub what: What,
    /// On the body, which scrolls.
    pub body: bool,
    pub radius: f32,
}

pub const PAD: f32 = 18.0;

/// Draws items. Measures first, so that both can't disagree.
pub struct Pen<'a> {
    /// The device's own logo, for [`Item::Art`] named "logo".
    pub logo: Option<fn(&str, i32) -> Surface>,
    pub text: &'a mut Text,
    pub t: &'a Theme,
    pub k: f32,
    pub f: f32,
    pub focus: Option<u16>,
    pub cursor: usize,
}

pub fn solid(c: u32) -> u32 {
    0xff00_0000 | c
}

impl Pen<'_> {
    pub fn px(&self, v: f32) -> i32 {
        (v * self.k).round() as i32
    }
    pub fn looks(&self, l: Look, on: bool) -> (Option<u32>, u32) {
        let t = self.t;
        match l {
            _ if on => (Some(t.primary), t.on_primary),
            Look::Plain => (None, t.text),
            Look::Quiet => (None, t.primary),
            Look::Tonal => (Some(t.secondary_container), t.on_secondary_container),
            Look::Filled => (Some(t.primary), t.on_primary),
            Look::Danger => (Some(0xba1a1a), 0xffffff),
            Look::Faint => (None, mix(t.surface, t.text_dim, 0.55)),
        }
    }
    pub fn say(
        &mut self,
        s: &mut Surface,
        x: i32,
        base: i32,
        w: i32,
        size: f32,
        text: &str,
        ink: u32,
        weight: Weight,
        middle: bool,
    ) -> f32 {
        let l = self.text.line(text, size * self.f, weight, w.max(1) as f32);
        let x = x as f32
            + if middle {
                (w as f32 - l.width) / 2.0
            } else {
                0.0
            };
        self.text.draw(s, &l, x, base as f32, solid(ink));
        l.width
    }
    pub fn glyph(&self, s: &mut Surface, name: &str, size: f32, mx: i32, my: i32, ink: u32) {
        debug_assert!(icons::path(name).is_some(), "no glyph {name}");
        let g = icons::glyph(name, self.px(size), ink);
        s.draw(&g, g.bounds(), mx - g.w / 2, my - g.h / 2, 1.0);
    }
    pub fn picture(&self, s: &mut Surface, p: &Surface, r: Rect, radius: f32, back: u32) {
        let c = if (p.w, p.h) == (r.w, r.h) {
            p.clone()
        } else {
            p.covering(r.w, r.h)
        };
        s.draw(&c, c.bounds(), r.x, r.y, 1.0);
        if radius > 0.0 {
            corners(s, r, radius, solid(back));
        }
    }

    pub fn chips(&mut self, list: &[(String, bool, Msg)], w: i32) -> (Vec<Rect>, i32) {
        let (h, gap) = (self.px(40.0), self.px(8.0));
        let (mut x, mut y, mut out) = (0, 0, vec![]);
        for (name, on, _) in list {
            let cw = (self
                .text
                .line(name, 14.0 * self.f, Weight::Medium, w as f32)
                .width as i32
                + self.px(if *on { 50.0 } else { 32.0 }))
            .min(w);
            if x > 0 && x + cw > w {
                (x, y) = (0, y + h + gap);
            }
            out.push(Rect::new(x, y, cw, h));
            x += cw + gap;
        }
        (out, y + h)
    }

    pub fn field(&mut self, w: i32, text: &str, lines: u16) -> (Vec<(usize, usize)>, i32, i32) {
        let step = (24.0 * self.f) as i32;
        if lines <= 1 {
            return (
                vec![(0, text.len())],
                step,
                self.px(56.0).max(step + self.px(20.0)),
            );
        }
        let l = self
            .text
            .wrap(text, 17.0 * self.f, Weight::Regular, w as f32);
        let h = (l.len() as i32).max(lines as i32) * step + self.px(24.0);
        (l, step, h)
    }

    pub fn height(&mut self, it: &Item, w: i32) -> i32 {
        match it {
            Item::Head(_) => self.px(16.0) + (26.0 * self.f) as i32,
            Item::Text { text, size, .. } => {
                self.text
                    .wrap(text, size * self.f, Weight::Regular, w as f32)
                    .len() as i32
                    * (size * 1.4 * self.f) as i32
                    + self.px(12.0)
            }
            Item::Row(r) if r.tall && !r.sub.is_empty() => {
                let side = if r.glyph.is_empty() { 0.0 } else { 38.0 }
                    + if matches!(r.end, End::None) {
                        0.0
                    } else {
                        60.0
                    };
                let n = self
                    .text
                    .wrap(
                        &r.sub,
                        13.0 * self.f,
                        Weight::Regular,
                        (w - 2 * self.px(PAD) - self.px(side)) as f32,
                    )
                    .len() as i32;
                self.px(68.0).max((48.0 * self.f) as i32 + self.px(18.0))
                    + (n - 1) * (18.0 * self.f) as i32
            }
            Item::Row(r) => {
                let lines = if r.sub.is_empty() { 30.0 } else { 48.0 };
                self.px(if r.sub.is_empty() { 56.0 } else { 68.0 })
                    .max((lines * self.f) as i32 + self.px(18.0))
            }
            Item::Slide { title, .. } if title.is_empty() => self.px(72.0),
            Item::Slide { .. } => self.px(96.0).max((24.0 * self.f) as i32 + self.px(68.0)),
            Item::Chips { title, list } => {
                if title.is_empty() {
                    self.chips(list, w).1 + self.px(8.0)
                } else {
                    self.chips(list, w - 2 * self.px(PAD)).1
                        + self.px(28.0)
                        + (28.0 * self.f) as i32
                }
            }
            Item::Field { text, lines, .. } => {
                self.field(
                    w - if *lines > 1 { 0 } else { self.px(104.0) },
                    text,
                    *lines,
                )
                .2
            }
            Item::Cells {
                cols,
                high,
                gap,
                list,
            } => {
                let g = self.px(*gap);
                let cw = (w - (cols - 1) * g) / cols;
                let h = if *high == 0.0 { cw } else { self.px(*high) };
                let rows = (list.len() as i32 + cols - 1) / cols;
                (rows * (h + g) - g).max(0)
            }
            Item::Buttons(_) => self.px(56.0),
            Item::Meter(_) => self.px(20.0),
            Item::Bubble { text, .. } => {
                let max = w * 3 / 4 - self.px(32.0);
                self.text
                    .wrap(text, 15.0 * self.f, Weight::Regular, max as f32)
                    .len() as i32
                    * (21.0 * self.f) as i32
                    + (18.0 * self.f) as i32
                    + self.px(26.0)
            }
            Item::Gap(h) => self.px(*h),
            Item::Art { big: false, .. } => self.px(64.0),
            Item::Art { big: true, .. } => self.px(220.0),
            Item::Hero { .. } => self.px(250.0),
            Item::Tiles(l) => (l.len() as i32 + 1) / 2 * self.px(124.0),
        }
    }

    /// `ends`: whether it is the first or last of rows that belong together.
    pub fn draw(
        &mut self,
        s: &mut Surface,
        it: &Item,
        r: Rect,
        ends: (bool, bool),
        hits: &mut Vec<Hit>,
        body: bool,
        paint: bool,
    ) {
        let t = self.t;
        let (big, small) = (self.px(20.0) as f32, self.px(4.0) as f32);
        let (a, b) = (
            if ends.0 { big } else { small },
            if ends.1 { big } else { small },
        );
        let pad = self.px(PAD);
        let mut hit = |r: Rect, what: What, radius: f32| {
            hits.push(Hit {
                r,
                what,
                body,
                radius,
            })
        };
        // A nothing to draw on, when only the places are wanted.
        let mut none = Surface::default();
        let s = if paint { s } else { &mut none };
        match it {
            Item::Gap(_) => {}
            Item::Tiles(list) => {
                let (gap, high) = (self.px(8.0), self.px(116.0));
                let w = (r.w - gap) / 2;
                for (i, tile) in list.iter().enumerate() {
                    let i = i as i32;
                    let c = Rect::new(r.x + i % 2 * (w + gap), r.y + i / 2 * (high + gap), w, high);
                    let pad = self.px(16.0);
                    s.round(c, self.px(24.0) as f32, solid(t.container_high));
                    let room = c.w - 2 * pad;
                    if let Some(v) = tile.meter {
                        let m = Rect::new(c.x + pad, c.y + pad + self.px(8.0), room, self.px(10.0));
                        s.round(m, m.h as f32 / 2.0, solid(t.container_highest));
                        let f = ((m.w as f32 * v.clamp(0.0, 1.0)) as i32).max(m.h);
                        s.round(
                            Rect::new(m.x, m.y, f, m.h),
                            m.h as f32 / 2.0,
                            solid(t.primary),
                        );
                    } else {
                        self.glyph(
                            s,
                            tile.glyph,
                            28.0,
                            c.x + pad + self.px(14.0),
                            c.y + pad + self.px(14.0),
                            t.text,
                        );
                    }
                    self.say(
                        s,
                        c.x + pad,
                        c.y + self.px(74.0),
                        room,
                        15.0,
                        &tile.title,
                        t.text_dim,
                        Weight::Regular,
                        false,
                    );
                    self.say(
                        s,
                        c.x + pad,
                        c.y + self.px(100.0),
                        room,
                        19.0,
                        &tile.value,
                        t.text,
                        Weight::Regular,
                        false,
                    );
                }
            }
            Item::Hero { top, name, sub } => {
                // The wallpaper's shapes in a rounded card, as OnePlus and Xiaomi start About.
                let mut c = Surface::new(r.w, r.h);
                c.clear(c.bounds(), solid(t.primary_container));
                let w = r.w as f32;
                for (size, x, y, lobes, depth, turn, rgb) in [
                    (1.1, -0.25, 0.15, 9.0, 0.06, 8.0, t.tertiary_container),
                    (0.8, 0.55, -0.35, 6.0, 0.1, 20.0, t.secondary_container),
                    (0.5, 0.62, 0.55, 12.0, 0.05, 0.0, t.primary),
                ] {
                    let i = icons::turned_cookie((w * size) as i32, lobes, depth, turn, rgb);
                    c.draw(
                        &i,
                        i.bounds(),
                        (w * x) as i32,
                        (r.h as f32 * y) as i32,
                        0.85,
                    );
                }
                let ink = t.on_primary_container;
                let mid = r.h / 2;
                self.say(
                    &mut c,
                    0,
                    mid - self.px(48.0),
                    r.w,
                    18.0,
                    top,
                    ink,
                    Weight::Medium,
                    true,
                );
                self.say(
                    &mut c,
                    0,
                    mid + self.px(14.0),
                    r.w,
                    44.0,
                    name,
                    ink,
                    Weight::Medium,
                    true,
                );
                self.say(
                    &mut c,
                    0,
                    mid + self.px(52.0),
                    r.w,
                    18.0,
                    sub,
                    ink,
                    Weight::Regular,
                    true,
                );
                c.cut_corners(c.bounds(), self.px(28.0) as f32);
                s.draw(&c, c.bounds(), r.x, r.y, 1.0);
            }
            Item::Art { glyph, big } => {
                let size = r.h;
                let (back, ink) = (t.primary_container, t.on_primary_container);
                let (bx, by) = if *big {
                    (r.x + r.w / 2, r.y + size / 2)
                } else {
                    (r.x + size / 2, r.y + size / 2)
                };
                if *big {
                    let small = size / 2;
                    let c = icons::turned_cookie(small, 6.0, 0.1, 0.0, t.tertiary_container);
                    s.draw(
                        &c,
                        c.bounds(),
                        bx - size / 2 + size * 62 / 100,
                        r.y - size / 50,
                        1.0,
                    );
                }
                let d = if *big { size * 9 / 10 } else { size };
                let c = icons::turned_cookie(d, if *big { 12.0 } else { 9.0 }, 0.05, 0.0, back);
                s.draw(&c, c.bounds(), bx - d / 2, by - d / 2, 1.0);
                if *glyph == "logo" {
                    let form = if r.w > self.px(560.0) {
                        "tablet"
                    } else {
                        "phone"
                    };
                    if let Some(logo) = self.logo {
                        let l = logo(form, d * 66 / 100);
                        s.draw(&l, l.bounds(), bx - l.w / 2, by - l.h / 2, 1.0);
                    }
                } else {
                    let g = icons::glyph(glyph, if *big { d / 2 } else { self.px(32.0) }, ink);
                    s.draw(&g, g.bounds(), bx - g.w / 2, by - g.h / 2, 1.0);
                }
            }
            Item::Head(h) => {
                self.say(
                    s,
                    r.x + self.px(4.0),
                    r.y + r.h - self.px(10.0),
                    r.w,
                    14.0,
                    h,
                    t.primary,
                    Weight::Medium,
                    false,
                );
            }
            Item::Text {
                text,
                size,
                dim,
                middle,
            } => {
                if !paint {
                    return;
                }
                let step = (size * 1.4 * self.f) as i32;
                let ink = if *dim { t.text_dim } else { t.text };
                for (i, (a, b)) in self
                    .text
                    .wrap(text, size * self.f, Weight::Regular, r.w as f32)
                    .into_iter()
                    .enumerate()
                {
                    self.say(
                        s,
                        r.x,
                        r.y + self.px(4.0) + step * i as i32 + (size * self.f) as i32,
                        r.w,
                        *size,
                        text[a..b].trim_end(),
                        ink,
                        Weight::Regular,
                        *middle,
                    );
                }
            }
            Item::Row(row) => {
                let Row {
                    glyph,
                    pic,
                    title,
                    sub,
                    end,
                    msg,
                    on,
                    ..
                } = row;
                let mid = r.y + r.h / 2;
                let mut right = r.x + r.w - pad;
                if paint {
                    s.round_corners(
                        r,
                        [a, a, b, b],
                        solid(if *on {
                            t.secondary_container
                        } else {
                            t.container
                        }),
                    );
                }
                if let Some(m) = msg {
                    hit(r, What::Tap(*m), small);
                }
                match end {
                    End::None => {}
                    End::More => {
                        if paint {
                            self.glyph(
                                s,
                                "chevron_right",
                                20.0,
                                right - self.px(8.0),
                                mid,
                                t.text_dim,
                            );
                        }
                        right -= self.px(28.0);
                    }
                    End::Check(on) => {
                        if paint && *on {
                            self.glyph(s, "check", 22.0, right - self.px(10.0), mid, t.primary);
                        }
                        right -= self.px(32.0);
                    }
                    End::Switch(on) => {
                        let tr = Rect::new(
                            right - self.px(48.0),
                            mid - self.px(14.0),
                            self.px(48.0),
                            self.px(28.0),
                        );
                        if paint {
                            s.round(
                                tr,
                                tr.h as f32 / 2.0,
                                solid(if *on { t.primary } else { t.container_highest }),
                            );
                            let d = self.px(if *on { 20.0 } else { 14.0 });
                            let cx = if *on {
                                tr.x + tr.w - self.px(14.0)
                            } else {
                                tr.x + self.px(14.0)
                            };
                            s.round(
                                Rect::new(cx - d / 2, mid - d / 2, d, d),
                                d as f32 / 2.0,
                                solid(if *on { t.on_primary } else { t.text_dim }),
                            );
                        }
                        right -= self.px(60.0);
                    }
                    End::Text(v) => {
                        let l = self
                            .text
                            .line(v, 14.0 * self.f, Weight::Regular, r.w as f32 / 2.0);
                        right -= l.width.ceil() as i32;
                        self.text.draw(
                            s,
                            &l,
                            right as f32,
                            mid as f32 + 5.0 * self.f,
                            solid(t.text_dim),
                        );
                        right -= self.px(12.0);
                    }
                    End::Buttons(list) => {
                        let d = self.px(48.0);
                        right += self.px(10.0);
                        for (g, m) in list.iter().rev() {
                            right -= d;
                            if paint {
                                self.glyph(s, g, 22.0, right + d / 2, mid, t.text_dim);
                            }
                            hit(
                                Rect::new(right, mid - d / 2, d, d),
                                What::Tap(*m),
                                d as f32 / 2.0,
                            );
                        }
                    }
                }
                let mut x = r.x + pad;
                if let Some(p) = pic {
                    let d = self.px(44.0);
                    if paint {
                        self.picture(
                            s,
                            &p.0,
                            Rect::new(r.x + self.px(12.0), mid - d / 2, d, d),
                            self.px(8.0) as f32,
                            if *on {
                                t.secondary_container
                            } else {
                                t.container
                            },
                        );
                    }
                    x = r.x + self.px(70.0);
                } else if !glyph.is_empty() {
                    if paint {
                        self.glyph(s, glyph, 22.0, x + self.px(11.0), mid, t.primary);
                    }
                    x += self.px(38.0);
                }
                if paint {
                    let step = (18.0 * self.f) as i32;
                    let lines = if row.tall && !sub.is_empty() {
                        self.text
                            .wrap(sub, 13.0 * self.f, Weight::Regular, (right - x) as f32)
                    } else {
                        vec![(0, sub.len())]
                    };
                    let mid = mid - (lines.len() as i32 - 1) * step / 2;
                    let up = if sub.is_empty() {
                        5.5 * self.f
                    } else {
                        -3.0 * self.f
                    } as i32;
                    self.say(
                        s,
                        x,
                        mid + up,
                        right - x,
                        16.0,
                        title,
                        t.text,
                        Weight::Medium,
                        false,
                    );
                    for (i, (a, b)) in lines.into_iter().enumerate().filter(|_| !sub.is_empty()) {
                        self.say(
                            s,
                            x,
                            mid + (17.0 * self.f) as i32 + i as i32 * step,
                            right - x,
                            13.0,
                            sub[a..b].trim_end(),
                            t.text_dim,
                            Weight::Regular,
                            false,
                        );
                    }
                }
            }
            Item::Slide {
                glyph,
                title,
                shown,
                value,
                msg,
            } => {
                let bar = Rect::new(
                    r.x + pad,
                    r.y + r.h - self.px(58.0),
                    r.w - 2 * pad,
                    self.px(44.0),
                );
                if paint {
                    s.round_corners(r, [a, a, b, b], solid(t.container));
                    let l =
                        self.text
                            .line(shown, 14.0 * self.f, Weight::Regular, bar.w as f32 / 2.0);
                    let base = r.y + self.px(10.0) + (16.0 * self.f) as i32;
                    self.text.draw(
                        s,
                        &l,
                        (bar.x + bar.w) as f32 - l.width,
                        base as f32,
                        solid(t.text_dim),
                    );
                    self.say(
                        s,
                        bar.x,
                        base,
                        bar.w - l.width as i32 - self.px(8.0),
                        16.0,
                        title,
                        t.text,
                        Weight::Medium,
                        false,
                    );
                    slider(s, bar, *value, glyph, t, t.container_highest, self.k);
                }
                hit(bar, What::Slide(*msg), 0.0);
            }
            Item::Chips { title, list } => {
                // Without a title they are tabs and need no card.
                let pad = if title.is_empty() { 0 } else { pad };
                let mut y = r.y;
                if !title.is_empty() {
                    if paint {
                        s.round_corners(r, [a, a, b, b], solid(t.container));
                    }
                    y += self.px(14.0);
                    self.say(
                        s,
                        r.x + pad,
                        y + (15.0 * self.f) as i32,
                        r.w - 2 * pad,
                        16.0,
                        title,
                        t.text,
                        Weight::Medium,
                        false,
                    );
                    y += (28.0 * self.f) as i32;
                }
                let (places, _) = self.chips(list, r.w - 2 * pad);
                for ((name, on, m), c) in list.iter().zip(places) {
                    let c = Rect::new(r.x + pad + c.x, y + c.y, c.w, c.h);
                    if paint {
                        let (back, ink) = if *on {
                            (t.primary_container, t.on_primary_container)
                        } else {
                            (t.container_highest, t.text)
                        };
                        s.round(c, self.px(12.0) as f32, solid(back));
                        let mut x = c.x;
                        if *on {
                            self.glyph(s, "check", 18.0, c.x + self.px(19.0), c.y + c.h / 2, ink);
                            x += self.px(18.0);
                        }
                        self.say(
                            s,
                            x,
                            c.y + c.h / 2 + (5.0 * self.f) as i32,
                            c.x + c.w - x,
                            14.0,
                            name,
                            ink,
                            Weight::Medium,
                            true,
                        );
                    }
                    hit(c, What::Tap(*m), self.px(12.0) as f32);
                }
            }
            Item::Field {
                id,
                hint,
                text,
                secret,
                lines,
                ..
            } => {
                hit(
                    r,
                    What::Field(*id),
                    if *lines > 1 { -1.0 } else { r.h as f32 / 2.0 },
                );
                if !paint {
                    return;
                }
                let one = *lines <= 1;
                if one {
                    s.round(r, r.h as f32 / 2.0, solid(t.container_highest));
                }
                let shown = if *secret {
                    "•".repeat(text.chars().count())
                } else {
                    text.clone()
                };
                let (inset, top) = if one {
                    (self.px(22.0), 0)
                } else {
                    (0, self.px(8.0))
                };
                let (rows, step, _) = self.field(r.w - 2 * inset, &shown, *lines);
                let cursor = if *secret {
                    text.get(..self.cursor)
                        .map_or(0, |a| a.chars().count() * "•".len())
                } else {
                    self.cursor
                };
                let lit = self.focus == Some(*id);
                if text.is_empty() {
                    let base = if one {
                        r.y + r.h / 2 + (6.0 * self.f) as i32
                    } else {
                        r.y + top + (17.0 * self.f) as i32
                    };
                    self.say(
                        s,
                        r.x + inset,
                        base,
                        r.w - 2 * inset,
                        if one { 16.0 } else { 17.0 },
                        hint,
                        t.text_dim,
                        Weight::Regular,
                        false,
                    );
                }
                for (i, (a, b)) in rows.iter().enumerate() {
                    let base = if one {
                        r.y + r.h / 2 + (6.0 * self.f) as i32
                    } else {
                        r.y + top + i as i32 * step + (17.0 * self.f) as i32
                    };
                    let size = if one { 16.0 } else { 17.0 };
                    let mut part = &shown[*a..*b];
                    let mut from = *a;
                    // Only the end of a long line fits: show where the cursor is.
                    while one
                        && self
                            .text
                            .line(part, size * self.f, Weight::Regular, f32::MAX)
                            .width
                            > (r.w - 2 * inset) as f32
                        && from < cursor
                    {
                        let n = part.chars().next().map_or(0, char::len_utf8);
                        (part, from) = (&part[n..], from + n);
                    }
                    self.say(
                        s,
                        r.x + inset,
                        base,
                        r.w - 2 * inset,
                        size,
                        part,
                        t.text,
                        Weight::Regular,
                        false,
                    );
                    let last = i + 1 == rows.len();
                    if lit
                        && cursor >= from
                        && (cursor < *b || cursor == *b && (last || rows[i + 1].0 > *b))
                    {
                        let x = r.x
                            + inset
                            + self
                                .text
                                .line(
                                    &shown[from..cursor],
                                    size * self.f,
                                    Weight::Regular,
                                    f32::MAX,
                                )
                                .width as i32;
                        s.fill(
                            Rect::new(
                                x,
                                base - (16.0 * self.f) as i32,
                                self.px(2.0).max(2),
                                (21.0 * self.f) as i32,
                            ),
                            solid(t.primary),
                        );
                    }
                }
            }
            Item::Cells {
                cols,
                high,
                gap,
                list,
            } => {
                let g = self.px(*gap);
                let w = (r.w - (cols - 1) * g) / cols;
                let h = if *high == 0.0 { w } else { self.px(*high) };
                for (i, c) in list.iter().enumerate() {
                    let i = i as i32;
                    let c_at = Rect::new(r.x + i % cols * (w + g), r.y + i / cols * (h + g), w, h);
                    if paint {
                        self.cell(s, c, c_at);
                    }
                    if let Some(m) = c.msg {
                        hit(c_at, What::Tap(m), self.px(16.0).min(h / 2) as f32);
                    }
                }
            }
            Item::Buttons(list) => {
                let (h, gap) = (self.px(48.0), self.px(8.0));
                let mut x = r.x + r.w;
                for (name, look, m) in list.iter().rev() {
                    let w = self
                        .text
                        .line(name, 15.0 * self.f, Weight::Medium, r.w as f32)
                        .width as i32
                        + self.px(44.0);
                    x -= w;
                    let b = Rect::new(x, r.y + self.px(4.0), w, h);
                    if paint {
                        self.button(s, name, *look, b);
                    }
                    hit(b, What::Tap(*m), h as f32 / 2.0);
                    x -= gap;
                }
            }
            Item::Meter(v) => {
                let h = self.px(6.0);
                let m = Rect::new(r.x, r.y + (r.h - h) / 2, r.w, h);
                s.round(m, h as f32 / 2.0, solid(t.container_highest));
                s.round(
                    Rect::new(
                        m.x,
                        m.y,
                        ((m.w as f32 * v.clamp(0.0, 1.0)) as i32).max(h),
                        h,
                    ),
                    h as f32 / 2.0,
                    solid(t.primary),
                );
            }
            Item::Bubble { text, mine, foot } => {
                if !paint {
                    return;
                }
                let max = r.w * 3 / 4 - self.px(32.0);
                let rows = self
                    .text
                    .wrap(text, 15.0 * self.f, Weight::Regular, max as f32);
                let widest = rows
                    .iter()
                    .map(|(a, b)| {
                        self.text
                            .line(&text[*a..*b], 15.0 * self.f, Weight::Regular, f32::MAX)
                            .width as i32
                    })
                    .max()
                    .unwrap_or(0);
                let step = (21.0 * self.f) as i32;
                let w = widest.max(self.px(24.0)) + self.px(32.0);
                let b = Rect::new(
                    if *mine { r.x + r.w - w } else { r.x },
                    r.y,
                    w,
                    rows.len() as i32 * step + self.px(20.0),
                );
                let (back, ink) = if *mine {
                    (t.primary_container, t.on_primary_container)
                } else {
                    (t.container_high, t.text)
                };
                let (o, i) = (self.px(20.0) as f32, self.px(5.0) as f32);
                s.round_corners(
                    b,
                    [o, o, if *mine { i } else { o }, if *mine { o } else { i }],
                    solid(back),
                );
                for (n, (a, z)) in rows.iter().enumerate() {
                    self.say(
                        s,
                        b.x + self.px(16.0),
                        b.y + self.px(10.0) + n as i32 * step + (15.5 * self.f) as i32,
                        b.w,
                        15.0,
                        text[*a..*z].trim_end(),
                        ink,
                        Weight::Regular,
                        false,
                    );
                }
                let l = self
                    .text
                    .line(foot, 12.0 * self.f, Weight::Regular, r.w as f32);
                let x = if *mine {
                    (r.x + r.w) as f32 - l.width - 8.0 * self.k
                } else {
                    r.x as f32 + 8.0 * self.k
                };
                self.text.draw(
                    s,
                    &l,
                    x,
                    (b.y + b.h) as f32 + 14.0 * self.f,
                    solid(t.text_dim),
                );
            }
        }
    }

    pub fn button(&mut self, s: &mut Surface, name: &str, look: Look, b: Rect) {
        let (back, ink) = self.looks(look, false);
        if let Some(c) = back {
            s.round(b, b.h as f32 / 2.0, solid(c));
        }
        self.say(
            s,
            b.x,
            b.y + b.h / 2 + (5.3 * self.f) as i32,
            b.w,
            15.0,
            name,
            ink,
            Weight::Medium,
            true,
        );
    }

    pub fn cell(&mut self, s: &mut Surface, c: &Cell, r: Rect) {
        let t = self.t;
        let (back, ink) = self.looks(c.look, c.on && c.pic.is_none());
        let radius = (self.px(18.0) as f32).min(r.h as f32 / 2.0);
        let seen = !c.glyph.is_empty() || c.pic.is_some();
        if let Some(p) = &c.pic {
            let foot = if c.label.is_empty() {
                0
            } else {
                self.px(6.0) + (20.0 * self.f) as i32
            };
            let m = if c.on { self.px(8.0) } else { 0 };
            self.picture(
                s,
                &p.0,
                Rect::new(r.x + m, r.y + m, r.w - 2 * m, r.h - foot - 2 * m),
                if foot > 0 || m > 0 {
                    self.px(12.0) as f32
                } else {
                    self.px(4.0) as f32
                },
                t.surface,
            );
            if foot > 0 {
                self.say(
                    s,
                    r.x,
                    r.y + r.h - self.px(6.0),
                    r.w,
                    13.0,
                    &c.label,
                    t.text,
                    Weight::Regular,
                    true,
                );
            }
            if c.on {
                let d = self.px(26.0);
                s.round(
                    Rect::new(r.x + self.px(4.0), r.y + self.px(4.0), d, d),
                    d as f32 / 2.0,
                    solid(t.primary),
                );
                self.glyph(
                    s,
                    "check",
                    18.0,
                    r.x + self.px(4.0) + d / 2,
                    r.y + self.px(4.0) + d / 2,
                    t.on_primary,
                );
            }
            return;
        }
        if seen && !c.label.is_empty() {
            // A file: its kind on a plate and its name below.
            let foot = self.px(6.0) + (20.0 * self.f) as i32;
            let p = Rect::new(r.x, r.y, r.w, r.h - foot);
            s.round(
                p,
                self.px(12.0) as f32,
                solid(if c.on {
                    t.secondary_container
                } else {
                    t.container
                }),
            );
            self.glyph(
                s,
                if c.on { "check" } else { c.glyph },
                34.0,
                p.x + p.w / 2,
                p.y + p.h / 2,
                t.primary,
            );
            self.say(
                s,
                r.x,
                r.y + r.h - self.px(6.0),
                r.w,
                13.0,
                &c.label,
                t.text,
                Weight::Regular,
                true,
            );
            return;
        }
        // Single characters and days sit on a circle or pill, longer texts on a card.
        let card = c.text.is_empty() && !seen;
        let p = if card || r.w < r.h || r.h >= self.px(56.0) && !c.text.is_empty() || seen {
            r
        } else {
            let d = r.h.min(r.w);
            Rect::new(r.x + (r.w - d) / 2, r.y, d, d)
        };
        if let Some(b) = back {
            s.round(
                p,
                if card {
                    radius
                } else {
                    p.h.min(p.w) as f32 / 2.0
                },
                solid(b),
            );
        }
        if seen {
            return self.glyph(s, c.glyph, 26.0, r.x + r.w / 2, r.y + r.h / 2, ink);
        }
        if card {
            let (m, step) = (self.px(14.0), (20.0 * self.f) as i32);
            let most = ((r.h - 2 * m) / step).max(1) as usize;
            for (i, (a, b)) in self
                .text
                .wrap(
                    &c.label,
                    14.5 * self.f,
                    Weight::Regular,
                    (r.w - 2 * m) as f32,
                )
                .into_iter()
                .take(most)
                .enumerate()
            {
                self.say(
                    s,
                    r.x + m,
                    r.y + m + i as i32 * step + (14.0 * self.f) as i32,
                    r.w - 2 * m,
                    14.5,
                    c.label[a..b].trim_end(),
                    ink,
                    Weight::Regular,
                    false,
                );
            }
            return;
        }
        let size = if r.h >= self.px(56.0) { 24.0 } else { 15.0 };
        let up = if c.label.is_empty() {
            size * 0.36
        } else {
            size * 0.1
        };
        self.say(
            s,
            r.x,
            r.y + r.h / 2 + (up * self.f) as i32,
            r.w,
            size,
            &c.text,
            ink,
            if c.look == Look::Faint {
                Weight::Regular
            } else {
                Weight::Medium
            },
            true,
        );
        if !c.label.is_empty() {
            self.say(
                s,
                r.x,
                r.y + r.h / 2 + (size * 0.1 + 15.0) as i32 * self.f as i32,
                r.w,
                11.0,
                &c.label,
                if c.on { t.on_primary } else { t.text_dim },
                Weight::Regular,
                true,
            );
        }
        let (d, n) = (self.px(4.0), c.dots.min(3) as i32);
        for i in 0..n {
            let x = r.x + (r.w - n * d - (n - 1) * d / 2) / 2 + i * d * 3 / 2;
            s.round(
                Rect::new(x, p.y + p.h - d * 2, d, d),
                d as f32 / 2.0,
                solid(if c.on { t.on_primary } else { t.primary }),
            );
        }
    }
}

/// Puts the background back over the corners of something square.
pub fn corners(s: &mut Surface, r: Rect, radius: f32, back: u32) {
    let n = radius.ceil() as i32;
    for y in 0..n {
        for x in 0..n {
            let d = (radius - x as f32 - 0.5).hypot(radius - y as f32 - 0.5) - radius + 0.5;
            if d <= 0.0 {
                continue;
            }
            let c = color(back & 0xff_ffff, d.min(1.0));
            for (px, py) in [
                (r.x + x, r.y + y),
                (r.x + r.w - 1 - x, r.y + y),
                (r.x + x, r.y + r.h - 1 - y),
                (r.x + r.w - 1 - x, r.y + r.h - 1 - y),
            ] {
                s.fill(Rect::new(px, py, 1, 1), c);
            }
        }
    }
}

/// Rows, sliders and chips next to each other look like one card.
pub fn joins(i: &Item) -> bool {
    matches!(i, Item::Row(_) | Item::Slide { .. })
        || matches!(i, Item::Chips { title, .. } if !title.is_empty())
}

pub fn ends_of(body: &[Item], i: usize) -> (bool, bool) {
    (
        i == 0 || body.get(i - 1).is_none_or(|b| !joins(b)),
        body.get(i + 1).is_none_or(|n| !joins(n)),
    )
}

pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |o, s| {
        let (x, y) = ((a >> s & 255) as f32, (b >> s & 255) as f32);
        o | ((x + (y - x) * t) as u32) << s
    })
}

/// A rounded bar, filled as far as `v`, with a glyph at its start.
pub fn slider(s: &mut Surface, r: Rect, v: f32, glyph: &str, t: &Theme, plain: u32, k: f32) {
    s.round(r, r.h as f32 / 2.0, 0xff00_0000 | plain);
    let w = r.h + ((r.w - r.h) as f32 * v.clamp(0.0, 1.0)) as i32;
    s.round(
        Rect::new(r.x, r.y, w, r.h),
        r.h as f32 / 2.0,
        0xff00_0000 | t.primary,
    );
    if !glyph.is_empty() {
        let g = icons::glyph(glyph, (22.0 * k) as i32, t.on_primary);
        s.draw(
            &g,
            g.bounds(),
            r.x + (r.h - g.w) / 2,
            r.y + (r.h - g.h) / 2,
            1.0,
        );
    }
}
