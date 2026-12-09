//! Color themes: the stock one (Holtty), five expressive built-ins, and the user's own, which are JSON files
//! in the themes folder. The format is described in `docs/themes.md`, which Holtty also writes into that
//! folder as `README.md`, so a person or an agent working there finds it next to the files.
//!
//! The chosen theme and appearance are kept in `settings.json`. The folder and that file are looked at once a
//! second, so a theme file saved (by hand or by an agent) or a theme switched in `settings.json` shows at once.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{FontWeight, Hsla, Rgba};
use holtty_core::ramp::{Ramp, Rgb};
use serde_json::{Map, Value};

use crate::theme::{
    self, Appearance, CardStyle, DARK_PALETTE, DataMode, DataPalette, DotShape, FontChoice,
    LIGHT_PALETTE, MeterStyle, Palette, Texture, ThemeStyle,
};

/// The format, written into the themes folder as its README.
pub const GUIDE: &str = include_str!("../../../docs/themes.md");

/// The theme a fresh install starts with, and the one used while the chosen one is missing or broken.
pub const STOCK: &str = "holtty";

/// The themes that ship with Holtty, in the order Settings shows them, after the stock one.
const BUILT_IN: [(&str, &str); 5] = [
    ("phosphor", include_str!("../themes/phosphor.json")),
    ("neon", include_str!("../themes/neon.json")),
    ("paper", include_str!("../themes/paper.json")),
    ("blueprint", include_str!("../themes/blueprint.json")),
    ("ember", include_str!("../themes/ember.json")),
];

/// How often the themes folder and `settings.json` are looked at for changes.
const CHECK: Duration = Duration::from_secs(1);

/// The color roles a theme can set, in the order the guide lists them.
pub const ROLES: [&str; 21] = [
    "canvas",
    "surface",
    "raised",
    "text",
    "textMuted",
    "textFaint",
    "border",
    "control",
    "controlBackground",
    "hover",
    "pressed",
    "selected",
    "track",
    "accent",
    "success",
    "warning",
    "error",
    "scrim",
    "shadow",
    "dot",
    // Not a color: listed so an error can name it with the rest.
    "dotGain",
];

const RAMP_KEYS: [&str; 11] = [
    "cpu", "temp", "mem", "gpu", "disk", "down", "up", "avail", "cached", "free", "swap",
];

const CATEGORY_KEYS: [&str; 4] = ["apps", "compressed", "files", "kernel"];

/// A theme's palettes. One of them may be missing: the other is then used in either appearance.
#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: Option<Palette>,
    pub light: Option<Palette>,
}

impl Theme {
    const STOCK: Theme = Theme {
        dark: Some(DARK_PALETTE),
        light: Some(LIGHT_PALETTE),
    };

    /// The palette shown for a window that wants dark (or not), and whether it is a dark palette.
    pub fn palette_with_mode(&self, want_dark: bool) -> (&Palette, bool) {
        theme::pick(self.dark.as_ref(), self.light.as_ref(), want_dark)
            .unwrap_or((&DARK_PALETTE, true))
    }

    /// The palette shown for a window that wants dark (or not).
    #[allow(dead_code)]
    pub fn palette(&self, want_dark: bool) -> &Palette {
        self.palette_with_mode(want_dark).0
    }
}

#[derive(Clone, PartialEq)]
pub enum Source {
    Stock,
    BuiltIn(&'static str),
    /// A file in the themes folder.
    File(PathBuf),
}

pub struct Entry {
    /// The file's name without `.json` for the user's themes: what `settings.json` names.
    pub id: String,
    pub name: String,
    pub source: Source,
    /// What is wrong with a theme file that cannot be used.
    pub theme: Result<Theme, String>,
}

impl Entry {
    pub fn custom(&self) -> bool {
        matches!(self.source, Source::File(_))
    }
}

/// The themes there are, the one chosen and the appearance.
pub struct Themes {
    pub entries: Vec<Entry>,
    /// As written in `settings.json`, even while no such theme can be used.
    pub chosen: String,
    pub appearance: Appearance,
    /// The outcome of the last thing done in Settings ("Copied…"), or an error.
    pub note: Option<(String, bool)>,
    stamp: u64,
    checked: Instant,
}

impl Themes {
    /// Read the settings and every theme, and put the chosen one in place.
    pub fn load() -> Self {
        write_guide();
        let mut t = Themes {
            entries: Vec::new(),
            chosen: STOCK.into(),
            appearance: Appearance::System,
            note: None,
            stamp: stamp(),
            checked: Instant::now(),
        };
        t.reload();
        t
    }

    /// Look at the folder and `settings.json` again, at most once a second. True when anything changed.
    pub fn poll(&mut self) -> bool {
        if self.checked.elapsed() < CHECK {
            return false;
        }
        self.checked = Instant::now();
        let now = stamp();
        if now == self.stamp {
            return false;
        }
        self.stamp = now;
        self.reload();
        true
    }

    fn reload(&mut self) {
        let settings = read_settings();
        if let Some(id) = settings.get("theme").and_then(Value::as_str) {
            self.chosen = id.to_string();
        }
        if let Some(a) = settings
            .get("appearance")
            .and_then(Value::as_str)
            .and_then(Appearance::of_key)
        {
            self.appearance = a;
        }
        self.entries = entries();
        self.install();
    }

    fn install(&self) {
        let theme = self.current().unwrap_or(Theme::STOCK);
        theme::install(theme.dark, theme.light, self.appearance);
    }

    /// The chosen theme, when it is there and can be used.
    pub fn current(&self) -> Option<Theme> {
        self.entry(&self.chosen)?.theme.as_ref().ok().copied()
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Why the chosen theme is not shown, when it is not.
    pub fn problem(&self) -> Option<String> {
        match self.entry(&self.chosen) {
            None => Some(format!(
                "There is no theme \u{201c}{}\u{201d}, so Holtty shows its own.",
                self.chosen
            )),
            Some(Entry { theme: Err(e), .. }) => Some(format!(
                "\u{201c}{}\u{201d} cannot be used, so Holtty shows its own: {e}",
                self.chosen
            )),
            Some(_) => None,
        }
    }

    pub fn choose(&mut self, id: &str) {
        self.chosen = id.to_string();
        self.note = None;
        self.install();
        self.save();
    }

    pub fn set_appearance(&mut self, a: Appearance) {
        self.appearance = a;
        self.install();
        self.save();
    }

    /// Write the choice to `settings.json`, keeping whatever else is in it.
    fn save(&mut self) {
        let mut settings = read_settings();
        settings.insert("theme".into(), Value::String(self.chosen.clone()));
        settings.insert(
            "appearance".into(),
            Value::String(self.appearance.key().into()),
        );
        let Some(path) = settings_file() else { return };
        let json = serde_json::to_string_pretty(&Value::Object(settings)).unwrap_or_default();
        if let Err(e) = write_atomic(&path, &json) {
            self.note = Some((format!("The settings could not be saved: {e}"), true));
        }
        // Saved by us: not a change to read back.
        self.stamp = stamp();
    }

    /// A new theme file that starts as a copy of the chosen theme, with every color and style written out;
    /// it becomes the chosen theme. Returns its path.
    pub fn new_from_current(&mut self) -> Option<PathBuf> {
        let dir = themes_dir()?;
        let current = self.entry(&self.chosen).filter(|e| e.theme.is_ok());
        let (name, theme) = current
            .map(|e| (e.name.clone(), e.theme.as_ref().ok().copied()))
            .unwrap_or_else(|| ("Holtty".into(), Some(Theme::STOCK)));
        let theme = theme.unwrap_or(Theme::STOCK);
        let base = format!("{}-custom", slug(&name));
        let id = (1..)
            .map(|n| {
                if n == 1 {
                    base.clone()
                } else {
                    format!("{base}-{n}")
                }
            })
            .find(|id| !dir.join(format!("{id}.json")).exists() && self.entry(id).is_none())?;
        let path = dir.join(format!("{id}.json"));
        let json = to_json(&format!("{name} (custom)"), &theme);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, json)) {
            self.note = Some((format!("The theme could not be written: {e}"), true));
            return None;
        }
        self.entries = entries();
        self.choose(&id);
        self.stamp = stamp();
        self.note = Some((
            format!(
                "Made {} from {name}. Edit it, and Holtty shows each change as soon as it is saved.",
                path.display()
            ),
            false,
        ));
        Some(path)
    }
}

/// What to paste to an agent (Claude Code, Codex…) to have it make a theme.
pub fn agent_prompt() -> String {
    let dir = themes_dir().map_or_else(|| "the themes folder".into(), |d| d.display().to_string());
    let settings =
        settings_file().map_or_else(|| "settings.json".into(), |d| d.display().to_string());
    format!(
        "Make a theme for Holtty, my system monitor app.\n\n\
         Holtty reads themes from JSON files in {dir}. Read {dir}/README.md first: it describes the format, \
         all color roles, the `style` block (dotShape, glow, meterStyle, radius, cardStyle, font, displayWeight, \
         canvasGradient, texture, reactive) and the `data` block (monochrome/duotone/muted/harmonized modes, \
         spark color, custom metric ramps and categories). Write the theme as a new .json file in that folder \
         (a short lowercase file name, like `night-harbor.json`). Holtty shows it in Settings as soon as the \
         file is saved, and if the file has a mistake it shows the error there, so check it parses as JSON. \
         Then switch Holtty to it: in {settings}, set \"theme\" to the file's name without .json, keeping the \
         other keys. Give it both a dark and a light palette unless a single mood fits better, and keep text \
         readable on its background (contrast of at least 4.5:1 for text and textMuted).\n\n\
         The theme should look like: "
    )
}

/// Where Holtty keeps its settings: `~/.config/holtty` on Linux (or `$XDG_CONFIG_HOME/holtty`),
/// `~/Library/Application Support/Holtty` on a Mac, `%APPDATA%\Holtty` on Windows. `HOLTTY_CONFIG_DIR`
/// overrides it.
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("HOLTTY_CONFIG_DIR").map(PathBuf::from)
        && dir.is_absolute()
    {
        return Some(dir);
    }
    let home = std::env::home_dir()?;
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Application Support/Holtty")
    } else if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map_or_else(|| home.join("AppData/Roaming"), PathBuf::from)
            .join("Holtty")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".config"))
            .join("holtty")
    })
}

pub fn themes_dir() -> Option<PathBuf> {
    Some(config_dir()?.join("themes"))
}

pub fn settings_file() -> Option<PathBuf> {
    Some(config_dir()?.join("settings.json"))
}

/// Keep the folder's README the guide of this version.
fn write_guide() {
    let Some(dir) = themes_dir() else { return };
    let path = dir.join("README.md");
    if std::fs::read_to_string(&path).is_ok_and(|s| s == GUIDE) {
        return;
    }
    let _ = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(path, GUIDE));
}

fn read_settings() -> Map<String, Value> {
    settings_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// The theme files in the folder.
fn theme_files() -> Vec<PathBuf> {
    let Some(dir) = themes_dir() else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json") && p.is_file())
        .collect();
    files.sort();
    files
}

/// What changes when a theme file or the settings change: their names, sizes and times.
fn stamp() -> u64 {
    let mut h = DefaultHasher::new();
    let mut look = |p: &Path| {
        p.hash(&mut h);
        if let Ok(m) = std::fs::metadata(p) {
            m.len().hash(&mut h);
            m.modified().ok().hash(&mut h);
        }
    };
    if let Some(s) = settings_file() {
        look(&s);
    }
    for f in theme_files() {
        look(&f);
    }
    h.finish()
}

/// Every theme: the stock one, the built-in ones, then the user's by name. A user's file named like a built-in
/// theme takes its place.
fn entries() -> Vec<Entry> {
    let mut custom: Vec<Entry> = theme_files()
        .into_iter()
        .filter_map(|path| {
            let id = path.file_stem()?.to_str()?.to_string();
            let read = std::fs::read_to_string(&path).map_err(|e| e.to_string());
            let parsed = read.and_then(|s| parse(&s));
            let name = match &parsed {
                Ok((name, _)) => name.clone().unwrap_or_else(|| id.clone()),
                Err(_) => id.clone(),
            };
            Some(Entry {
                id,
                name,
                source: Source::File(path),
                theme: parsed.map(|(_, t)| t),
            })
        })
        .collect();
    custom.sort_by_key(|e| e.name.to_lowercase());
    let mut list = vec![Entry {
        id: STOCK.into(),
        name: "Holtty".into(),
        source: Source::Stock,
        theme: Ok(Theme::STOCK),
    }];
    for (id, json) in BUILT_IN {
        let (name, theme) = parse(json).expect("built-in theme");
        list.push(Entry {
            id: id.into(),
            name: name.unwrap_or_else(|| id.into()),
            source: Source::BuiltIn(json),
            theme: Ok(theme),
        });
    }
    list.retain(|e| !custom.iter().any(|c| c.id == e.id));
    list.extend(custom);
    list
}

/// A theme file: its name, if it gives one, and its palettes.
pub fn parse(json: &str) -> Result<(Option<String>, Theme), String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("not valid JSON: {e}"))?;
    let obj = v
        .as_object()
        .ok_or("a theme is a JSON object, like {\"name\": …, \"dark\": {…}, \"light\": {…}}")?;
    for key in obj.keys() {
        if ![
            "name", "accent", "colors", "style", "data", "dark", "light", "$schema",
        ]
        .contains(&key.as_str())
        {
            return Err(format!(
                "unknown key \"{key}\" at the top: expected name, accent, colors, style, data, dark and light"
            ));
        }
    }
    let name = match obj.get("name") {
        None => None,
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Some(_) => return Err("\"name\" should be a non-empty string".into()),
    };
    let accent = obj.get("accent").map(|c| color(c, "accent")).transpose()?;
    let empty = Map::new();
    let shared_colors = match obj.get("colors") {
        None => &empty,
        Some(Value::Object(m)) => m,
        Some(_) => return Err("\"colors\" should be an object of role: \"#rrggbb\"".into()),
    };
    let shared_style = match obj.get("style") {
        None => None,
        Some(Value::Object(m)) => Some(m),
        Some(_) => return Err("\"style\" should be an object".into()),
    };
    let shared_data = match obj.get("data") {
        None => None,
        Some(Value::Object(m)) => Some(m),
        Some(_) => return Err("\"data\" should be an object".into()),
    };
    let dark = obj
        .get("dark")
        .map(|v| variant(v, true, accent, shared_colors, shared_style, shared_data))
        .transpose()?;
    let light = obj
        .get("light")
        .map(|v| variant(v, false, accent, shared_colors, shared_style, shared_data))
        .transpose()?;
    if dark.is_none() && light.is_none() {
        return Err("a theme needs a \"dark\" or a \"light\" palette, or both".into());
    }
    Ok((name, Theme { dark, light }))
}

/// One of a theme's palettes: derived from its canvas and accent (or the stock palette without a canvas),
/// then the shared colors/style/data and its own overrides on top.
fn variant(
    v: &Value,
    dark: bool,
    accent: Option<Hsla>,
    shared_colors: &Map<String, Value>,
    shared_style: Option<&Map<String, Value>>,
    shared_data: Option<&Map<String, Value>>,
) -> Result<Palette, String> {
    let at = if dark { "dark" } else { "light" };
    let obj = v
        .as_object()
        .ok_or_else(|| format!("\"{at}\" should be an object, like {{\"canvas\": \"#101010\"}}"))?;
    for key in obj.keys() {
        if !["canvas", "accent", "colors", "dotGain", "style", "data"].contains(&key.as_str()) {
            return Err(format!(
                "unknown key \"{key}\" in \"{at}\": expected canvas, accent, colors, dotGain, style and data"
            ));
        }
    }
    let mut p = match obj.get("canvas") {
        Some(c) => derive(dark, color(c, &format!("{at}.canvas"))?),
        None if dark => DARK_PALETTE,
        None => LIGHT_PALETTE,
    };
    let own_accent = obj
        .get("accent")
        .map(|c| color(c, &format!("{at}.accent")))
        .transpose()?;
    if let Some(a) = own_accent.or(accent) {
        p.accent = a;
    }
    apply(&mut p, shared_colors, "colors")?;
    match obj.get("colors") {
        None => {}
        Some(Value::Object(m)) => apply(&mut p, m, &format!("{at}.colors"))?,
        Some(_) => return Err(format!("\"{at}.colors\" should be an object")),
    }
    if let Some(g) = obj.get("dotGain") {
        p.dot_gain = g
            .as_f64()
            .filter(|g| (0.0..=4.0).contains(g))
            .ok_or_else(|| format!("\"{at}.dotGain\" should be a number from 0 to 4"))?
            as f32;
    }
    if let Some(m) = shared_style {
        apply_style(&mut p.style, m, "style")?;
    }
    match obj.get("style") {
        None => {}
        Some(Value::Object(m)) => apply_style(&mut p.style, m, &format!("{at}.style"))?,
        Some(_) => return Err(format!("\"{at}.style\" should be an object")),
    }
    if let Some(m) = shared_data {
        apply_data(&mut p.data, m, "data")?;
    }
    match obj.get("data") {
        None => {}
        Some(Value::Object(m)) => apply_data(&mut p.data, m, &format!("{at}.data"))?,
        Some(_) => return Err(format!("\"{at}.data\" should be an object")),
    }
    Ok(p)
}

/// Set the roles named in `colors`.
fn apply(p: &mut Palette, colors: &Map<String, Value>, at: &str) -> Result<(), String> {
    for (role, value) in colors {
        let c = color(value, &format!("{at}.{role}"))?;
        if role == "dot" {
            p.dot = rgb(c);
            continue;
        }
        let slot = match role.as_str() {
            "canvas" => &mut p.bg,
            "surface" => &mut p.surface,
            "raised" => &mut p.raised,
            "text" => &mut p.fg,
            "textMuted" => &mut p.muted,
            "textFaint" => &mut p.faint,
            "border" => &mut p.border,
            "control" => &mut p.control,
            "controlBackground" => &mut p.control_bg,
            "hover" => &mut p.hover,
            "pressed" => &mut p.pressed,
            "selected" => &mut p.selected,
            "track" => &mut p.track,
            "accent" => &mut p.accent,
            "success" => &mut p.success_fg,
            "warning" => &mut p.warning_fg,
            "error" => &mut p.error_fg,
            "scrim" => &mut p.scrim,
            "shadow" => &mut p.shadow,
            _ => {
                return Err(format!(
                    "unknown color role \"{role}\" in \"{at}\": the roles are {}",
                    ROLES[..ROLES.len() - 1].join(", ")
                ));
            }
        };
        *slot = c;
    }
    Ok(())
}

/// Apply `style` overrides (geometry, dot matrix, glow, typography, texture, reactive mode).
fn apply_style(s: &mut ThemeStyle, m: &Map<String, Value>, at: &str) -> Result<(), String> {
    for (key, value) in m {
        let field = format!("{at}.{key}");
        match key.as_str() {
            "dotShape" => {
                s.dot_shape = value.as_str().and_then(DotShape::of_key).ok_or_else(|| {
                    format!("\"{field}\" should be circle, square, rounded or diamond")
                })?;
            }
            "dotScale" => {
                s.dot_scale = num(value, 0.6, 1.4, &field)?;
            }
            "glow" => {
                s.glow = num(value, 0.0, 2.5, &field)?;
            }
            "meterStyle" => {
                s.meter_style = value
                    .as_str()
                    .and_then(MeterStyle::of_key)
                    .ok_or_else(|| format!("\"{field}\" should be bars, dots or solid"))?;
            }
            "radius" => {
                let (card, ctrl, tag) = match value.as_str() {
                    Some("sharp") => (2.0, 2.0, 1.0),
                    Some("crisp") => (6.0, 4.0, 3.0),
                    Some("round") => (12.0, 6.0, 4.0),
                    Some("soft") => (18.0, 10.0, 6.0),
                    _ => {
                        return Err(format!("\"{field}\" should be sharp, crisp, round or soft"));
                    }
                };
                s.card_radius = card;
                s.control_radius = ctrl;
                s.tag_radius = tag;
            }
            "cardRadius" => {
                s.card_radius = num(value, 0.0, 24.0, &field)?;
            }
            "controlRadius" => {
                s.control_radius = num(value, 0.0, 16.0, &field)?;
                s.tag_radius = (s.control_radius * 0.6).clamp(1.0, 8.0);
            }
            "cardStyle" => {
                s.card_style = value.as_str().and_then(CardStyle::of_key).ok_or_else(|| {
                    format!("\"{field}\" should be flat, elevated, brutal, glow or glass")
                })?;
            }
            "font" => {
                let name = value
                    .as_str()
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .ok_or_else(|| {
                        format!("\"{field}\" should be sans, mono, serif or a font family name")
                    })?;
                s.font = match name {
                    "sans" => FontChoice::Sans,
                    "mono" => FontChoice::Mono,
                    "serif" => FontChoice::Serif,
                    other => FontChoice::Custom(Box::leak(other.to_string().into_boxed_str())),
                };
            }
            "displayWeight" => {
                s.display_weight = match value.as_str() {
                    Some("light") => FontWeight::LIGHT,
                    Some("normal") => FontWeight::NORMAL,
                    Some("medium") => FontWeight::MEDIUM,
                    Some("semibold") => FontWeight::SEMIBOLD,
                    Some("bold") => FontWeight::BOLD,
                    _ => {
                        return Err(format!(
                            "\"{field}\" should be light, normal, medium, semibold or bold"
                        ));
                    }
                };
            }
            "canvasGradient" => {
                s.canvas_gradient = Some(color(value, &field)?);
            }
            "texture" => {
                s.texture = value.as_str().and_then(Texture::of_key).ok_or_else(|| {
                    format!("\"{field}\" should be none, scanlines, grid, dots or grain")
                })?;
            }
            "textureOpacity" => {
                s.texture_opacity = num(value, 0.0, 0.5, &field)?;
            }
            "reactive" => {
                s.reactive = value
                    .as_bool()
                    .ok_or_else(|| format!("\"{field}\" should be true or false"))?;
            }
            _ => {
                return Err(format!(
                    "unknown style key \"{key}\" in \"{at}\": expected dotShape, dotScale, glow, \
                     meterStyle, radius, cardRadius, controlRadius, cardStyle, font, displayWeight, \
                     canvasGradient, texture, textureOpacity and reactive"
                ));
            }
        }
    }
    Ok(())
}

/// Apply `data` overrides (harmony mode, secondary color, spark color, custom metric ramps, categories).
fn apply_data(d: &mut DataPalette, m: &Map<String, Value>, at: &str) -> Result<(), String> {
    let mut explicit_tint = false;
    for (key, value) in m {
        let field = format!("{at}.{key}");
        match key.as_str() {
            "mode" => {
                let mode = value.as_str().and_then(DataMode::of_key).ok_or_else(|| {
                    format!(
                        "\"{field}\" should be default, harmonized, muted, monochrome or duotone"
                    )
                })?;
                d.mode = mode;
                if !explicit_tint {
                    d.tint = mode.default_tint();
                }
            }
            "secondary" => {
                d.secondary = Some(rgb(color(value, &field)?));
            }
            "tint" => {
                d.tint = num(value, 0.0, 1.0, &field)?;
                explicit_tint = true;
            }
            "spark" => {
                d.spark = Some(rgb(color(value, &field)?));
            }
            "ramps" => {
                let obj = value.as_object().ok_or_else(|| {
                    format!("\"{field}\" should be an object of metric: [\"#rrggbb\", …]")
                })?;
                for (metric, stops_val) in obj {
                    let r_field = format!("{field}.{metric}");
                    let max = match metric.as_str() {
                        "temp" => 85.0,
                        "down" | "up" => 1.0,
                        k if RAMP_KEYS.contains(&k) => 100.0,
                        _ => {
                            return Err(format!(
                                "unknown ramp \"{metric}\" in \"{field}\": expected {}",
                                RAMP_KEYS.join(", ")
                            ));
                        }
                    };
                    let ramp = parse_ramp(stops_val, max, &r_field)?;
                    let slot = match metric.as_str() {
                        "cpu" => &mut d.cpu,
                        "temp" => &mut d.temp,
                        "mem" => &mut d.mem,
                        "gpu" => &mut d.gpu,
                        "disk" => &mut d.disk,
                        "down" => &mut d.down,
                        "up" => &mut d.up,
                        "avail" => &mut d.avail,
                        "cached" => &mut d.cached,
                        "free" => &mut d.free,
                        "swap" => &mut d.swap,
                        _ => unreachable!(),
                    };
                    *slot = Some(ramp);
                }
            }
            "categories" => {
                let obj = value.as_object().ok_or_else(|| {
                    format!("\"{field}\" should be an object of category: \"#rrggbb\"")
                })?;
                for (cat, col_val) in obj {
                    let c_field = format!("{field}.{cat}");
                    let c = rgb(color(col_val, &c_field)?);
                    match cat.as_str() {
                        "apps" => d.apps = Some(c),
                        "compressed" => d.compressed = Some(c),
                        "files" => d.files = Some(c),
                        "kernel" => d.kernel = Some(c),
                        _ => {
                            return Err(format!(
                                "unknown category \"{cat}\" in \"{field}\": expected {}",
                                CATEGORY_KEYS.join(", ")
                            ));
                        }
                    }
                }
            }
            _ => {
                return Err(format!(
                    "unknown data key \"{key}\" in \"{at}\": expected mode, secondary, tint, spark, ramps and categories"
                ));
            }
        }
    }
    Ok(())
}

fn parse_ramp(v: &Value, max: f32, at: &str) -> Result<Ramp, String> {
    let arr = v
        .as_array()
        .filter(|a| (2..=6).contains(&a.len()))
        .ok_or_else(|| format!("\"{at}\" should be an array of 2 to 6 colors"))?;
    let last = (arr.len() - 1) as f32;
    let mut stops = Vec::with_capacity(arr.len());
    for (i, item) in arr.iter().enumerate() {
        let c = rgb(color(item, &format!("{at}[{i}]"))?);
        stops.push(((i as f32 / last) * max, c));
    }
    Ok(Box::leak(stops.into_boxed_slice()))
}

fn num(v: &Value, min: f32, max: f32, at: &str) -> Result<f32, String> {
    v.as_f64()
        .map(|n| n as f32)
        .filter(|n| n.is_finite() && *n >= min && *n <= max)
        .ok_or_else(|| format!("\"{at}\" should be a number from {min} to {max}"))
}

/// A palette from a canvas: surfaces a step off it, and text mixed from it toward white (on dark) or black
/// (on light), so the greys take the canvas's tint. On a black or near-white canvas this gives the stock
/// palettes. Translucent roles (borders, hover, the scrim) and the status colors stay as in the stock ones.
fn derive(dark: bool, canvas: Hsla) -> Palette {
    let c = rgb(canvas);
    let mix = |to: u32, t: f32| hsla(c.mix_srgb(Rgb::hex(to), t));
    let (white, black) = (0xffffff, 0x000000);
    // The amounts are the stock palettes' steps: #000 gives #0a, #11, #ed, #a1 and #73; #fa gives #17, #66, #8a.
    if dark {
        let fg = mix(white, 0.93);
        Palette {
            bg: canvas,
            surface: mix(white, 0.04),
            raised: mix(white, 0.067),
            fg,
            muted: mix(white, 0.63),
            faint: mix(white, 0.45),
            dot: rgb(fg),
            ..DARK_PALETTE
        }
    } else {
        let fg = mix(black, 0.908);
        // Cards stay a little tinted on a tinted canvas, white on a grey one.
        let surface = mix(white, 0.8);
        Palette {
            bg: canvas,
            surface,
            raised: surface,
            fg,
            muted: mix(black, 0.592),
            faint: mix(black, 0.448),
            dot: rgb(fg),
            ..LIGHT_PALETTE
        }
    }
}

/// `"#rgb"`, `"#rrggbb"` or `"#rrggbbaa"`.
fn color(v: &Value, at: &str) -> Result<Hsla, String> {
    let bad = || format!("\"{at}\" should be a color like \"#1e90ff\" or \"#1e90ff80\"");
    let s = v.as_str().ok_or_else(bad)?.trim();
    let hex = s.strip_prefix('#').ok_or_else(bad)?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(bad());
    }
    let n = |s: &str| u8::from_str_radix(s, 16).map(f32::from).map_err(|_| bad());
    let (r, g, b, a) = match hex.len() {
        3 => {
            let d = |i: usize| n(&hex[i..=i]).map(|x| x * 17.);
            (d(0)?, d(1)?, d(2)?, 255.)
        }
        6 | 8 => (
            n(&hex[0..2])?,
            n(&hex[2..4])?,
            n(&hex[4..6])?,
            if hex.len() == 8 { n(&hex[6..8])? } else { 255. },
        ),
        _ => return Err(bad()),
    };
    Ok(Rgba {
        r: r / 255.,
        g: g / 255.,
        b: b / 255.,
        a: a / 255.,
    }
    .into())
}

fn rgb(c: Hsla) -> Rgb {
    let c = Rgba::from(c);
    Rgb {
        r: c.r,
        g: c.g,
        b: c.b,
    }
}

fn hsla(c: Rgb) -> Hsla {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: 1.,
    }
    .into()
}

/// `"#rrggbb"`, or `"#rrggbbaa"` when it is translucent.
fn hex(c: Hsla) -> String {
    let c = Rgba::from(c);
    let b = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
    if b(c.a) == 255 {
        format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b))
    } else {
        format!("#{:02x}{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b), b(c.a))
    }
}

fn weight_key(w: FontWeight) -> &'static str {
    if w == FontWeight::LIGHT {
        "light"
    } else if w == FontWeight::MEDIUM {
        "medium"
    } else if w == FontWeight::SEMIBOLD {
        "semibold"
    } else if w == FontWeight::BOLD {
        "bold"
    } else {
        "normal"
    }
}

/// A palette as a theme's `dark` or `light` object, with every role, style and data knob written out.
fn palette_json(p: &Palette) -> Value {
    let colors: [(&str, Hsla); 18] = [
        ("surface", p.surface),
        ("raised", p.raised),
        ("text", p.fg),
        ("textMuted", p.muted),
        ("textFaint", p.faint),
        ("border", p.border),
        ("control", p.control),
        ("controlBackground", p.control_bg),
        ("hover", p.hover),
        ("pressed", p.pressed),
        ("selected", p.selected),
        ("track", p.track),
        ("success", p.success_fg),
        ("warning", p.warning_fg),
        ("error", p.error_fg),
        ("scrim", p.scrim),
        ("shadow", p.shadow),
        ("dot", hsla(p.dot)),
    ];
    let mut style = Map::new();
    style.insert(
        "dotShape".into(),
        Value::String(p.style.dot_shape.key().into()),
    );
    style.insert("dotScale".into(), serde_json::json!(p.style.dot_scale));
    style.insert("glow".into(), serde_json::json!(p.style.glow));
    style.insert(
        "meterStyle".into(),
        Value::String(p.style.meter_style.key().into()),
    );
    style.insert("cardRadius".into(), serde_json::json!(p.style.card_radius));
    style.insert(
        "controlRadius".into(),
        serde_json::json!(p.style.control_radius),
    );
    style.insert(
        "cardStyle".into(),
        Value::String(p.style.card_style.key().into()),
    );
    style.insert("font".into(), Value::String(p.style.font.key().into()));
    style.insert(
        "displayWeight".into(),
        Value::String(weight_key(p.style.display_weight).into()),
    );
    if let Some(grad) = p.style.canvas_gradient {
        style.insert("canvasGradient".into(), Value::String(hex(grad)));
    }
    style.insert(
        "texture".into(),
        Value::String(p.style.texture.key().into()),
    );
    style.insert(
        "textureOpacity".into(),
        serde_json::json!(p.style.texture_opacity),
    );
    if p.style.reactive {
        style.insert("reactive".into(), Value::Bool(true));
    }

    let mut data = Map::new();
    data.insert("mode".into(), Value::String(p.data.mode.key().into()));
    if p.data.mode != DataMode::Default {
        data.insert("tint".into(), serde_json::json!(p.data.tint));
    }
    if let Some(sec) = p.data.secondary {
        data.insert("secondary".into(), Value::String(hex(hsla(sec))));
    }
    if let Some(sp) = p.data.spark {
        data.insert("spark".into(), Value::String(hex(hsla(sp))));
    }
    let mut ramps = Map::new();
    for (k, r) in [
        ("cpu", p.data.cpu),
        ("temp", p.data.temp),
        ("mem", p.data.mem),
        ("gpu", p.data.gpu),
        ("disk", p.data.disk),
        ("down", p.data.down),
        ("up", p.data.up),
        ("avail", p.data.avail),
        ("cached", p.data.cached),
        ("free", p.data.free),
        ("swap", p.data.swap),
    ] {
        if let Some(stops) = r {
            ramps.insert(
                k.into(),
                Value::Array(
                    stops
                        .iter()
                        .map(|(_, c)| Value::String(hex(hsla(*c))))
                        .collect(),
                ),
            );
        }
    }
    if !ramps.is_empty() {
        data.insert("ramps".into(), Value::Object(ramps));
    }
    let mut cats = Map::new();
    for (k, c) in [
        ("apps", p.data.apps),
        ("compressed", p.data.compressed),
        ("files", p.data.files),
        ("kernel", p.data.kernel),
    ] {
        if let Some(c) = c {
            cats.insert(k.into(), Value::String(hex(hsla(c))));
        }
    }
    if !cats.is_empty() {
        data.insert("categories".into(), Value::Object(cats));
    }

    let mut m = Map::new();
    m.insert("canvas".into(), Value::String(hex(p.bg)));
    m.insert("accent".into(), Value::String(hex(p.accent)));
    m.insert(
        "colors".into(),
        Value::Object(
            colors
                .iter()
                .map(|(k, c)| ((*k).to_string(), Value::String(hex(*c))))
                .collect(),
        ),
    );
    m.insert("dotGain".into(), serde_json::json!(p.dot_gain));
    m.insert("style".into(), Value::Object(style));
    m.insert("data".into(), Value::Object(data));
    Value::Object(m)
}

fn to_json(name: &str, theme: &Theme) -> String {
    let mut m = Map::new();
    m.insert("name".into(), Value::String(name.into()));
    if let Some(d) = &theme.dark {
        m.insert("dark".into(), palette_json(d));
    }
    if let Some(l) = &theme.light {
        m.insert("light".into(), palette_json(l));
    }
    serde_json::to_string_pretty(&Value::Object(m)).unwrap_or_default() + "\n"
}

/// "Ocean Night" → "ocean-night".
fn slug(name: &str) -> String {
    let s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let s = s
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() { "theme".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_themes_parse() {
        for (id, json) in BUILT_IN {
            assert!(parse(json).is_ok(), "{id}: {:?}", parse(json).err());
        }
    }

    #[test]
    fn derived_from_black_is_the_stock_dark_palette() {
        let p = derive(true, hsla(Rgb::hex(0x000000)));
        assert_eq!(hex(p.surface), hex(DARK_PALETTE.surface));
        assert_eq!(hex(p.raised), hex(DARK_PALETTE.raised));
        assert_eq!(hex(p.fg), hex(DARK_PALETTE.fg));
        assert_eq!(hex(p.muted), hex(DARK_PALETTE.muted));
        assert_eq!(hex(p.faint), hex(DARK_PALETTE.faint));
        let l = derive(false, hsla(Rgb::hex(0xfafafa)));
        assert_eq!(hex(l.fg), hex(LIGHT_PALETTE.fg));
        assert_eq!(hex(l.muted), hex(LIGHT_PALETTE.muted));
        assert_eq!(hex(l.faint), hex(LIGHT_PALETTE.faint));
    }

    #[test]
    fn errors_name_the_place() {
        let e = parse(r##"{"dark": {"colors": {"txt": "#fff"}}}"##)
            .err()
            .unwrap();
        assert!(e.contains("\"txt\"") && e.contains("dark.colors"), "{e}");
        let e = parse(r##"{"light": {"canvas": "blue"}}"##).err().unwrap();
        assert!(e.contains("light.canvas"), "{e}");
        let e = parse(r##"{"dark": {"style": {"dotShape": "triangle"}}}"##)
            .err()
            .unwrap();
        assert!(e.contains("dark.style.dotShape"), "{e}");
        let e = parse(r##"{"dark": {"data": {"ramps": {"cpu": ["#fff"]}}}}"##)
            .err()
            .unwrap();
        assert!(e.contains("dark.data.ramps.cpu"), "{e}");
        assert!(parse("{}").is_err());
    }

    #[test]
    fn one_palette_serves_both() {
        let (_, t) = parse(r##"{"dark": {"canvas": "#101820", "accent": "#f80"}}"##).unwrap();
        assert!(t.light.is_none());
        assert_eq!(hex(t.palette(false).accent), "#ff8800");
    }

    #[test]
    fn style_and_data_parse_and_round_trip() {
        let src = r##"{
            "name": "CRT",
            "style": {
                "dotShape": "square",
                "dotScale": 1.15,
                "glow": 1.8,
                "meterStyle": "dots",
                "radius": "sharp",
                "cardStyle": "glow",
                "font": "mono",
                "displayWeight": "semibold",
                "texture": "scanlines",
                "reactive": true
            },
            "data": {
                "mode": "monochrome",
                "spark": "#e0ffe8",
                "ramps": { "cpu": ["#14532d", "#39ff88", "#d8ffe6"] },
                "categories": { "apps": "#39ff88" }
            },
            "dark": { "canvas": "#020603", "accent": "#39ff88" }
        }"##;
        let (_, t) = parse(src).unwrap();
        let d = t.dark.unwrap();
        assert_eq!(d.style.dot_shape, DotShape::Square);
        assert_eq!(d.style.meter_style, MeterStyle::Dots);
        assert_eq!(d.style.card_radius, 2.0);
        assert_eq!(d.style.card_style, CardStyle::Glow);
        assert_eq!(d.style.font, FontChoice::Mono);
        assert_eq!(d.style.texture, Texture::Scanlines);
        assert!(d.style.reactive);
        assert_eq!(d.data.mode, DataMode::Monochrome);
        assert!(d.data.cpu.is_some());
        assert!(d.data.apps.is_some());

        let written = to_json("CRT (custom)", &t);
        let (_, t2) = parse(&written).unwrap();
        let d2 = t2.dark.unwrap();
        assert_eq!(d2.style.dot_shape, DotShape::Square);
        assert_eq!(d2.style.texture, Texture::Scanlines);
        assert_eq!(d2.data.mode, DataMode::Monochrome);
        assert!(d2.data.cpu.is_some());
    }

    #[test]
    fn written_themes_read_back_the_same() {
        let json = to_json("Holtty (custom)", &Theme::STOCK);
        let (name, t) = parse(&json).unwrap();
        assert_eq!(name.as_deref(), Some("Holtty (custom)"));
        let (a, b) = (t.dark.unwrap(), DARK_PALETTE);
        for (x, y) in [
            (a.bg, b.bg),
            (a.muted, b.muted),
            (a.border, b.border),
            (a.accent, b.accent),
        ] {
            assert_eq!(hex(x), hex(y));
        }
    }
}
