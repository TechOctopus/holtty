//! The app's one token system: colors for dark and light, control sizes, radii, spacing and type.
//!
//! Every surface, border and text color comes from [`p`]; every size from the constants below. Data colors
//! (the ramps and categories in `holtty_core::ramp`) stay as they are in dark and are deepened for light by
//! [`data`], so a dot or meter keeps its meaning on either background.
//!
//! The values follow Zed, T3 Code, Vercel's Geist and Linear: a true-black (or near-white) canvas, surfaces
//! one step off it with hairline borders instead of shadows, neutral greys with text hierarchy by color, and
//! one accent kept for focus and primary actions.

use std::cell::{Cell, RefCell};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use gpui::{FontFeatures, Hsla, Pixels, Styled, WindowAppearance, px};
use holtty_core::ramp::Rgb;

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(true) };
}

/// Follow the window's appearance; called at the start of every frame.
pub fn follow(appearance: WindowAppearance) {
    let dark = matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    DARK.with(|d| d.set(dark));
}

pub fn dark() -> bool {
    DARK.with(Cell::get)
}

/// Digits of one width everywhere under `el`, so readings that change every second don't jitter.
pub fn tabular<E: Styled>(mut el: E) -> E {
    static TNUM: LazyLock<FontFeatures> =
        LazyLock::new(|| FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
    el.text_style()
        .get_or_insert_with(Default::default)
        .font_features = Some(TNUM.clone());
    el
}

/// The palette of the current appearance.
pub fn p() -> &'static Palette {
    if dark() {
        &DARK_PALETTE
    } else {
        &LIGHT_PALETTE
    }
}

pub struct Palette {
    /// The window's canvas.
    pub bg: Hsla,
    /// Cards: one step off the canvas.
    pub surface: Hsla,
    /// What floats: the page dialog, tooltips, the stats overlay.
    pub raised: Hsla,
    pub fg: Hsla,
    /// Labels and secondary text.
    pub muted: Hsla,
    /// Axis labels, captions, separators.
    pub faint: Hsla,
    /// Hairlines between and around surfaces.
    pub border: Hsla,
    /// The edge of a control (buttons, the search field), a little stronger than a hairline.
    pub control: Hsla,
    /// A control's resting fill.
    pub control_bg: Hsla,
    pub hover: Hsla,
    /// While the pointer is held down.
    pub pressed: Hsla,
    /// A toggle that is on, the chosen row.
    pub selected: Hsla,
    /// The unlit part of a meter.
    pub track: Hsla,
    /// The one accent: focus and primary actions.
    pub accent: Hsla,
    pub success_fg: Hsla,
    pub warning_fg: Hsla,
    pub error_fg: Hsla,
    /// What dims the dashboard under an open page.
    pub scrim: Hsla,
    /// The color unlit dots are drawn in, at their own low opacity.
    pub dot: Rgb,
    /// How much an unlit dot's opacity is scaled, so the empty grid reads the same on either canvas.
    pub dot_gain: f32,
    /// Shadow under raised surfaces.
    pub shadow: Hsla,
}

/// Greys are hue-less, so a token can be written as lightness and opacity and stay `const`.
const fn grey(l: f32, a: f32) -> Hsla {
    Hsla { h: 0., s: 0., l, a }
}

/// sRGB channel (0–255) of a grey to its HSL lightness: for greys these are the same number.
const fn g(v: u8) -> f32 {
    v as f32 / 255.0
}

/// The accent blue.
const ACCENT: Hsla = Hsla {
    h: 200.0 / 360.0,
    s: 0.975,
    l: 0.394,
    a: 1.0,
};

static DARK_PALETTE: Palette = Palette {
    bg: grey(0.0, 1.0),
    surface: grey(g(0x0a), 1.0),
    raised: grey(g(0x11), 1.0),
    fg: grey(g(0xed), 1.0),
    muted: grey(g(0xa1), 1.0),
    faint: grey(g(0x73), 1.0),
    border: grey(1.0, 0.08),
    control: grey(1.0, 0.11),
    control_bg: grey(1.0, 0.035),
    hover: grey(1.0, 0.06),
    pressed: grey(1.0, 0.11),
    selected: grey(1.0, 0.09),
    track: grey(1.0, 0.12),
    accent: ACCENT,
    success_fg: Hsla {
        h: 144.0 / 360.0,
        s: 1.0,
        l: 0.396,
        a: 1.0,
    },
    warning_fg: Hsla {
        h: 36.0 / 360.0,
        s: 1.0,
        l: 0.5,
        a: 1.0,
    },
    error_fg: Hsla {
        h: 358.0 / 360.0,
        s: 1.0,
        l: 0.684,
        a: 1.0,
    },
    scrim: grey(0.0, 0.64),
    dot: Rgb::hex(0xededed),
    dot_gain: 1.0,
    shadow: grey(0.0, 0.6),
};

static LIGHT_PALETTE: Palette = Palette {
    bg: grey(g(0xfa), 1.0),
    surface: grey(1.0, 1.0),
    raised: grey(1.0, 1.0),
    fg: grey(g(0x17), 1.0),
    muted: grey(g(0x66), 1.0),
    faint: grey(g(0x8a), 1.0),
    border: grey(0.0, 0.08),
    control: grey(0.0, 0.12),
    control_bg: grey(1.0, 1.0),
    hover: grey(0.0, 0.04),
    pressed: grey(0.0, 0.08),
    selected: grey(0.0, 0.06),
    track: grey(0.0, 0.08),
    accent: ACCENT,
    success_fg: Hsla {
        h: 140.0 / 360.0,
        s: 0.86,
        l: 0.27,
        a: 1.0,
    },
    warning_fg: Hsla {
        h: 30.0 / 360.0,
        s: 1.0,
        l: 0.32,
        a: 1.0,
    },
    error_fg: Hsla {
        h: 354.0 / 360.0,
        s: 0.8,
        l: 0.44,
        a: 1.0,
    },
    scrim: grey(0.0, 0.28),
    dot: Rgb::hex(0x171717),
    dot_gain: 1.5,
    shadow: grey(0.0, 0.16),
};

/// A data color (a ramp stop, a category) for the current canvas: as is on dark, deepened on light so the
/// pale ends of the ramps (lime, sand, aquamarine) keep their contrast against white.
pub fn data(c: Rgb) -> Rgb {
    if dark() {
        return c;
    }
    // Every dot is converted on every frame, from a few dozen colors: remember the last ones, each under
    // the bits of the color it came from.
    type Deepened = [Option<([u32; 3], Rgb)>; 64];
    thread_local! {
        static DEEPENED: RefCell<Deepened> = const { RefCell::new([None; 64]) };
    }
    let key = [c.r.to_bits(), c.g.to_bits(), c.b.to_bits()];
    let slot =
        (key[0] ^ key[1].rotate_left(11) ^ key[2].rotate_left(22)).wrapping_mul(0x9e37_79b9) >> 26;
    DEEPENED.with_borrow_mut(|cache| {
        let entry = &mut cache[slot as usize];
        match entry {
            Some((k, out)) if *k == key => *out,
            _ => {
                let (l, a, b) = holtty_core::ramp::oklab(c);
                let l = (l * 0.86).min(0.72);
                let out = holtty_core::ramp::from_oklab_lab(l, a * 1.08, b * 1.08);
                *entry = Some((key, out));
                out
            }
        }
    })
}

// Sizes. Two control heights, one control radius, one surface radius, one spacing scale.

/// Buttons, icon buttons, title-bar controls, segmented toggles.
pub const CONTROL: Pixels = px(28.);
/// The search field.
pub const FIELD: Pixels = px(32.);
/// Tags on rows.
pub const TAG: Pixels = px(20.);
pub const RADIUS: Pixels = px(6.);
pub const SURFACE_RADIUS: Pixels = px(12.);
pub const TAG_RADIUS: Pixels = px(4.);
pub const ICON: Pixels = px(16.);
pub const ICON_SMALL: Pixels = px(14.);

/// The spacing scale.
pub mod space {
    use gpui::{Pixels, px};
    pub const XXS: Pixels = px(2.);
    pub const XS: Pixels = px(4.);
    pub const S: Pixels = px(8.);
    pub const M: Pixels = px(12.);
    pub const L: Pixels = px(16.);
    pub const XL: Pixels = px(24.);
}

/// Type sizes: dense UI text, metadata, micro labels, and one display size for readings.
pub mod text {
    use gpui::{Pixels, px};
    pub const UI: Pixels = px(13.);
    pub const META: Pixels = px(12.);
    pub const MICRO: Pixels = px(11.);
    pub const DISPLAY: Pixels = px(32.);
    pub const DISPLAY_LINE: Pixels = px(36.);
    /// Readings on compact cards, when the window is too short for the full ones.
    pub const DISPLAY_COMPACT: Pixels = px(24.);
    pub const DISPLAY_COMPACT_LINE: Pixels = px(28.);
    /// A reading's unit next to the display number.
    pub const UNIT: Pixels = px(14.);
}

/// Fades: short and ease-out, only on what just appeared.
pub const FADE_MS: u64 = 150;

/// Whether the system asks apps to reduce motion.
static STILL: AtomicBool = AtomicBool::new(false);

/// Reduced motion: the system asks for less movement, so the sparks shine without twinkling, live dots and
/// spinners hold still, the filter's caret does not blink and pages appear without a fade. With nothing
/// moving, the window is drawn only when a reading arrives.
pub fn still() -> bool {
    STILL.load(Ordering::Relaxed)
}

/// Look up the system's reduced-motion setting again, off the UI thread and at most every few seconds; called
/// at the start and whenever the window is brought forward, which is when a changed setting would be noticed.
/// `HOLTTY_REDUCE_MOTION=1` (or `0`) overrides it.
pub fn check_motion() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let Ok(mut last) = LAST.lock() else { return };
    if last.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
        return;
    }
    *last = Some(Instant::now());
    if let Some(v) = std::env::var_os("HOLTTY_REDUCE_MOTION") {
        STILL.store(v != "0" && !v.is_empty(), Ordering::Relaxed);
        return;
    }
    let _ = std::thread::Builder::new()
        .name("holtty-motion".into())
        .spawn(|| {
            if let Some(reduce) = system_reduces_motion() {
                STILL.store(reduce, Ordering::Relaxed);
            }
        });
}

/// The command's output, trimmed, when it ran and succeeded.
#[cfg(not(target_os = "windows"))]
fn read(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// System Settings › Accessibility › Display › Reduce motion. Unset reads as off.
#[cfg(target_os = "macos")]
fn system_reduces_motion() -> Option<bool> {
    Some(
        read(
            "defaults",
            &["read", "com.apple.universalaccess", "reduceMotion"],
        )
        .as_deref()
            == Some("1"),
    )
}

/// Settings › Accessibility › Visual effects › Animation effects.
#[cfg(target_os = "windows")]
fn system_reduces_motion() -> Option<bool> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut on: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut on as *mut i32).cast(),
            0,
        )
    };
    (ok != 0).then_some(on == 0)
}

/// KDE's animation speed set to instant on Plasma; elsewhere GNOME's "Reduce animation" switch, which
/// Cinnamon, Budgie and Pantheon share.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn system_reduces_motion() -> Option<bool> {
    let kde = || {
        ["kreadconfig6", "kreadconfig5"].iter().find_map(|tool| {
            let v = read(
                tool,
                &[
                    "--file",
                    "kdeglobals",
                    "--group",
                    "KDE",
                    "--key",
                    "AnimationDurationFactor",
                ],
            )?;
            Some(v.parse::<f32>().is_ok_and(|f| f == 0.0))
        })
    };
    let gnome = || {
        read(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "enable-animations"],
        )
        .map(|v| v == "false")
    };
    let plasma = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.contains("KDE"));
    if plasma {
        kde().or_else(gnome)
    } else {
        gnome().or_else(kde)
    }
}
