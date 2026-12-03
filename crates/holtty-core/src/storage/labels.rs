//! What an item on the disk probably is (junk, unused, system or yours) and why, from its name, where it
//! lives and when it was last used: fix-storage's labels.

use std::path::Path;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Yours,
    Junk,
    Unused,
    System,
}

impl Verdict {
    pub fn tag(self) -> Option<&'static str> {
        match self {
            Verdict::Yours => None,
            Verdict::Junk => Some("junk"),
            Verdict::Unused => Some("unused"),
            Verdict::System => Some("system"),
        }
    }
}

/// "3 days", "7 months", "2 years".
pub fn age(secs: u64) -> String {
    let days = secs / DAY;
    let unit = |n: u64, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
    if days < 1 {
        "today".into()
    } else if days < 30 {
        unit(days, "day")
    } else if days < 365 {
        unit(((days as f64 / 30.4) as u64).max(1), "month")
    } else {
        unit(days / 365, "year")
    }
}

/// "today", "3 days ago".
pub fn ago(secs: u64) -> String {
    match age(secs) {
        t if t == "today" => t,
        t => format!("{t} ago"),
    }
}

/// "3d", "7mo", "2y" for a column.
pub fn short_age(secs: u64) -> String {
    let days = secs / DAY;
    if days < 1 {
        "today".into()
    } else if days < 30 {
        format!("{days}d")
    } else if days < 365 {
        format!("{}mo", ((days as f64 / 30.4) as u64).max(1))
    } else {
        format!("{}y", days / 365)
    }
}

pub(super) const BUILD_CACHES: [&str; 13] = [
    ".next",
    ".nuxt",
    ".turbo",
    ".parcel-cache",
    ".svelte-kit",
    ".angular",
    ".expo",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".gradle",
    ".dart_tool",
];

/// What a piece of System data is, and how to shrink it when there is a way.
fn system_reason(path: &str) -> &'static str {
    let under = |p: &str| path == p || path.starts_with(&format!("{p}/"));
    let has = |p: &str| path.contains(&format!("/{p}/")) || path.ends_with(&format!("/{p}"));
    let lower = path.to_lowercase();
    if under("/var/cache/pacman") {
        "pacman's package downloads · sudo paccache -rk1 keeps one version"
    } else if under("/var/cache/apt") {
        "apt's package downloads · sudo apt clean"
    } else if under("/var/cache/dnf") || under("/var/cache/libdnf5") || under("/var/cache/yum") {
        "dnf's package downloads · sudo dnf clean all"
    } else if under("/var/cache/zypp") {
        "zypper's package downloads · sudo zypper clean"
    } else if under("/var/log/journal") {
        "systemd journal · sudo journalctl --vacuum-size=500M shrinks it"
    } else if under("/var/log") {
        "system logs"
    } else if under("/var/lib/systemd/coredump") {
        "crash dumps · coredumpctl lists them; safe to delete with sudo"
    } else if under("/var/tmp") {
        "temporary files · systemd-tmpfiles clears old ones"
    } else if under("/var/cache") {
        "system caches"
    } else if under("/usr") {
        "installed packages · remove ones you don't use with your package manager"
    } else if under("/nix") {
        "nix store · nix-collect-garbage -d frees old generations"
    } else if under("/boot") {
        "kernels and boot files · removing them can stop your computer from starting"
    } else if under("/swapfile")
        || under("/swap")
        || lower.ends_with("/swap")
        || lower.ends_with("/swapfile")
        || lower.ends_with("/swap.img")
        || lower.ends_with("/swapfile.img")
    {
        "swap file · the system uses it as extra memory"
    } else if under("/.snapshots") || under("/timeshift") {
        "snapshots · remove old ones with snapper or timeshift"
    } else if under("/etc") {
        "system settings"
    } else if lower.ends_with("hiberfil.sys") {
        "windows hibernation file · powercfg /h off in windows removes it"
    } else if lower.ends_with("pagefile.sys") {
        "windows page file · windows sizes it itself"
    } else if lower.ends_with("swapfile.sys") {
        "windows swap file"
    } else if lower.contains("system volume information") {
        "restore points · manage them in windows system protection"
    } else if lower.contains("windows\\winsxs") || lower.contains("windows/winsxs") {
        "windows component store · disk cleanup in windows shrinks it"
    } else if lower.contains("$windows.~bt") || lower.contains("$windows.~ws") {
        "leftovers from a windows upgrade · disk cleanup in windows removes them"
    } else if has("Windows")
        || has("Recovery")
        || has("$WinREAgent")
        || lower.ends_with(":\\windows")
    {
        "windows itself"
    } else if MAC {
        "managed by macOS"
    } else {
        "managed by the system"
    }
}

/// What an item probably is, from its name, where it lives and when it was last used, and why.
pub fn classify(item: &Item, category: usize, now: u64) -> (Verdict, String) {
    let path = item.path.to_string_lossy();
    let path = path.as_ref();
    if item.count > 0 {
        return match category {
            SYSTEM => (Verdict::System, system_reason(path).into()),
            TRASH => (Verdict::Junk, "already in the trash".into()),
            CACHES => (
                Verdict::Junk,
                "cache · apps rebuild it when they need it".into(),
            ),
            _ => (Verdict::Yours, String::new()),
        };
    }
    let name = item
        .path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let lower = name.to_lowercase();
    let ext = Path::new(&lower)
        .extension()
        .map_or_else(String::new, |e| format!(".{}", e.to_string_lossy()));
    let since = item.used.map(|u| now.saturating_sub(u.at));
    let verb = |u: Usage| {
        if u.opened {
            "not opened"
        } else {
            "not touched"
        }
    };
    let untouched = match (item.used, since) {
        (Some(u), Some(s)) if s > 30 * DAY => format!(" · {} in {}", verb(u), age(s)),
        _ => String::new(),
    };
    let j = |r: String| (Verdict::Junk, r);
    let u = |r: String| (Verdict::Unused, r);
    let s = |r: &str| (Verdict::System, r.to_string());
    let starts = |p: &str| path == p || path.starts_with(&format!("{p}/"));
    if category == SYSTEM {
        return s(system_reason(path));
    }
    if category == TRASH {
        return j("already in the trash".into());
    }
    if path.contains("/SoftwareDistribution/Download")
        || path.contains("\\SoftwareDistribution\\Download")
    {
        return j("windows update downloads · disk cleanup in windows clears them".into());
    }
    if category == CACHES {
        return j("cache · apps rebuild it when they need it".into());
    }
    // Things that rebuild themselves.
    if lower == "node_modules" {
        return j(format!("rebuilds with npm install{untouched}"));
    }
    if BUILD_CACHES.contains(&lower.as_str()) {
        return j(format!("build cache · rebuilds itself{untouched}"));
    }
    if lower == "pods" && item.dir {
        return j(format!("rebuilds with pod install{untouched}"));
    }
    if path.contains("/Xcode/DerivedData") {
        return j("xcode build products · rebuild on next build".into());
    }
    if path.contains("/iOS DeviceSupport/") || path.contains("/watchOS DeviceSupport/") {
        return j("debug symbols for one device os · xcode fetches them again".into());
    }
    if path.contains("/CoreSimulator/Caches") {
        return j("simulator cache".into());
    }
    if path.contains("/steamapps/shadercache") {
        return j("shader cache · steam rebuilds it".into());
    }
    if path.contains("/.var/app/") && path.ends_with("/cache") {
        return j("flatpak app cache · the app rebuilds it".into());
    }
    // Installers and leftovers.
    if [
        ".dmg", ".pkg", ".mpkg", ".iso", ".xip", ".deb", ".rpm", ".msi",
    ]
    .contains(&ext.as_str())
    {
        return j(format!("installer · not needed once installed{untouched}"));
    }
    // Probably not needed, but yours to decide.
    if ["target", "dist", "build", "out"].contains(&lower.as_str()) && item.dir {
        return u(format!("build output · rebuilds from source{untouched}"));
    }
    if [".venv", "venv", "env"].contains(&lower.as_str()) && item.dir {
        return u(format!(
            "python environment · recreate with pip install{untouched}"
        ));
    }
    if path.contains("/CoreSimulator/Devices/") {
        return u(format!("simulator device{untouched}"));
    }
    if path.contains("/Xcode/Archives/") {
        return u(format!("old app archive{untouched}"));
    }
    if path.contains("/MobileSync/Backup/") {
        return u(format!("iphone or ipad backup{untouched}"));
    }
    let archive =
        [".zip", ".tar", ".gz", ".tgz", ".rar", ".7z", ".bz2", ".xz"].contains(&ext.as_str());
    if archive && path.contains("/Downloads/") {
        return u(format!("downloaded archive{untouched}"));
    }
    let capture = [
        "screen recording",
        "screenshot",
        "cleanshot",
        "screen shot",
        "recording",
    ]
    .iter()
    .any(|p| lower.starts_with(p));
    if let Some(s) = since
        && capture
        && s > 14 * DAY
    {
        return u(format!("screen capture from {}", ago(s)));
    }
    if lower == "windows.old" && item.dir {
        return u("previous windows install · disk cleanup in windows removes it".into());
    }
    // Things a tool owns; deleting by hand breaks the tool.
    if lower == "docker.raw" || path.contains("/com.docker.docker/") {
        return s("docker's disk · shrink it with docker system prune");
    }
    if path.contains("/.ollama/models") {
        return s("local ai models · remove with ollama rm");
    }
    if starts("/opt/homebrew")
        || path.starts_with("/usr/local/Cellar")
        || path.starts_with("/home/linuxbrew/")
    {
        return s("homebrew manages this · brew cleanup removes old versions");
    }
    if starts("/var/lib/docker") || path.contains("/.local/share/docker") {
        return s("docker's images and volumes · shrink them with docker system prune");
    }
    if starts("/var/lib/containers") || path.contains("/.local/share/containers") {
        return s("podman's images · shrink them with podman system prune");
    }
    if starts("/var/lib/flatpak") || path.contains("/.local/share/flatpak") {
        return s("flatpak manages this · flatpak uninstall --unused removes leftovers");
    }
    if starts("/var/lib/snapd") {
        return s("snap manages this · snap remove --revision drops old versions");
    }
    if starts("/var/lib/libvirt") {
        return s("virtual machines · remove them in virt-manager");
    }
    if !MAC && !WINDOWS && (starts("/opt") || starts("/usr/local")) {
        return s("installed software · uninstall it with your package manager");
    }
    // Nothing about the name says junk; fall back to how long it has sat there.
    if let (Some(used), Some(s)) = (item.used, since) {
        if s > 365 * DAY
            || (s > 180 * DAY
                && (ext == ".app" || category == MOVIES || path.contains("/Downloads/")))
        {
            return u(format!("{} in {}", verb(used), age(s)));
        }
        let kind = if used.opened { "opened" } else { "changed" };
        return (Verdict::Yours, format!("{kind} {}", ago(s)));
    }
    (Verdict::Yours, String::new())
}
