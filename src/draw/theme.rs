// SPDX-License-Identifier: AGPL-3.0-or-later
//! Material 3 colours from one seed: a port of `pshellmaterial/theming`.

type V = [f64; 3];
const RGB2XYZ: [V; 3] = [
    [0.41233895, 0.35762064, 0.18051042],
    [0.2126, 0.7152, 0.0722],
    [0.01932141, 0.11916382, 0.95034478],
];
const XYZ2CAM: [V; 3] = [
    [0.401288, 0.650173, -0.051461],
    [-0.250268, 1.204414, 0.045854],
    [-0.002079, 0.048952, 0.953127],
];

fn inv(m: [V; 3]) -> [V; 3] {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    [
        [
            (e * i - f * h) / det,
            (c * h - b * i) / det,
            (b * f - c * e) / det,
        ],
        [
            (f * g - d * i) / det,
            (a * i - c * g) / det,
            (c * d - a * f) / det,
        ],
        [
            (d * h - e * g) / det,
            (b * g - a * h) / det,
            (a * e - b * d) / det,
        ],
    ]
}
fn mul(m: &[V; 3], v: V) -> V {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}
fn y_from_tone(t: f64) -> f64 {
    let f = (t + 16.0) / 116.0;
    100.0
        * if f * f * f > 216.0 / 24389.0 {
            f * f * f
        } else {
            (116.0 * f - 16.0) / (24389.0 / 27.0)
        }
}
fn tone_from_y(y: f64) -> f64 {
    let y = y / 100.0;
    116.0
        * if y > 216.0 / 24389.0 {
            y.cbrt()
        } else {
            (24389.0 / 27.0 * y + 16.0) / 116.0
        }
        - 16.0
}
fn to_linear(c: f64) -> f64 {
    let c = c / 255.0;
    100.0
        * if c <= 0.040449936 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
}
fn to_srgb(c: f64) -> u32 {
    let c = (c / 100.0).clamp(0.0, 1.0);
    (255.0
        * if c <= 0.0031308 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        })
    .round() as u32
}

/// The viewing conditions every colour is seen in.
struct Cam {
    cam2xyz: [V; 3],
    xyz2rgb: [V; 3],
    fl: f64,
    z: f64,
    nbb: f64,
    d: V,
    cf: f64,
    aw: f64,
}
const C: f64 = 0.69;

impl Cam {
    fn new() -> Self {
        let la = 200.0 / std::f64::consts::PI * y_from_tone(50.0) / 100.0;
        let k = 1.0 / (5.0 * la + 1.0);
        let fl = k.powi(4) * la + 0.1 * (1.0 - k.powi(4)).powi(2) * (5.0 * la).cbrt();
        let n = y_from_tone(50.0) / 100.0;
        let d = (1.0 - (1.0 / 3.6) * ((-la - 42.0) / 92.0).exp()).clamp(0.0, 1.0);
        let white = mul(&XYZ2CAM, [95.047, 100.0, 108.883]);
        let mut c = Cam {
            cam2xyz: inv(XYZ2CAM),
            xyz2rgb: inv(RGB2XYZ),
            fl,
            z: 1.48 + n.sqrt(),
            nbb: 0.725 / n.powf(0.2),
            d: white.map(|w| d * (100.0 / w) + 1.0 - d),
            cf: (1.64 - 0.29f64.powf(n)).powf(0.73),
            aw: 0.0,
        };
        let w = [0, 1, 2].map(|i| c.adapt(c.d[i] * white[i]));
        c.aw = (2.0 * w[0] + w[1] + 0.05 * w[2]) * c.nbb;
        c
    }
    fn adapt(&self, x: f64) -> f64 {
        let f = (self.fl * x.abs() / 100.0).powf(0.42);
        (400.0 * f / (f + 27.13)).copysign(x)
    }
    fn unadapt(&self, x: f64) -> f64 {
        let base = (27.13 * x.abs() / (400.0 - x.abs())).max(0.0);
        (100.0 / self.fl * base.powf(1.0 / 0.42)).copysign(x)
    }
    fn p1(&self, hue: f64) -> f64 {
        let hp = if hue < 20.14 { hue + 360.0 } else { hue };
        50000.0 / 13.0 * 0.25 * ((hp.to_radians() + 2.0).cos() + 3.8) * self.nbb
    }
    /// Hue, chroma and tone.
    fn hct(&self, rgb: u32) -> V {
        let xyz = mul(
            &RGB2XYZ,
            [16, 8, 0].map(|s| to_linear(((rgb >> s) & 255) as f64)),
        );
        let v = mul(&XYZ2CAM, xyz);
        let [r, g, b] = [0, 1, 2].map(|i| self.adapt(self.d[i] * v[i]));
        let (ca, cb) = ((11.0 * r - 12.0 * g + b) / 11.0, (r + g - 2.0 * b) / 9.0);
        let (u, p2) = (
            (20.0 * r + 20.0 * g + 21.0 * b) / 20.0,
            (40.0 * r + 20.0 * g + b) / 20.0,
        );
        let hue = cb.atan2(ca).to_degrees().rem_euclid(360.0);
        let j = 100.0 * (p2 * self.nbb / self.aw).max(0.0).powf(C * self.z);
        let t = self.p1(hue) * ca.hypot(cb) / (u + 0.305);
        [
            hue,
            t.powf(0.9) * self.cf * (j / 100.0).sqrt(),
            tone_from_y(xyz[1]),
        ]
    }
    fn linear(&self, hue: f64, chroma: f64, j: f64) -> V {
        if j <= 0.0 {
            return [0.0; 3];
        }
        let t = (chroma / (j / 100.0).sqrt() / self.cf).powf(1.0 / 0.9);
        let p2 = self.aw * (j / 100.0).powf(1.0 / C / self.z) / self.nbb;
        let (hs, hc) = hue.to_radians().sin_cos();
        let gamma =
            23.0 * (p2 + 0.305) * t / (23.0 * self.p1(hue) + 11.0 * t * hc + 108.0 * t * hs);
        let (a, b) = (gamma * hc, gamma * hs);
        let cam = [
            460.0 * p2 + 451.0 * a + 288.0 * b,
            460.0 * p2 - 891.0 * a - 261.0 * b,
            460.0 * p2 - 220.0 * a - 6300.0 * b,
        ];
        let v = [0, 1, 2].map(|i| self.unadapt((cam[i] / 1403.0).clamp(-399.0, 399.0)) / self.d[i]);
        mul(&self.xyz2rgb, mul(&self.cam2xyz, v))
    }
    fn solve(&self, hue: f64, chroma: f64, y: f64) -> Option<V> {
        let (mut lo, mut hi, mut rgb) = (0.0, 100.0, [0.0; 3]);
        let lum = |c: &V| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        for _ in 0..26 {
            let mid = (lo + hi) / 2.0;
            rgb = self.linear(hue, chroma, mid);
            if lum(&rgb) < y { lo = mid } else { hi = mid }
        }
        (rgb.iter().all(|c| (-0.02..=100.02).contains(c)) && (lum(&rgb) - y).abs() < 0.1)
            .then_some(rgb)
    }
    fn rgb(&self, hue: f64, chroma: f64, tone: f64) -> u32 {
        if tone <= 0.0 || tone >= 100.0 {
            return if tone <= 0.0 { 0 } else { 0xffffff };
        }
        let y = y_from_tone(tone);
        let rgb = self.solve(hue, chroma, y).unwrap_or_else(|| {
            let (mut lo, mut hi, mut best) = (0.0, chroma, [y; 3]);
            for _ in 0..14 {
                let mid = (lo + hi) / 2.0;
                match self.solve(hue, mid, y) {
                    Some(v) => (lo, best) = (mid, v),
                    None => hi = mid,
                }
            }
            best
        });
        rgb.iter().fold(0, |o, c| o << 8 | to_srgb(*c))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub primary: u32,
    pub on_primary: u32,
    pub primary_container: u32,
    pub on_primary_container: u32,
    pub secondary_container: u32,
    pub on_secondary_container: u32,
    pub tertiary: u32,
    pub tertiary_container: u32,
    pub surface: u32,
    pub container: u32,
    pub container_high: u32,
    pub container_highest: u32,
    pub text: u32,
    pub text_dim: u32,
    pub outline: u32,
}

impl Theme {
    pub fn new(seed: u32, dark: bool, style: &str) -> Theme {
        let cam = Cam::new();
        let hue = cam.hct(seed)[0];
        // hue shift and chroma of: primary, secondary, neutral, neutral variant, tertiary
        let p: [(f64, f64); 5] = match style {
            "vibrant" => [
                (0.0, 200.0),
                (15.0, 24.0),
                (0.0, 10.0),
                (0.0, 12.0),
                (30.0, 32.0),
            ],
            "expressive" => [
                (240.0, 40.0),
                (0.0, 24.0),
                (15.0, 8.0),
                (15.0, 12.0),
                (0.0, 32.0),
            ],
            "neutral" => [(0.0, 12.0), (0.0, 8.0), (0.0, 2.0), (0.0, 2.0), (0.0, 16.0)],
            "mono" => [(0.0, 0.0); 5],
            _ => [
                (0.0, 36.0),
                (0.0, 16.0),
                (0.0, 6.0),
                (0.0, 8.0),
                (60.0, 24.0),
            ],
        };
        let c = |i: usize, light: f64, night: f64| {
            cam.rgb(
                (hue + p[i].0) % 360.0,
                p[i].1,
                if dark { night } else { light },
            )
        };
        Theme {
            dark,
            primary: c(0, 40.0, 80.0),
            on_primary: c(0, 100.0, 20.0),
            primary_container: c(0, 90.0, 30.0),
            on_primary_container: c(0, 30.0, 90.0),
            secondary_container: c(1, 90.0, 30.0),
            on_secondary_container: c(1, 30.0, 90.0),
            tertiary: c(4, 40.0, 80.0),
            tertiary_container: c(4, 90.0, 30.0),
            surface: c(2, 98.0, 6.0),
            container: c(2, 94.0, 12.0),
            container_high: c(2, 92.0, 17.0),
            container_highest: c(2, 90.0, 22.0),
            text: c(2, 10.0, 90.0),
            text_dim: c(3, 30.0, 80.0),
            outline: c(3, 80.0, 30.0),
        }
    }
}

/// The hue of a colour, and a colour from hue, chroma and tone.
pub fn hue(rgb: u32) -> f64 {
    Cam::new().hct(rgb)[0]
}
pub fn colour(hue: f64, chroma: f64, tone: f64) -> u32 {
    Cam::new().rgb(hue, chroma, tone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_as_python() {
        // python3 -c "from pshellmaterial.theming import scheme; print(scheme.build('#4285f4'))"
        for (dark, file) in [
            (false, include_str!("../tests/light.txt")),
            (true, include_str!("../tests/dark.txt")),
        ] {
            let t = Theme::new(0x4285f4, dark, "tonal");
            let want: Vec<u32> = file
                .split_whitespace()
                .map(|h| u32::from_str_radix(h, 16).unwrap())
                .collect();
            let got = [
                t.primary,
                t.on_primary,
                t.primary_container,
                t.on_primary_container,
                t.secondary_container,
                t.on_secondary_container,
                t.surface,
                t.container,
                t.container_high,
                t.container_highest,
                t.text,
                t.text_dim,
                t.outline,
            ];
            for (g, w) in got.iter().zip(&want) {
                assert!(
                    [16, 8, 0]
                        .iter()
                        .all(|s| ((g >> s & 255) as i32 - (w >> s & 255) as i32).abs() <= 1),
                    "{g:06x} {w:06x}"
                );
            }
        }
    }
}

/// The colour a picture is mostly made of, leaving out greys, for the theme to start from.
pub fn seed_of(path: &std::path::Path) -> Option<u32> {
    let s = crate::draw::surface::Surface::open(path)?;
    let s = s.shrunk(48, (48 * s.h / s.w.max(1)).max(1));
    // Hue in 24 parts, each weighed by how colourful its pixels are.
    let mut parts = [(0.0f32, [0.0f32; 3]); 24];
    for &p in &s.px {
        let [r, g, b] = [(p >> 16) & 255, (p >> 8) & 255, p & 255].map(|c| c as f32 / 255.0);
        let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
        let chroma = hi - lo;
        if chroma < 0.12 {
            continue;
        }
        let hue = if hi == r {
            ((g - b) / chroma).rem_euclid(6.0)
        } else if hi == g {
            (b - r) / chroma + 2.0
        } else {
            (r - g) / chroma + 4.0
        };
        let part = &mut parts[((hue / 6.0 * 24.0) as usize).min(23)];
        part.0 += chroma;
        for (sum, c) in part.1.iter_mut().zip([r, g, b]) {
            *sum += c * chroma;
        }
    }
    let (weight, [r, g, b]) = parts
        .into_iter()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|p| p.0 > 1.0)?;
    let c = |v: f32| ((v / weight * 255.0).round() as u32).min(255);
    Some(c(r) << 16 | c(g) << 8 | c(b))
}

#[cfg(test)]
mod seed_tests {
    #[test]
    fn pictures_give_their_main_colour() {
        // A red picture with a little blue, and the other way round.
        let dir = std::env::temp_dir().join(format!("pshell-kit-seed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rgb = |name: &str, main: [u8; 3], other: [u8; 3]| {
            let f = dir.join(name);
            image::RgbImage::from_fn(64, 64, |x, _| image::Rgb(if x < 52 { main } else { other }))
                .save(&f)
                .unwrap();
            let c = super::seed_of(&f).unwrap();
            (c >> 16 & 255, c >> 8 & 255, c & 255)
        };
        let (r, g, b) = rgb("red.png", [190, 70, 40], [30, 60, 160]);
        assert!(r > g && r > b, "red");
        let (r, _, b) = rgb("blue.png", [30, 60, 170], [200, 80, 40]);
        assert!(b > r, "blue");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
