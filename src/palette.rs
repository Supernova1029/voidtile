//! A set of colours that fit together, made from one colour or from the
//! wallpaper. They can be used in the settings as $accent, $surface and so on.

use std::collections::BTreeMap;
use std::f64::consts::TAU;

/// A colour as people see it: how light, how strong, and which hue.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shade {
    pub light: f64,
    pub strong: f64,
    pub hue: f64,
}

const fn shade(light: f64, strong: f64, hue: f64) -> Shade {
    Shade { light, strong, hue }
}

/// What is there before anything is known.
pub const USUAL: Shade = shade(0.6, 0.12, 4.4);

fn linear(v: u32) -> f64 {
    let f = (v & 0xff) as f64 / 255.0;
    if f <= 0.04045 {
        f / 12.92
    } else {
        ((f + 0.055) / 1.055).powf(2.4)
    }
}

impl Shade {
    /// Uses the Oklab colour space. The colour is 0xrrggbb.
    pub fn of(rgb: u32) -> Shade {
        let (r, g, b) = (linear(rgb >> 16), linear(rgb >> 8), linear(rgb));
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        let x = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
        let y = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
        shade(0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s, x.hypot(y), y.atan2(x))
    }

    pub fn rgb(self) -> u32 {
        let mut strong = self.strong;
        loop {
            // until the screen can show it
            let (x, y) = (strong * self.hue.cos(), strong * self.hue.sin());
            let l = (self.light + 0.3963377774 * x + 0.2158037573 * y).powi(3);
            let m = (self.light - 0.1055613458 * x - 0.0638541728 * y).powi(3);
            let s = (self.light - 0.0894841775 * x - 1.2914855480 * y).powi(3);
            let all = [
                4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
                -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
                -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
            ];
            let (mut fits, mut out) = (true, 0u32);
            for v in all {
                fits = fits && v > -0.001 && v < 1.001;
                let v = v.clamp(0.0, 1.0);
                let v = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
                out = out << 8 | (v * 255.0 + 0.5) as u32;
            }
            if fits || strong < 0.001 {
                return out;
            }
            strong *= 0.9;
        }
    }
}

/// In the order of the documentation.
pub const COLOUR_NAMES: [&str; 13] =
    ["$background", "$surface", "$raised", "$text", "$muted", "$accent", "$onaccent", "$soft", "$secondary", "$tertiary", "$error", "$outline", "$deep"];

const DARK: [Shade; 13] = [
    shade(0.18, 0.014, 0.0),
    shade(0.23, 0.018, 0.0),
    shade(0.29, 0.024, 0.0),
    shade(0.93, 0.010, 0.0),
    shade(0.70, 0.022, 0.0),
    shade(0.80, 0.110, 0.0),
    shade(0.22, 0.040, 0.0),
    shade(0.38, 0.060, 0.0),
    shade(0.82, 0.030, 0.0),
    shade(0.82, 0.075, 1.15),
    shade(0.78, 0.110, 99.0),
    shade(0.42, 0.018, 0.0),
    shade(0.38, 0.090, 0.0),
];

const LIGHT: [Shade; 13] = [
    shade(0.975, 0.009, 0.0),
    shade(0.94, 0.018, 0.0),
    shade(0.90, 0.026, 0.0),
    shade(0.24, 0.025, 0.0),
    shade(0.48, 0.030, 0.0),
    shade(0.47, 0.110, 0.0),
    shade(0.98, 0.008, 0.0),
    shade(0.86, 0.055, 0.0),
    shade(0.47, 0.042, 0.0),
    shade(0.55, 0.070, 1.15),
    shade(0.45, 0.170, 99.0),
    shade(0.78, 0.020, 0.0),
    shade(0.86, 0.055, 0.0),
];

pub fn palette(from: Shade, light: bool) -> BTreeMap<String, String> {
    let soft = from.strong.min(0.12) / 0.12; // a grey wallpaper gets a grey set
    let set = if light { LIGHT } else { DARK };
    let mut all = BTreeMap::new();
    for (name, mut one) in COLOUR_NAMES.iter().zip(set) {
        if one.hue > 90.0 {
            one.hue = 0.45; // red stays red
        } else {
            (one.strong, one.hue) = (one.strong * soft, from.hue + one.hue);
        }
        all.insert(name.to_string(), format!("rgb({:06x})", one.rgb()));
    }
    all
}

/// Finds the colour that stands out in a picture, and whether the picture is
/// light. The pixels are 0xrrggbb.
pub fn main_shade(bits: &[u32]) -> (Shade, bool) {
    let found = stands_out(bits, false);
    if found.0.strong < 0.1 {
        return stands_out(bits, true);
    }
    found
}

/// Does that. With paper, the picture is a drawing on something pale: what
/// differs from that counts, however small it is, such as a red seal.
fn stands_out(bits: &[u32], paper: bool) -> (Shade, bool) {
    let (mut weight, mut x, mut y) = ([0.0f64; 24], [0.0f64; 24], [0.0f64; 24]);
    let count = bits.len().max(1) as f64;
    let (mut light, mut enough, mut under) = (0.0, 0.0006, (0.0, 0.0));
    if paper {
        enough = 0.00000000005;
        for one in bits {
            let o = Shade::of(one & 0xffffff);
            under.0 += o.strong * o.hue.cos() / count;
            under.1 += o.strong * o.hue.sin() / count;
        }
    }
    for one in bits {
        let o = Shade::of(one & 0xffffff);
        light += o.light;
        let (a, b) = (o.strong * o.hue.cos() - under.0, o.strong * o.hue.sin() - under.1);
        let (strong, hue) = (a.hypot(b), b.atan2(a));
        if strong < 0.03 || o.light < 0.15 || o.light > 0.97 {
            continue;
        }
        let much = if paper { strong * strong * strong * strong } else { strong };
        let at = ((hue / TAU + 1.0) * 24.0) as usize % 24;
        weight[at] += much;
        x[at] += much * o.hue.cos();
        y[at] += much * o.hue.sin();
    }
    let near = |list: &[f64; 24], at: usize| list[(at + 23) % 24] + list[at] + list[(at + 1) % 24];
    let mut best = 0;
    for at in 0..24 {
        if near(&weight, at) > near(&weight, best) {
            best = at;
        }
    }
    let bright = light / count > 0.62;
    if near(&weight, best) < count * enough {
        return (shade(0.6, 0.01, 1.0), bright);
    }
    (shade(0.6, 0.12, near(&y, best).atan2(near(&x, best))), bright)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_can_be_read() {
        for rgb in [0x4c9affu32, 0xc01020, 0x20a040, 0x808080, 0, 0xffffff] {
            let back = Shade::of(rgb).rgb();
            for shift in [16, 8, 0] {
                assert!((back >> shift & 255).abs_diff(rgb >> shift & 255) <= 1, "{rgb:06x} became {back:06x}");
            }
            for light in [false, true] {
                let all = palette(Shade::of(rgb), light);
                let value = |name: &str| Shade::of(u32::from_str_radix(&all[name][4..10], 16).unwrap()).light;
                for (a, b) in [("$text", "$background"), ("$text", "$raised"), ("$accent", "$background"), ("$onaccent", "$accent")] {
                    let gap = value(a) - value(b);
                    assert!(gap * gap >= 0.16, "{rgb:06x}: {a} on {b} can't be read ({gap:.2})");
                }
            }
        }
        let (one, light) = main_shade(&[0xff202020, 0xffc02030, 0xff202020, 0xff202020]);
        assert!(!light && one.hue > -0.2 && one.hue < 0.8, "{one:?}");
    }
}
