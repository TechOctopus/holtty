//! The app's one token system: colors for dark and light, control sizes, radii, spacing, type, and the
//! expressive style/data knobs a theme can customize.
//!
//! Every surface, border and text color comes from [`p`]; dynamic radii, typography, card material, dot
//! geometry, glow and data-color treatment also come from the active [`Palette`]. The palettes below are
//! the stock theme, Holtty.
//!
//! Which palettes are in use comes from the chosen color theme (see [`crate::themes`]): [`install`] puts a
//! theme's dark and light palettes in place, and [`follow`] picks one of them on every frame, from the
//! window's appearance or the appearance chosen in Settings.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use gpui::{
    Background, BoxShadow, Div, FontFeatures, FontWeight, Hsla, Pixels, Rgba, Styled,
    WindowAppearance, linear_color_stop, linear_gradient, point, px,
};
use holtty_core::ramp::{self, Ramp, Rgb};

/// Light or dark: as the system is, or always one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    /// How it is written in `settings.json`.
    pub fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        Appearance::ALL.into_iter().find(|a| a.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }
}

/// The shape of each cell in the dot-matrix graphs and fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DotShape {
    #[default]
    Circle,
    Square,
    Rounded,
    Diamond,
}

impl DotShape {
    pub fn key(self) -> &'static str {
        match self {
            DotShape::Circle => "circle",
            DotShape::Square => "square",
            DotShape::Rounded => "rounded",
            DotShape::Diamond => "diamond",
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        match key {
            "circle" => Some(DotShape::Circle),
            "square" => Some(DotShape::Square),
            "rounded" => Some(DotShape::Rounded),
            "diamond" => Some(DotShape::Diamond),
            _ => None,
        }
    }
}

/// How horizontal meters (CPU cores, Memory breakdown, Storage, VRAM) are drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MeterStyle {
    #[default]
    Bars,
    Dots,
    Solid,
}

impl MeterStyle {
    pub fn key(self) -> &'static str {
        match self {
            MeterStyle::Bars => "bars",
            MeterStyle::Dots => "dots",
            MeterStyle::Solid => "solid",
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        match key {
            "bars" => Some(MeterStyle::Bars),
            "dots" => Some(MeterStyle::Dots),
            "solid" => Some(MeterStyle::Solid),
            _ => None,
        }
    }
}

/// Visual treatment of cards on the dashboard and pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CardStyle {
    #[default]
    Flat,
    Elevated,
    Brutal,
    Glow,
    Glass,
}

impl CardStyle {
    pub fn key(self) -> &'static str {
        match self {
            CardStyle::Flat => "flat",
            CardStyle::Elevated => "elevated",
            CardStyle::Brutal => "brutal",
            CardStyle::Glow => "glow",
            CardStyle::Glass => "glass",
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        match key {
            "flat" => Some(CardStyle::Flat),
            "elevated" => Some(CardStyle::Elevated),
            "brutal" => Some(CardStyle::Brutal),
            "glow" => Some(CardStyle::Glow),
            "glass" => Some(CardStyle::Glass),
            _ => None,
        }
    }
}

/// Typography choice for the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontChoice {
    #[default]
    Sans,
    Mono,
    Serif,
    Custom(&'static str),
}

impl FontChoice {
    pub fn key(self) -> &'static str {
        match self {
            FontChoice::Sans => "sans",
            FontChoice::Mono => "mono",
            FontChoice::Serif => "serif",
            FontChoice::Custom(name) => name,
        }
    }

    /// The font family name passed to GPUI, or `None` to keep the system UI font.
    pub fn family(self) -> Option<&'static str> {
        match self {
            FontChoice::Sans => None,
            FontChoice::Mono => Some(if cfg!(target_os = "macos") {
                "Menlo"
            } else if cfg!(target_os = "windows") {
                "Consolas"
            } else {
                "DejaVu Sans Mono"
            }),
            FontChoice::Serif => Some(
                if cfg!(target_os = "macos") || cfg!(target_os = "windows") {
                    "Georgia"
                } else {
                    "Noto Serif"
                },
            ),
            FontChoice::Custom(name) => Some(name),
        }
    }
}

/// Subtle surface or overlay atmosphere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Texture {
    #[default]
    None,
    Scanlines,
    Grid,
    Dots,
    Grain,
}

impl Texture {
    pub fn key(self) -> &'static str {
        match self {
            Texture::None => "none",
            Texture::Scanlines => "scanlines",
            Texture::Grid => "grid",
            Texture::Dots => "dots",
            Texture::Grain => "grain",
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        match key {
            "none" => Some(Texture::None),
            "scanlines" => Some(Texture::Scanlines),
            "grid" => Some(Texture::Grid),
            "dots" => Some(Texture::Dots),
            "grain" => Some(Texture::Grain),
            _ => None,
        }
    }
}

/// How graph ramps and category data colors are harmonized with the theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DataMode {
    #[default]
    Default,
    Harmonized,
    Muted,
    Monochrome,
    Duotone,
}

impl DataMode {
    pub fn key(self) -> &'static str {
        match self {
            DataMode::Default => "default",
            DataMode::Harmonized => "harmonized",
            DataMode::Muted => "muted",
            DataMode::Monochrome => "monochrome",
            DataMode::Duotone => "duotone",
        }
    }

    pub fn of_key(key: &str) -> Option<Self> {
        match key {
            "default" => Some(DataMode::Default),
            "harmonized" => Some(DataMode::Harmonized),
            "muted" => Some(DataMode::Muted),
            "monochrome" => Some(DataMode::Monochrome),
            "duotone" => Some(DataMode::Duotone),
            _ => None,
        }
    }

    pub fn default_tint(self) -> f32 {
        match self {
            DataMode::Default => 0.0,
            DataMode::Harmonized => 0.34,
            DataMode::Muted => 0.55,
            DataMode::Monochrome => 0.88,
            DataMode::Duotone => 0.86,
        }
    }
}

/// Expressive geometry, typography, dot-matrix and atmosphere settings for a palette.
#[derive(Clone, Copy, Debug)]
pub struct ThemeStyle {
    pub dot_shape: DotShape,
    pub dot_scale: f32,
    /// Spark & bloom glow strength (`0.0` = matte print, `1.0` = stock dark, `1.5..2.5` = vivid glow).
    pub glow: f32,
    pub meter_style: MeterStyle,
    pub card_radius: f32,
    pub control_radius: f32,
    pub tag_radius: f32,
    pub card_style: CardStyle,
    pub font: FontChoice,
    pub display_weight: FontWeight,
    /// Optional bottom stop of a vertical canvas gradient (starts from `Palette::bg`).
    pub canvas_gradient: Option<Hsla>,
    pub texture: Texture,
    pub texture_opacity: f32,
    /// Subtle live accent/border warmth reacting to CPU load and temperature.
    pub reactive: bool,
}

impl ThemeStyle {
    pub const DARK_DEFAULT: ThemeStyle = ThemeStyle {
        dot_shape: DotShape::Circle,
        dot_scale: 1.0,
        glow: 1.0,
        meter_style: MeterStyle::Bars,
        card_radius: 12.0,
        control_radius: 6.0,
        tag_radius: 4.0,
        card_style: CardStyle::Flat,
        font: FontChoice::Sans,
        display_weight: FontWeight::NORMAL,
        canvas_gradient: None,
        texture: Texture::None,
        texture_opacity: 0.08,
        reactive: false,
    };

    pub const LIGHT_DEFAULT: ThemeStyle = ThemeStyle {
        glow: 0.5,
        ..ThemeStyle::DARK_DEFAULT
    };
}

/// Data-color customization: harmony mode, spark color, per-metric ramps, and category overrides.
#[derive(Clone, Copy, Debug)]
pub struct DataPalette {
    pub mode: DataMode,
    pub secondary: Option<Rgb>,
    pub tint: f32,
    pub spark: Option<Rgb>,
    pub cpu: Option<Ramp>,
    pub temp: Option<Ramp>,
    pub mem: Option<Ramp>,
    pub gpu: Option<Ramp>,
    pub disk: Option<Ramp>,
    pub down: Option<Ramp>,
    pub up: Option<Ramp>,
    pub avail: Option<Ramp>,
    pub cached: Option<Ramp>,
    pub free: Option<Ramp>,
    pub swap: Option<Ramp>,
    pub apps: Option<Rgb>,
    pub compressed: Option<Rgb>,
    pub files: Option<Rgb>,
    pub kernel: Option<Rgb>,
}

impl DataPalette {
    pub const DEFAULT: DataPalette = DataPalette {
        mode: DataMode::Default,
        secondary: None,
        tint: 0.0,
        spark: None,
        cpu: None,
        temp: None,
        mem: None,
        gpu: None,
        disk: None,
        down: None,
        up: None,
        avail: None,
        cached: None,
        free: None,
        swap: None,
        apps: None,
        compressed: None,
        files: None,
        kernel: None,
    };
}

/// The palettes of the chosen theme. A theme may have only one of them: it is then used in either appearance.
#[derive(Clone, Copy)]
struct Installed {
    dark: Option<&'static Palette>,
    light: Option<&'static Palette>,
    appearance: Appearance,
}

thread_local! {
    static DARK: Cell<bool> = const { Cell::new(true) };
    static WANT_DARK: Cell<bool> = const { Cell::new(true) };
    static CURRENT: Cell<&'static Palette> = const { Cell::new(&DARK_PALETTE) };
    static INSTALLED: Cell<Installed> = const {
        Cell::new(Installed {
            dark: Some(&DARK_PALETTE),
            light: Some(&LIGHT_PALETTE),
            appearance: Appearance::System,
        })
    };
}

/// Bumped whenever the palettes or the appearance change, so what is cached from colors is drawn again.
static REVISION: AtomicU64 = AtomicU64::new(0);
/// Smoothed system "heat" (0..1) from CPU usage and temperature, for reactive themes.
static HEAT: AtomicU32 = AtomicU32::new(0);

pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

/// Update live system vitals so reactive themes can respond smoothly to load and temperature.
pub fn set_vitals(cpu_percent: f32, temp_celsius: Option<f32>) {
    let load = (cpu_percent / 100.0).clamp(0.0, 1.0);
    let thermal = temp_celsius.map_or(0.0, |c| ((c - 42.0) / 48.0).clamp(0.0, 1.0));
    let target = (load * 0.7 + thermal * 0.5).clamp(0.0, 1.0);
    let prev = f32::from_bits(HEAT.load(Ordering::Relaxed));
    let next = if prev == 0.0 {
        target
    } else {
        prev + (target - prev) * 0.25
    };
    HEAT.store(next.to_bits(), Ordering::Relaxed);
}

/// Current smoothed system heat (0.0 at idle to 1.0 under heavy load/temperature).
pub fn heat() -> f32 {
    f32::from_bits(HEAT.load(Ordering::Relaxed)).clamp(0.0, 1.0)
}

/// Put a theme's palettes in place, with the appearance chosen in Settings. Themes change rarely (a click in
/// Settings, a theme file saved), so each installed palette is simply kept for the rest of the run.
pub fn install(dark: Option<Palette>, light: Option<Palette>, appearance: Appearance) {
    let keep = |p: Palette| -> &'static Palette { Box::leak(Box::new(p)) };
    let (dark, light) = match (dark, light) {
        (None, None) => (Some(&DARK_PALETTE), Some(&LIGHT_PALETTE)),
        (d, l) => (d.map(keep), l.map(keep)),
    };
    INSTALLED.with(|i| {
        i.set(Installed {
            dark,
            light,
            appearance,
        })
    });
    REVISION.fetch_add(1, Ordering::Relaxed);
}

/// Which of a theme's palettes a window that wants dark (or not) gets, and whether that one is dark.
pub fn pick<'a>(
    dark: Option<&'a Palette>,
    light: Option<&'a Palette>,
    want_dark: bool,
) -> Option<(&'a Palette, bool)> {
    let dark = dark.map(|p| (p, true));
    let light = light.map(|p| (p, false));
    if want_dark {
        dark.or(light)
    } else {
        light.or(dark)
    }
}

/// Whether a window of this appearance wants the dark palette, under the appearance chosen in Settings.
pub fn wants_dark(window: WindowAppearance) -> bool {
    match INSTALLED.with(Cell::get).appearance {
        Appearance::Dark => true,
        Appearance::Light => false,
        Appearance::System => matches!(
            window,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
    }
}

/// Follow the window's appearance (or the one chosen in Settings); called at the start of every frame.
pub fn follow(appearance: WindowAppearance) {
    let installed = INSTALLED.with(Cell::get);
    let want = wants_dark(appearance);
    let (palette, dark) =
        pick(installed.dark, installed.light, want).unwrap_or((&DARK_PALETTE, true));
    WANT_DARK.with(|d| d.set(want));
    DARK.with(|d| d.set(dark));
    CURRENT.with(|c| c.set(palette));
}

/// Whether the window and the appearance setting ask for dark, whatever the theme makes of it: which palette
/// Settings previews each theme in.
pub fn wanted_dark() -> bool {
    WANT_DARK.with(Cell::get)
}

/// Whether the palette in use is a dark one.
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

/// Apply the active theme's chosen font family (if any) onto `el`.
pub fn with_font<E: Styled>(el: E) -> E {
    if let Some(family) = p().style.font.family() {
        el.font_family(family)
    } else {
        el
    }
}

/// The palette of the current appearance.
pub fn p() -> &'static Palette {
    CURRENT.with(Cell::get)
}

/// The active card/dialog corner radius.
pub fn surface_radius() -> Pixels {
    px(p().style.card_radius)
}

/// The active button/control corner radius.
pub fn control_radius() -> Pixels {
    px(p().style.control_radius)
}

/// The active tag/keycap corner radius.
pub fn tag_radius() -> Pixels {
    px(p().style.tag_radius)
}

/// The active accent, shifted warmly under load when `style.reactive` is enabled.
pub fn live_accent() -> Hsla {
    let t = p();
    if !t.style.reactive {
        return t.accent;
    }
    let h = heat();
    let a = hsla_to_rgb(t.accent);
    let warm = t.data.secondary.unwrap_or_else(|| hsla_to_rgb(t.error_fg));
    rgb_to_hsla(a.mix_oklab(warm, h * 0.42), t.accent.a)
}

/// The active card border color, gently warmed under load when `style.reactive` is enabled.
pub fn live_border() -> Hsla {
    let t = p();
    if !t.style.reactive {
        return t.border;
    }
    let h = heat();
    let accent = live_accent();
    let base = hsla_to_rgb(t.border);
    let target = hsla_to_rgb(accent);
    let mixed = base.mix_srgb(target, h * 0.55);
    rgb_to_hsla(mixed, (t.border.a + h * 0.14).min(0.65))
}

/// The window canvas background: either flat `bg` or a smooth vertical gradient to `canvas_gradient`.
pub fn canvas_bg() -> Background {
    let t = p();
    if let Some(bottom) = t.style.canvas_gradient {
        let top = if t.style.reactive {
            let h = heat();
            let a = hsla_to_rgb(t.bg);
            let warm = hsla_to_rgb(live_accent());
            rgb_to_hsla(a.mix_srgb(warm, h * 0.04), t.bg.a)
        } else {
            t.bg
        };
        linear_gradient(
            180.0,
            linear_color_stop(top, 0.0),
            linear_color_stop(bottom, 1.0),
        )
    } else {
        t.bg.into()
    }
}

/// Apply the active theme's card geometry, border, surface fill and material shadow onto `el`.
pub fn style_card(el: Div) -> Div {
    let t = p();
    let radius = px(t.style.card_radius);
    let border = live_border();
    let accent = live_accent();
    let el = el.rounded(radius);
    match t.style.card_style {
        CardStyle::Flat => el.border_1().border_color(border).bg(t.surface),
        CardStyle::Elevated => el
            .border_1()
            .border_color(border)
            .bg(t.surface)
            .shadow(vec![
                BoxShadow {
                    color: t.shadow.opacity(if dark() { 0.42 } else { 0.18 }),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(14.),
                    spread_radius: px(0.),
                },
                BoxShadow {
                    color: t.shadow.opacity(if dark() { 0.2 } else { 0.08 }),
                    offset: point(px(0.), px(1.)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                },
            ]),
        CardStyle::Brutal => el
            .border_1()
            .border_color(t.control)
            .bg(t.surface)
            .shadow(vec![BoxShadow {
                color: t.shadow,
                offset: point(px(3.), px(3.)),
                blur_radius: px(0.),
                spread_radius: px(0.),
            }]),
        CardStyle::Glow => {
            let top = rgb_to_hsla(
                hsla_to_rgb(t.surface)
                    .mix_srgb(hsla_to_rgb(accent), if dark() { 0.07 } else { 0.04 }),
                t.surface.a,
            );
            el.border_1()
                .border_color(border)
                .bg(linear_gradient(
                    180.0,
                    linear_color_stop(top, 0.0),
                    linear_color_stop(t.surface, 0.45),
                ))
                .shadow(vec![BoxShadow {
                    color: accent.opacity(if dark() { 0.14 } else { 0.08 }),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(14.),
                    spread_radius: px(0.),
                }])
        }
        CardStyle::Glass => el
            .border_1()
            .border_color(t.control)
            .bg(linear_gradient(
                180.0,
                linear_color_stop(t.raised, 0.0),
                linear_color_stop(t.surface, 1.0),
            ))
            .shadow(vec![BoxShadow {
                color: t.shadow.opacity(if dark() { 0.35 } else { 0.12 }),
                offset: point(px(0.), px(3.)),
                blur_radius: px(10.),
                spread_radius: px(0.),
            }]),
    }
}

#[derive(Clone, Copy)]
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
    /// Shadow under raised surfaces (and cards in elevated/brutal styles).
    pub shadow: Hsla,
    /// Geometry, typography, dot-matrix and texture settings.
    pub style: ThemeStyle,
    /// Data-color harmonization, spark color, custom ramps and category overrides.
    pub data: DataPalette,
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
pub const ACCENT: Hsla = Hsla {
    h: 200.0 / 360.0,
    s: 0.975,
    l: 0.394,
    a: 1.0,
};

pub static DARK_PALETTE: Palette = Palette {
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
    style: ThemeStyle::DARK_DEFAULT,
    data: DataPalette::DEFAULT,
};

pub static LIGHT_PALETTE: Palette = Palette {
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
    style: ThemeStyle::LIGHT_DEFAULT,
    data: DataPalette::DEFAULT,
};

/// Convert GPUI `Hsla` to `Rgb`.
pub fn hsla_to_rgb(c: Hsla) -> Rgb {
    let c = Rgba::from(c);
    Rgb {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

/// Convert `Rgb` + alpha to GPUI `Hsla`.
pub fn rgb_to_hsla(c: Rgb, a: f32) -> Hsla {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a,
    }
    .into()
}

#[inline]
fn same_ramp(a: Ramp, b: Ramp) -> bool {
    std::ptr::eq(a.as_ptr(), b.as_ptr()) || a == b
}

/// Look up whether the active palette has an explicit custom ramp for `stock`.
pub fn custom_ramp(stock: Ramp) -> Option<Ramp> {
    let d = &p().data;
    if same_ramp(stock, ramp::CPU) {
        d.cpu
    } else if same_ramp(stock, ramp::TEMP) {
        d.temp
    } else if same_ramp(stock, ramp::MEM) {
        d.mem
    } else if same_ramp(stock, ramp::GPU) {
        d.gpu
    } else if same_ramp(stock, ramp::DISK) {
        d.disk
    } else if same_ramp(stock, ramp::DOWN) {
        d.down
    } else if same_ramp(stock, ramp::UP) {
        d.up
    } else if same_ramp(stock, ramp::AVAIL) {
        d.avail
    } else if same_ramp(stock, ramp::CACHED) {
        d.cached
    } else if same_ramp(stock, ramp::FREE) {
        d.free
    } else if same_ramp(stock, ramp::SWAP) {
        d.swap
    } else {
        None
    }
}

/// Resolve a metric ramp for the current palette: custom ramp if the theme defines one, otherwise `stock`.
/// The boolean indicates whether the returned ramp is an explicit theme override (so it bypasses `dataMode`).
pub fn resolve_ramp(stock: Ramp) -> (Ramp, bool) {
    match custom_ramp(stock) {
        Some(custom) => (custom, true),
        None => (stock, false),
    }
}

/// Evaluate a metric ramp at `value` for the current theme (honoring custom ramps and `dataMode`).
pub fn ramp_color(stock: Ramp, value: f32) -> Rgb {
    let (stops, is_custom) = resolve_ramp(stock);
    let c = ramp::at(stops, value);
    if is_custom { c } else { data(c) }
}

/// The network legend color for Download or Upload under the current theme.
pub fn network_mark(upload: bool) -> Rgb {
    let (stock_ramp, stock_mark) = if upload {
        (ramp::UP, ramp::theme::UP)
    } else {
        (ramp::DOWN, ramp::theme::DOWN)
    };
    if let Some(custom) = custom_ramp(stock_ramp) {
        ramp::at(custom, 0.55)
    } else {
        data(stock_mark)
    }
}

/// The spark highlight color for a dot of already-themed color `tone`.
pub fn spark_color(tone: Rgb) -> Rgb {
    let t = p();
    if let Some(explicit) = t.data.spark {
        return tone.mix_srgb(explicit, if dark() { 0.68 } else { 0.45 });
    }
    if dark() {
        tone.mix_srgb(hsla_to_rgb(t.fg), 0.7)
    } else {
        tone
    }
}

/// Transform a raw data color (ramp stop, category, status) for a given palette and darkness.
pub fn transform_data(c: Rgb, pal: &Palette, is_dark: bool) -> Rgb {
    // Explicit category substitutions bypass `dataMode` so the author gets exact category colors.
    if same_rgb(c, ramp::category::APPS)
        && let Some(ov) = pal.data.apps
    {
        return ov;
    }
    if same_rgb(c, ramp::category::COMPRESSED)
        && let Some(ov) = pal.data.compressed
    {
        return ov;
    }
    if same_rgb(c, ramp::category::FILES)
        && let Some(ov) = pal.data.files
    {
        return ov;
    }
    if same_rgb(c, ramp::category::KERNEL)
        && let Some(ov) = pal.data.kernel
    {
        return ov;
    }

    let accent = hsla_to_rgb(pal.accent);
    let (l, a, b) = ramp::oklab(c);
    let tint = pal.data.tint.clamp(0.0, 1.0);

    match pal.data.mode {
        DataMode::Default => {
            if is_dark {
                c
            } else {
                deepen_for_light(l, a, b)
            }
        }
        DataMode::Harmonized => {
            let (_, aa, ab) = ramp::oklab(accent);
            let k = tint * 0.42;
            let (na, nb) = (a + (aa - a) * k, b + (ab - b) * k);
            if is_dark {
                ramp::from_oklab_lab(l, na, nb)
            } else {
                deepen_for_light(l, na, nb)
            }
        }
        DataMode::Muted => {
            // Editorial / risograph ink feel: soften neon chroma and deepen into rich pigment on light.
            let sat = 1.0 - tint * 0.44;
            let (_, aa, ab) = ramp::oklab(accent);
            let (na, nb) = (a * sat + aa * 0.08 * tint, b * sat + ab * 0.08 * tint);
            if is_dark {
                let nl = (l * 0.92).clamp(0.32, 0.84);
                ramp::from_oklab_lab(nl, na, nb)
            } else {
                let nl = (l * 0.72).clamp(0.34, 0.62);
                ramp::from_oklab_lab(nl, na * 0.95, nb * 0.95)
            }
        }
        DataMode::Monochrome => {
            // Authentic CRT / E-Ink tonal mapping anchored on the palette's accent hue, with subtle
            // hue & luminance variation so categories remain distinct.
            let (_, aa, ab) = ramp::oklab(accent);
            let acc_angle = ab.atan2(aa);
            let acc_chroma = (aa * aa + ab * ab).sqrt().max(0.06);
            let src_angle = b.atan2(a);
            // Keep hue tightly inside the phosphor/monochrome family while preserving subtle contrast.
            let hue_spread = (1.0 - tint).max(0.08) * 0.65;
            let angle = acc_angle + src_angle.sin() * hue_spread;
            // Combine original luminance and hue-dependent offset so adjacent categories read apart.
            let tone = (l * 0.78 + (src_angle.cos() * 0.5 + 0.5) * 0.22).clamp(0.0, 1.0);
            if is_dark {
                let nl = 0.44 + tone * 0.46;
                // Highlights bloom gently toward crisp bright foreground like real phosphor.
                let chroma = acc_chroma * (1.05 - (nl - 0.55).max(0.0) * 0.75);
                ramp::from_oklab_lab(nl, angle.cos() * chroma, angle.sin() * chroma)
            } else {
                let nl = 0.26 + (1.0 - tone) * 0.40;
                let chroma = acc_chroma * 0.85;
                ramp::from_oklab_lab(nl, angle.cos() * chroma, angle.sin() * chroma)
            }
        }
        DataMode::Duotone => {
            // Cool hues gravitate toward `accent`; warm hues gravitate toward `secondary` (or `warning`).
            let secondary = pal
                .data
                .secondary
                .unwrap_or_else(|| hsla_to_rgb(pal.warning_fg));
            let warmth = ((a + 0.55 * b) / 0.16).clamp(-1.0, 1.0);
            let w = (warmth + 1.0) * 0.5;
            let target = accent.mix_oklab(secondary, w);
            let (_, ta, tb) = ramp::oklab(target);
            let (na, nb) = (a + (ta - a) * tint, b + (tb - b) * tint);
            if is_dark {
                let nl = l.clamp(0.42, 0.90);
                ramp::from_oklab_lab(nl, na, nb)
            } else {
                deepen_for_light(l, na, nb)
            }
        }
    }
}

#[inline]
fn same_rgb(a: Rgb, b: Rgb) -> bool {
    a.r.to_bits() == b.r.to_bits()
        && a.g.to_bits() == b.g.to_bits()
        && a.b.to_bits() == b.b.to_bits()
}

#[inline]
fn deepen_for_light(l: f32, a: f32, b: f32) -> Rgb {
    let l = (l * 0.86).min(0.72);
    ramp::from_oklab_lab(l, a * 1.08, b * 1.08)
}

/// A data color (a ramp stop, a category) for the current palette and canvas.
pub fn data(c: Rgb) -> Rgb {
    let pal = p();
    let is_dark = dark();
    if is_dark
        && pal.data.mode == DataMode::Default
        && pal.data.apps.is_none()
        && pal.data.compressed.is_none()
        && pal.data.files.is_none()
        && pal.data.kernel.is_none()
    {
        return c;
    }
    type Cache = [Option<(u64, [u32; 3], Rgb)>; 64];
    thread_local! {
        static CACHE: RefCell<Cache> = const { RefCell::new([None; 64]) };
    }
    let rev = (revision() << 1) | u64::from(is_dark);
    let key = [c.r.to_bits(), c.g.to_bits(), c.b.to_bits()];
    let slot =
        (key[0] ^ key[1].rotate_left(11) ^ key[2].rotate_left(22)).wrapping_mul(0x9e37_79b9) >> 26;
    CACHE.with_borrow_mut(|cache| {
        let entry = &mut cache[slot as usize];
        match entry {
            Some((r, k, out)) if *r == rev && *k == key => *out,
            _ => {
                let out = transform_data(c, pal, is_dark);
                *entry = Some((rev, key, out));
                out
            }
        }
    })
}

// Sizes. Two control heights, default radii, one spacing scale.

/// Buttons, icon buttons, title-bar controls, segmented toggles.
pub const CONTROL: Pixels = px(28.);
/// The search field.
pub const FIELD: Pixels = px(32.);
/// Tags on rows.
pub const TAG: Pixels = px(20.);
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
