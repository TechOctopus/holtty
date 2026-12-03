//! Colors. Every statistic has its own ramp after a familiar reference, so a dot's color says what its
//! value means:
//!
//! - `CPU`: green, yellow, red, btop's default CPU gradient
//! - `TEMP`: blue (cold) through sky and yellow to red (hot), in °C
//! - `MEM`: wine to rose red, btop's "used" memory gradient
//! - `GPU`: dark green to NVIDIA green to lime
//! - `DISK`: sand, amber, rust: the drive warms as it fills
//! - `DOWN` / `UP`: teal to aquamarine and purple to orchid, as a share (0–1) of the graph's scale
//!
//! Values between two stops are mixed in Oklab, like CSS `color-mix(in oklab, …)`.

/// A color with sRGB channels in 0–1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Rgb {
            r: ((v >> 16) & 0xff) as f32 / 255.0,
            g: ((v >> 8) & 0xff) as f32 / 255.0,
            b: (v & 0xff) as f32 / 255.0,
        }
    }

    pub fn to_u8(self) -> (u8, u8, u8) {
        let c = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
        (c(self.r), c(self.g), c(self.b))
    }

    /// `t` of `other` mixed into `self` in sRGB (CSS `color-mix(in srgb, other t, self)`).
    pub fn mix_srgb(self, other: Rgb, t: f32) -> Rgb {
        Rgb {
            r: self.r + (other.r - self.r) * t,
            g: self.g + (other.g - self.g) * t,
            b: self.b + (other.b - self.b) * t,
        }
    }

    /// `t` of `other` mixed into `self` in Oklab (CSS `color-mix(in oklab, other t, self)`).
    pub fn mix_oklab(self, other: Rgb, t: f32) -> Rgb {
        let (a, b) = (to_oklab(self), to_oklab(other));
        from_oklab([
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
        ])
    }
}

fn lin(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
fn gam(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}
fn to_oklab(c: Rgb) -> [f32; 3] {
    let (r, g, b) = (lin(c.r), lin(c.g), lin(c.b));
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}
fn from_oklab([l, a, b]: [f32; 3]) -> Rgb {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    Rgb {
        r: gam(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_).clamp(0.0, 1.0),
        g: gam(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_).clamp(0.0, 1.0),
        b: gam(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_).clamp(0.0, 1.0),
    }
}

/// A color's Oklab coordinates (L, a, b).
pub fn oklab(c: Rgb) -> (f32, f32, f32) {
    let [l, a, b] = to_oklab(c);
    (l, a, b)
}

/// The sRGB color at Oklab (L, a, b), clamped to the gamut.
pub fn from_oklab_lab(l: f32, a: f32, b: f32) -> Rgb {
    from_oklab([l, a, b])
}

/// Stops are `(value, color)`, in increasing value.
pub type Ramp = &'static [(f32, Rgb)];

pub const CPU: Ramp = &[
    (0.0, Rgb::hex(0x50f095)),
    (50.0, Rgb::hex(0xf2e266)),
    (100.0, Rgb::hex(0xfa1e1e)),
];
pub const TEMP: Ramp = &[
    (0.0, Rgb::hex(0x3a66e8)),
    (35.0, Rgb::hex(0x3fb0f2)),
    (55.0, Rgb::hex(0xf5d23f)),
    (70.0, Rgb::hex(0xf7843a)),
    (85.0, Rgb::hex(0xef2f3c)),
];
pub const MEM: Ramp = &[
    (0.0, Rgb::hex(0x9c3d55)),
    (50.0, Rgb::hex(0xd9626d)),
    (100.0, Rgb::hex(0xff4769)),
];
pub const GPU: Ramp = &[
    (0.0, Rgb::hex(0x3d7a1a)),
    (50.0, Rgb::hex(0x76b900)),
    (100.0, Rgb::hex(0xc6f432)),
];
pub const DISK: Ramp = &[
    (0.0, Rgb::hex(0xd9bc8c)),
    (50.0, Rgb::hex(0xe8952a)),
    (100.0, Rgb::hex(0xd4552e)),
];
pub const DOWN: Ramp = &[
    (0.0, Rgb::hex(0x158f78)),
    (0.5, Rgb::hex(0x2ed3b0)),
    (1.0, Rgb::hex(0xa8f5e2)),
];
pub const UP: Ramp = &[
    (0.0, Rgb::hex(0x6b3d9e)),
    (0.5, Rgb::hex(0xa061d1)),
    (1.0, Rgb::hex(0xe3b5f0)),
];
// Memory meters after btop's yellow, blue and green; swap amber to red.
pub const AVAIL: Ramp = &[
    (0.0, Rgb::hex(0xb08a2a)),
    (50.0, Rgb::hex(0xffd77a)),
    (100.0, Rgb::hex(0xffb814)),
];
pub const CACHED: Ramp = &[
    (0.0, Rgb::hex(0x2a6a8a)),
    (50.0, Rgb::hex(0x74e6fc)),
    (100.0, Rgb::hex(0x26c5ff)),
];
pub const FREE: Ramp = &[
    (0.0, Rgb::hex(0x4f7a2a)),
    (50.0, Rgb::hex(0xb5e685)),
    (100.0, Rgb::hex(0xdcff85)),
];
pub const SWAP: Ramp = &[
    (0.0, Rgb::hex(0xf2a541)),
    (50.0, Rgb::hex(0xe4572e)),
    (100.0, Rgb::hex(0xc41e3a)),
];

/// The color a ramp gives `value`.
pub fn at(stops: Ramp, value: f32) -> Rgb {
    let first = stops[0];
    if value.is_nan() || value <= first.0 {
        return first.1;
    }
    for pair in stops.windows(2) {
        let ((a, from), (b, to)) = (pair[0], pair[1]);
        if value < b {
            return from.mix_oklab(to, (value - a) / (b - a));
        }
    }
    stops[stops.len() - 1].1
}

/// The dark theme (the only one so far).
pub mod theme {
    use super::Rgb;
    pub const BG: Rgb = Rgb::hex(0x000000);
    pub const CARD: Rgb = Rgb::hex(0x111111);
    pub const FG: Rgb = Rgb::hex(0xf5f5f5);
    pub const MUTED: Rgb = Rgb::hex(0xa1a1a1);
    /// Hairline card border: white at 8 %.
    pub const BORDER: Rgb = Rgb::hex(0x2c2c2c);
    /// Unlit part of a meter.
    pub const TRACK: Rgb = Rgb::hex(0x2a2a2a);
    /// Chip background: foreground at 6 % over the card.
    pub const CHIP: Rgb = Rgb::hex(0x1e1e1e);
    pub const DOWN: Rgb = Rgb::hex(0x2ed3b0);
    pub const UP: Rgb = Rgb::hex(0xa061d1);
    /// How much of the foreground a spark mixes into its dot's color.
    pub const SPARK_MIX: f32 = 0.7;
}

/// A spark's color: mostly the foreground, tinted by the dot's own color.
pub fn spark(tone: Rgb) -> Rgb {
    tone.mix_srgb(theme::FG, theme::SPARK_MIX)
}

/// Category colors for the memory fill.
pub mod category {
    use super::Rgb;
    // The Memory page's categories (Your apps, Files in RAM, Kernel), so the card and the page agree.
    pub const APPS: Rgb = Rgb::hex(0x569cff);
    pub const COMPRESSED: Rgb = Rgb::hex(0xaa7eff);
    pub const FILES: Rgb = Rgb::hex(0xffac40);
    pub const KERNEL: Rgb = Rgb::hex(0xf06078);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_hits_its_stops_and_mixes_between() {
        assert_eq!(at(CPU, -5.0), CPU[0].1);
        assert_eq!(at(CPU, 0.0), CPU[0].1);
        assert_eq!(at(CPU, 100.0), CPU[2].1);
        assert_eq!(at(CPU, 250.0), CPU[2].1);
        let mid = at(CPU, 25.0).to_u8();
        assert!(mid.0 > 0x50 && mid.0 < 0xf2, "{mid:?}");
    }

    #[test]
    fn oklab_round_trips() {
        let c = Rgb::hex(0x3fb0f2);
        let back = c.mix_oklab(c, 0.5).to_u8();
        assert_eq!(back, c.to_u8());
    }
}
