//! Which folders count toward which category, on each platform and kind of drive (fix-storage's lists).
//! A root inside another root is measured on its own, so nothing is counted twice.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;

/// The folders to measure and their categories, for this platform. Roots that are not on the walked disk are
/// simply not found in the walk.
pub(super) fn roots(home: &Path, mount: &Path) -> Vec<Root> {
    let list = if MAC {
        mac_roots(home)
    } else if WINDOWS {
        windows_roots(mount)
    } else {
        linux_roots(home, mount)
    };
    // One root per folder: the last listed wins, so specific roots beat the general lists.
    let mut out: Vec<Root> = Vec::with_capacity(list.len());
    for r in list {
        out.retain(|o| o.path != r.path);
        out.push(r);
    }
    out
}

pub(super) fn mac_roots(home: &Path) -> Vec<Root> {
    let h = |p: &str| home.join(p);
    let mut v = vec![
        root("/Applications", APPS),
        root(h("Applications"), APPS),
        // Everything else apps keep: Application Support, Containers, Mail and so on.
        root(h("Library"), APPS),
        root(h("Library/Application Support"), APPS),
        root(h("Library/Containers"), APPS),
        root(h("Library/Group Containers"), APPS),
        root("/Library/Application Support", APPS),
        root(h("Library/Developer"), DEVELOPER),
        root(h("Library/Containers/com.docker.docker"), DEVELOPER),
    ];
    for d in [
        ".docker", ".cargo", ".rustup", "go", ".gradle", ".m2", ".nvm", ".pyenv", ".android",
        ".bun",
    ] {
        v.push(root(h(d), DEVELOPER));
    }
    v.extend([
        root("/opt/homebrew", DEVELOPER),
        root("/usr/local", DEVELOPER),
        root("/Library/Developer", DEVELOPER),
        root(h("Pictures"), PHOTOS),
        root(h("Movies"), MOVIES),
        root(h("Documents"), DOCUMENTS),
        root(h("Desktop"), DOCUMENTS),
        root(h("Downloads"), DOCUMENTS),
        root(h("Library/Mobile Documents"), DOCUMENTS),
        root(h("Library/CloudStorage"), DOCUMENTS),
        root("/Users/Shared", DOCUMENTS),
        // The rest of the home folder: project folders count as your files, dot-folders as developer tooling.
        Root {
            path: home.to_path_buf(),
            category: DOCUMENTS,
            hidden: Some(DEVELOPER),
        },
        root(h("Music"), MUSIC),
        root(h("Library/Caches"), CACHES),
        root(h(".cache"), CACHES),
        root(h(".npm"), CACHES),
        root(h("Library/Developer/Xcode/DerivedData"), CACHES),
        root(h("Library/Developer/CoreSimulator/Caches"), CACHES),
        root(h(".bun/install/cache"), CACHES),
        root(h(".gradle/caches"), CACHES),
        root(h(".Trash"), TRASH),
    ]);
    v
}

/// Tools that keep their files in a folder of the home folder; they count as Developer.
const DEV_FOLDERS: [&str; 37] = [
    ".docker",
    ".cargo",
    ".rustup",
    "go",
    ".gradle",
    ".m2",
    ".nvm",
    ".pyenv",
    ".android",
    "Android",
    ".bun",
    ".deno",
    ".vscode",
    ".vscode-server",
    ".cursor",
    ".ollama",
    ".lmstudio",
    ".conda",
    "miniconda3",
    "anaconda3",
    ".julia",
    ".ghcup",
    ".stack",
    ".opam",
    ".sdkman",
    ".dotnet",
    ".nuget",
    ".rbenv",
    ".gem",
    ".platformio",
    ".arduino15",
    ".espressif",
    ".vagrant.d",
    ".minikube",
    ".pub-cache",
    ".yarn",
    ".local/lib",
];

/// XDG base and user folders (~/.local/share, ~/Pictures…), honouring the environment and user-dirs.dirs.
struct Xdg {
    data: PathBuf,
    config: PathBuf,
    cache: PathBuf,
    desktop: PathBuf,
    downloads: PathBuf,
    documents: PathBuf,
    pictures: PathBuf,
    videos: PathBuf,
    music: PathBuf,
}

fn xdg(home: &Path) -> Xdg {
    let env = |name: &str, fallback: PathBuf| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or(fallback)
    };
    let config = env("XDG_CONFIG_HOME", home.join(".config"));
    let text = fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
    let user = |key: &str, name: &str| {
        text.lines()
            .filter_map(|line| {
                let rest = line.trim().strip_prefix("XDG_")?;
                let (k, v) = rest.split_once("_DIR=")?;
                (k == key).then(|| v.trim().trim_matches('"').to_string())
            })
            .next_back()
            .map(|v| match v.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(v),
            })
            // A folder set to the home folder itself is how a user folder is turned off.
            .filter(|p| p.is_absolute() && p != home)
            .unwrap_or_else(|| home.join(name))
    };
    Xdg {
        data: env("XDG_DATA_HOME", home.join(".local/share")),
        cache: env("XDG_CACHE_HOME", home.join(".cache")),
        desktop: user("DESKTOP", "Desktop"),
        downloads: user("DOWNLOAD", "Downloads"),
        documents: user("DOCUMENTS", "Documents"),
        pictures: user("PICTURES", "Pictures"),
        videos: user("VIDEOS", "Videos"),
        music: user("MUSIC", "Music"),
        config,
    }
}

pub(super) fn linux_roots(home: &Path, mount: &Path) -> Vec<Root> {
    let d = xdg(home);
    let h = |p: &str| home.join(p);
    let mut v = vec![
        root("/opt", APPS),
        root("/usr/local", APPS),
        root("/var/lib/flatpak", APPS),
        root("/var/lib/snapd", APPS),
        root(h("Applications"), APPS),
        root(h(".var/app"), APPS),
        root(d.data.join("flatpak"), APPS),
        // Everything else apps keep, each app's folder measured separately.
        root(&d.data, APPS),
        root(&d.config, APPS),
        root("/var/lib/docker", DEVELOPER),
        root("/var/lib/containers", DEVELOPER),
        root("/var/lib/libvirt", DEVELOPER),
        root("/home/linuxbrew/.linuxbrew", DEVELOPER),
        root(d.data.join("containers"), DEVELOPER),
        root(d.data.join("docker"), DEVELOPER),
    ];
    v.extend(DEV_FOLDERS.iter().map(|f| root(h(f), DEVELOPER)));
    v.extend([
        root(&d.pictures, PHOTOS),
        root(&d.videos, MOVIES),
        root(&d.documents, DOCUMENTS),
        root(&d.desktop, DOCUMENTS),
        root(&d.downloads, DOCUMENTS),
        // The rest of the home folder: project folders count as your files, dot-folders as app data.
        Root {
            path: home.to_path_buf(),
            category: DOCUMENTS,
            hidden: Some(APPS),
        },
        root(&d.music, MUSIC),
        root(&d.cache, CACHES),
        root(h(".npm"), CACHES),
        root(h(".bun/install/cache"), CACHES),
        root(h(".gradle/caches"), CACHES),
        root(d.data.join("Trash/files"), TRASH),
    ]);
    // Listed so System data shows where it is instead of one opaque number.
    for p in [
        "/usr",
        "/var",
        "/var/cache",
        "/var/log",
        "/var/lib",
        "/var/lib/systemd",
        "/etc",
        "/boot",
        "/root",
        "/nix",
        "/swapfile",
        "/swap",
        "/.snapshots",
        "/timeshift",
    ] {
        v.push(root(p, SYSTEM));
    }
    // Swap files in use, wherever they are.
    let swaps = fs::read_to_string("/proc/swaps").unwrap_or_default();
    for line in swaps.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.get(1) == Some(&"file") {
            v.push(root(f[0].replace("\\040", " "), SYSTEM));
        }
    }
    // The drive's own trash, where things removed from it go.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = fs::metadata("/proc/self") {
            let uid = meta.uid();
            v.push(root(mount.join(format!(".Trash-{uid}/files")), TRASH));
            v.push(root(mount.join(format!(".Trash/{uid}/files")), TRASH));
        }
    }
    // A drive that is not the system's own root: whatever else is on it counts as your files.
    if mount != Path::new("/") && !v.iter().any(|r| mount.starts_with(&r.path)) {
        v.insert(0, root(mount, DOCUMENTS));
    }
    v
}

/// `base` joined with a relative path written with either separator.
pub(super) fn under(base: &Path, rel: &str) -> PathBuf {
    rel.split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .fold(base.to_path_buf(), |p, part| p.join(part))
}

pub(super) fn windows_roots(top: &Path) -> Vec<Root> {
    let t = |p: &str| under(top, p);
    let mut v = vec![
        root(top, DOCUMENTS),
        root(t("Windows"), SYSTEM),
        root(t("pagefile.sys"), SYSTEM),
        root(t("hiberfil.sys"), SYSTEM),
        root(t("swapfile.sys"), SYSTEM),
        root(t("System Volume Information"), SYSTEM),
        root(t("Recovery"), SYSTEM),
        root(t("$WinREAgent"), SYSTEM),
        root(t("$Windows.~BT"), SYSTEM),
        root(t("$Windows.~WS"), SYSTEM),
        root(t("Program Files"), APPS),
        root(t("Program Files (x86)"), APPS),
        root(t("ProgramData"), APPS),
        root(t("Windows\\Temp"), CACHES),
        root(t("Windows\\SoftwareDistribution\\Download"), CACHES),
        root(t("$Recycle.Bin"), TRASH),
        root(t("Users"), DOCUMENTS),
    ];
    let users = fs::read_dir(t("Users")).into_iter().flatten().flatten();
    for e in users {
        let name = e.file_name().to_string_lossy().into_owned();
        let lower = name.to_lowercase();
        let skip = ["public", "default", "default user", "all users"].contains(&lower.as_str())
            || lower.starts_with("defaultuser");
        if skip || !e.file_type().is_ok_and(|f| f.is_dir()) {
            continue;
        }
        let u = |p: &str| under(&e.path(), p);
        v.extend([
            Root {
                path: e.path(),
                category: DOCUMENTS,
                hidden: Some(DEVELOPER),
            },
            root(u("AppData\\Local"), APPS),
            root(u("AppData\\Roaming"), APPS),
            root(u("AppData\\LocalLow"), APPS),
            root(u("AppData\\Local\\Temp"), CACHES),
            root(u("Pictures"), PHOTOS),
            root(u("Videos"), MOVIES),
            root(u("Music"), MUSIC),
        ]);
    }
    v
}

/// Another Linux install's root, seen from this one.
pub(super) fn other_linux_roots(top: &Path) -> Vec<Root> {
    vec![
        root(top, SYSTEM),
        root(top.join("usr"), SYSTEM),
        root(top.join("var"), SYSTEM),
        root(top.join("var/cache"), SYSTEM),
        root(top.join("var/log"), SYSTEM),
        root(top.join("var/lib"), SYSTEM),
        root(top.join("opt"), APPS),
        root(top.join("home"), DOCUMENTS),
        root(top.join("srv"), DOCUMENTS),
    ]
}

/// On a drive that is all yours, folder names at the top say what they hold.
pub(super) fn folder_kind(name: &str) -> Option<usize> {
    let n = name.to_lowercase();
    let any = |list: &[&str]| list.contains(&n.as_str());
    if any(&[
        "pictures",
        "photos",
        "images",
        "fotos",
        "bilder",
        "camera",
        "dcim",
        "screenshots",
    ]) {
        Some(PHOTOS)
    } else if any(&["videos", "movies", "films", "video", "recordings"]) {
        Some(MOVIES)
    } else if any(&["music", "audio", "songs", "podcasts"]) {
        Some(MUSIC)
    } else if any(&[
        "steamlibrary",
        "steam",
        "games",
        "lutris",
        "heroic",
        "epic games",
        "gog games",
    ]) {
        Some(APPS)
    } else {
        None
    }
}

/// A data drive: everything on it is your files, its top folders named for what they hold, its own trash.
pub(super) fn data_roots(home: &Path, top: &Path) -> Vec<Root> {
    let mut v = if !MAC && !WINDOWS {
        linux_roots(home, top)
    } else {
        Vec::new()
    };
    v.retain(|r| r.path.starts_with(top) && r.path != Path::new("/"));
    if !v.iter().any(|r| r.path == top) {
        v.insert(0, root(top, DOCUMENTS));
    }
    for e in fs::read_dir(top).into_iter().flatten().flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir())
            && let Some(kind) = folder_kind(&e.file_name().to_string_lossy())
        {
            v.push(root(e.path(), kind));
        }
    }
    if MAC {
        v.push(root(top.join(".Trashes"), TRASH));
    } else if WINDOWS {
        v.push(root(top.join("$Recycle.Bin"), TRASH));
    }
    v
}
