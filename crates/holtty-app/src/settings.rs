//! What the app remembers between runs, in `settings.json` in the platform's settings folder. For now only
//! whether updates install themselves.

use std::fs;
use std::path::PathBuf;

pub struct Settings {
    /// Install a new version as soon as it is found (on by default).
    pub auto_update: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { auto_update: true }
    }
}

/// `~/Library/Application Support/Holtty` on macOS, `%APPDATA%\Holtty` on Windows, `~/.config/holtty`
/// elsewhere.
fn dir() -> Option<PathBuf> {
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

pub fn load() -> Settings {
    let saved = dir()
        .and_then(|d| fs::read_to_string(d.join("settings.json")).ok())
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    let mut s = Settings::default();
    if let Some(on) = saved.as_ref().and_then(|v| v["auto_update"].as_bool()) {
        s.auto_update = on;
    }
    s
}

/// Save the settings; a settings folder that cannot be written only means they are not kept.
pub fn save(s: &Settings) {
    let Some(dir) = dir() else { return };
    let json = serde_json::json!({ "auto_update": s.auto_update });
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(dir.join("settings.json"), format!("{json:#}\n"));
    }
}
