// SPDX-License-Identifier: AGPL-3.0-or-later
//! How things move. Everything works with the real time between frames, so a late frame doesn't slow it down.

/// How long movements take, in percent of the usual time.
static SLOWER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
pub fn set_scale(s: f32) {
    SLOWER.store(
        (s.clamp(0.0, 3.0) * 100.0) as u32,
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub fn scale() -> f32 {
    SLOWER.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0
}

/// A spring. Made with `new`, it stops without swinging past its target; `bouncy` lets it, as Material 3
/// Expressive does.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub to: f32,
    speed: f32,
    near: f32,
    /// The damping ratio: 1 doesn't swing past, less does.
    damping: f32,
}

impl Spring {
    /// `near` is how close to the target counts as there.
    pub const fn new(x: f32, speed: f32, near: f32) -> Self {
        Self {
            x,
            v: 0.0,
            to: x,
            speed,
            near,
            damping: 1.0,
        }
    }
    /// Swings past its target and back. Material 3 Expressive uses 0.6 to 0.8.
    pub const fn bouncy(mut self, damping: f32) -> Self {
        self.damping = damping;
        self
    }
    pub fn jump(&mut self, x: f32) {
        (self.x, self.to, self.v) = (x, x, 0.0);
    }
    pub fn go(&mut self, to: f32, v: f32) {
        (self.to, self.v) = (to, v);
    }
    pub fn moving(&self) -> bool {
        self.x != self.to
    }
    pub fn step(&mut self, dt: f32) {
        if !self.moving() {
            return;
        }
        let slower = SLOWER.load(std::sync::atomic::Ordering::Relaxed);
        if slower == 0 {
            return self.jump(self.to);
        }
        let dt = dt * 100.0 / slower as f32;
        let (a, w) = (self.x - self.to, self.speed);
        if self.damping < 1.0 {
            let z = self.damping;
            let wd = w * (1.0 - z * z).sqrt();
            let b = (self.v + z * w * a) / wd;
            let (e, c, s) = ((-z * w * dt).exp(), (wd * dt).cos(), (wd * dt).sin());
            self.x = self.to + e * (a * c + b * s);
            self.v = e * (-z * w * (a * c + b * s) + wd * (b * c - a * s));
        } else {
            let b = self.v + w * a;
            let e = (-w * dt).exp();
            self.x = self.to + (a + b * dt) * e;
            self.v = (b - w * (a + b * dt)) * e;
        }
        if (self.x - self.to).abs() < self.near && self.v.abs() < self.near * 20.0 {
            self.jump(self.to);
        }
    }
}

/// A list that keeps rolling after the finger leaves it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Roll {
    pub x: f32,
    pub v: f32,
    pub max: f32,
    /// Goes here instead of rolling freely.
    pub to: Option<f32>,
}

impl Roll {
    pub fn moving(&self) -> bool {
        self.v != 0.0 || self.to.is_some() || self.x < 0.0 || self.x > self.max
    }
    /// Follows the finger, with resistance past the ends.
    pub fn drag(&mut self, by: f32) {
        let out = (by < 0.0 && self.x < 0.0) || (by > 0.0 && self.x > self.max);
        self.x += if out { by * 0.3 } else { by };
        (self.v, self.to) = (0.0, None);
    }
    pub fn step(&mut self, dt: f32) {
        let edge = if self.x < 0.0 {
            Some(0.0)
        } else if self.x > self.max {
            Some(self.max)
        } else {
            None
        };
        if let Some(to) = edge.or(self.to) {
            let mut s = Spring {
                x: self.x,
                v: self.v,
                to,
                speed: 16.0,
                near: 0.5,
                damping: 1.0,
            };
            s.step(dt);
            (self.x, self.v) = (s.x, s.v);
            if !s.moving() {
                self.to = None;
            }
            return;
        }
        let keep = (-2.0 * dt).exp();
        self.x += self.v * (1.0 - keep) / 2.0;
        self.v *= keep;
        if self.v.abs() < 20.0 {
            self.v = 0.0;
        }
    }
}

/// How fast the finger was going, from the last tenth of a second.
#[derive(Default)]
pub struct Speed(Vec<(f64, f32, f32)>);

impl Speed {
    pub fn start(&mut self, t: f64, x: f32, y: f32) {
        self.0.clear();
        self.0.push((t, x, y));
    }
    pub fn add(&mut self, t: f64, x: f32, y: f32) {
        self.0.retain(|p| t - p.0 < 0.1);
        self.0.push((t, x, y));
    }
    pub fn get(&self, now: f64) -> (f32, f32) {
        let (Some(a), Some(b)) = (self.0.first(), self.0.last()) else {
            return (0.0, 0.0);
        };
        let dt = (b.0 - a.0) as f32;
        // A finger that rested before leaving was not flinging.
        if dt < 0.008 || now - b.0 > 0.08 {
            (0.0, 0.0)
        } else {
            ((b.1 - a.1) / dt, (b.2 - a.2) / dt)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_arrives_at_any_frame_rate() {
        for dt in [0.004, 0.016, 0.05, 0.2] {
            let mut s = Spring::new(0.0, 14.0, 0.5);
            s.go(800.0, 1200.0);
            let mut t = 0.0;
            while s.moving() && t < 3.0 {
                s.step(dt);
                t += dt;
                assert!(s.x.is_finite() && s.x < 900.0);
            }
            assert_eq!(s.x, 800.0);
            assert!(t < 1.2, "{t}");
        }
    }

    #[test]
    fn rolling_stops_inside() {
        let mut r = Roll {
            v: 9000.0,
            max: 500.0,
            ..Default::default()
        };
        for _ in 0..300 {
            r.step(0.016);
        }
        assert_eq!((r.x, r.moving()), (500.0, false));
        r.drag(100.0);
        r.drag(100.0);
        assert!(r.x < 700.0);
    }

    #[test]
    fn resting_finger_has_no_speed() {
        let mut s = Speed::default();
        s.start(0.0, 0.0, 0.0);
        s.add(0.05, 50.0, 0.0);
        assert_eq!(s.get(0.05).0, 1000.0);
        assert_eq!(s.get(0.3).0, 0.0);
    }
}
