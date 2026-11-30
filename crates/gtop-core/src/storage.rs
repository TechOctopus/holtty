//! What fills the drive, by category, for the Disk page and the Storage card: Apps, Developer, Photos, Videos,
//! Documents, Music, System data, Caches and Trash, with the biggest folders of each, a label for what each one
//! probably is, and where the space inside a folder actually is ("mostly in …").
//!
//! The categories, the folders that count toward each and the labels follow fix-storage
//! (github.com/govijr/fix-storage, MIT), as the Brainhome dashboard's Disk page does. The sizes come from one
//! walk of the disk (`du::scan`); whatever the disk reports as used beyond what the walk measured counts as
//! System data (the system itself, snapshots, and folders gtop may not read).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::du::Tree;
use crate::ramp::Rgb;

pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub color: Rgb,
    pub blurb: &'static str,
}

pub const APPS: usize = 0;
pub const DEVELOPER: usize = 1;
pub const PHOTOS: usize = 2;
pub const MOVIES: usize = 3;
pub const DOCUMENTS: usize = 4;
pub const MUSIC: usize = 5;
pub const SYSTEM: usize = 6;
pub const CACHES: usize = 7;
pub const TRASH: usize = 8;

const MAC: bool = cfg!(target_os = "macos");
const WINDOWS: bool = cfg!(target_os = "windows");

/// In the order of the bar's segments and of the list.
pub static CATEGORIES: [Category; 9] = [
    Category {
        id: "apps",
        name: "Apps",
        color: Rgb::hex(0x3b82f6),
        blurb: if MAC || WINDOWS {
            "Applications and the data they keep."
        } else {
            "Applications and the data they keep: /opt, Flatpak, Snap, ~/.local/share, ~/.config."
        },
    },
    Category {
        id: "developer",
        name: "Developer",
        color: Rgb::hex(0x22c55e),
        blurb: "Toolchains, SDKs, simulators, containers and tool folders.",
    },
    Category {
        id: "photos",
        name: "Photos",
        color: Rgb::hex(0xec4899),
        blurb: "Your pictures and photo libraries.",
    },
    Category {
        id: "movies",
        name: if MAC { "Movies" } else { "Videos" },
        color: Rgb::hex(0x8b5cf6),
        blurb: "Your videos and video projects.",
    },
    Category {
        id: "documents",
        name: "Documents",
        color: Rgb::hex(0x22d3ee),
        blurb: if MAC {
            "Documents, Desktop, Downloads and other folders in your home."
        } else {
            "Documents, Desktop, Downloads, other folders in your home, and loose files on other drives."
        },
    },
    Category {
        id: "music",
        name: "Music",
        color: Rgb::hex(0xeab308),
        blurb: "Your music and audio projects.",
    },
    Category {
        id: "system",
        name: "System data",
        color: Rgb::hex(0x9ca3af),
        blurb: if MAC {
            "macOS, logs, snapshots and anything this scan cannot read. The system manages these."
        } else if WINDOWS {
            "Windows, the page file, restore points and anything this scan cannot read. Windows manages these."
        } else {
            "The system, packages, logs, swap, snapshots and anything this scan cannot read. Your package manager handles these."
        },
    },
    Category {
        id: "caches",
        name: "Caches",
        color: Rgb::hex(0xf97316),
        blurb: "Apps and tools rebuild these when they need them.",
    },
    Category {
        id: "trash",
        name: "Trash",
        color: Rgb::hex(0xef4444),
        blurb: "Things you have already deleted.",
    },
];

/// Biggest folders kept per category.
const KEEP: usize = 300;
/// Folders per category whose "mostly in" is worked out and saved with the scan.
const CULPRITS: usize = 8;
/// A child holding at least this share of its parent is "where the space is".
const DOMINANT: f64 = 0.5;
const DEPTH: usize = 12;
const DAY: u64 = 86_400;

/// A folder the scan measures, and the category it counts toward. A root inside another root is measured on
/// its own and left out of the outer one, so nothing counts twice. In `hidden`'s category go the dot-folders
/// directly inside (the home folder's ~/.mozilla, ~/.vscode…).
#[derive(Clone, Debug)]
pub struct Root {
    pub path: PathBuf,
    pub category: usize,
    pub hidden: Option<usize>,
}

fn root(path: impl Into<PathBuf>, category: usize) -> Root {
    Root {
        path: path.into(),
        category,
        hidden: None,
    }
}

/// Where a scan of the disk mounted at `mount` walks, and how its paths read. On a Mac the user's files are
/// on the Data volume, which the system shows at / through firmlinks: the walk goes there and the paths are
/// shown as the user knows them (/Users/…).
#[derive(Clone, Debug)]
pub struct Layout {
    /// The folder the walk starts in.
    pub top: PathBuf,
    pub home: PathBuf,
    /// Prepended to a shown path to find it in the walk (macOS: /System/Volumes/Data).
    pub prefix: Option<PathBuf>,
    pub roots: Vec<Root>,
    /// Why nothing may be removed from this drive (another system's, a boot partition, read-only).
    pub look_only: Option<String>,
}

impl Layout {
    pub fn new(mount: &Path) -> Self {
        let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let data = Path::new("/System/Volumes/Data");
        let prefix = (MAC && mount == Path::new("/") && data.is_dir()).then(|| data.to_path_buf());
        let top = prefix.clone().unwrap_or_else(|| mount.to_path_buf());
        let roots = roots(&home, mount);
        Layout {
            top,
            home,
            prefix,
            roots,
            look_only: None,
        }
    }

    /// What to measure on a drive from the drive list, by what kind of drive it is.
    pub fn for_drive(drive: &crate::drives::Drive) -> Self {
        use crate::drives::Kind;
        let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        let top = drive.top.clone();
        let mut layout = match drive.kind {
            Kind::Main => Layout::new(Path::new(&drive.mount)),
            kind => {
                let roots = match kind {
                    Kind::Windows => windows_roots(&top),
                    Kind::Linux => other_linux_roots(&top),
                    Kind::Boot => vec![root(&top, SYSTEM)],
                    _ => data_roots(&home, &top),
                };
                let mut unique: Vec<Root> = Vec::with_capacity(roots.len());
                for r in roots {
                    unique.retain(|o| o.path != r.path);
                    unique.push(r);
                }
                Layout {
                    top,
                    home,
                    prefix: None,
                    roots: unique,
                    look_only: None,
                }
            }
        };
        layout.look_only = drive.look_only();
        layout
    }

    /// Where a shown path is in the walk.
    pub fn walked(&self, shown: &Path) -> PathBuf {
        match &self.prefix {
            Some(p) => p.join(shown.strip_prefix("/").unwrap_or(shown)),
            None => shown.to_path_buf(),
        }
    }

    /// How a path in the walk is shown.
    pub fn shown(&self, walked: &Path) -> PathBuf {
        match self
            .prefix
            .as_ref()
            .and_then(|p| walked.strip_prefix(p).ok())
        {
            Some(rest) => Path::new("/").join(rest),
            None => walked.to_path_buf(),
        }
    }

    /// "~/Developer" for a folder in the home folder.
    pub fn tilde(&self, shown: &Path) -> String {
        match shown.strip_prefix(&self.home) {
            Ok(rest) if self.home != Path::new("/") => {
                if rest.as_os_str().is_empty() {
                    "~".into()
                } else {
                    format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
                }
            }
            _ => shown.display().to_string(),
        }
    }
}

/// The folders to measure and their categories, for this platform. Roots that are not on the walked disk are
/// simply not found in the walk.
fn roots(home: &Path, mount: &Path) -> Vec<Root> {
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

fn mac_roots(home: &Path) -> Vec<Root> {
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

fn linux_roots(home: &Path, mount: &Path) -> Vec<Root> {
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
fn under(base: &Path, rel: &str) -> PathBuf {
    rel.split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .fold(base.to_path_buf(), |p, part| p.join(part))
}

fn windows_roots(top: &Path) -> Vec<Root> {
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
fn other_linux_roots(top: &Path) -> Vec<Root> {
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
fn folder_kind(name: &str) -> Option<usize> {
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
fn data_roots(home: &Path, top: &Path) -> Vec<Root> {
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

/* ---------- The measured split ---------- */

/// When something was last opened or changed, seconds since 1970.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub at: u64,
    pub opened: bool,
}

/// A folder or file inside another, on the way to where the space is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub path: PathBuf,
    pub size: u64,
    pub dir: bool,
}

/// Where the space inside a folder is: the chain of folders that each hold most of the one above (and a single
/// big file at the bottom, when there is one), or else the three biggest things in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Culprit {
    pub chain: Vec<Part>,
    pub top: Vec<Part>,
}

/// One of the biggest folders or files of a category, as shown in its list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// As the user knows it (/Users/…, not /System/Volumes/Data/Users/… on a Mac).
    pub path: PathBuf,
    pub size: u64,
    pub dir: bool,
    /// For the smaller files of a folder, summed: how many (`path` is their folder).
    #[serde(default)]
    pub count: u64,
    #[serde(default)]
    pub used: Option<Usage>,
    #[serde(default)]
    pub culprit: Option<Culprit>,
}

/// A finished scan of a disk by category; saved, so the page and the Storage card have it at the next start.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Summary {
    pub version: u32,
    pub mount: String,
    /// When the scan finished, seconds since 1970.
    pub at: u64,
    pub took: f32,
    pub total: u64,
    pub used: u64,
    pub available: u64,
    /// What the walk found; the rest of the used space counts as System data.
    pub measured: u64,
    pub files: u64,
    /// Per category, in `CATEGORIES` order.
    pub sizes: Vec<u64>,
    pub items: Vec<Vec<Item>>,
    /// Folders that could not be read (they count as System data).
    pub blocked: u64,
}

impl Summary {
    pub const VERSION: u32 = 1;

    pub fn size(&self, category: usize) -> u64 {
        self.sizes.get(category).copied().unwrap_or(0)
    }

    pub fn items(&self, category: usize) -> &[Item] {
        self.items.get(category).map_or(&[], Vec::as_slice)
    }

    /// The categories with something in them, for a fill.
    pub fn segments(&self) -> Vec<crate::matrix::Segment> {
        CATEGORIES
            .iter()
            .enumerate()
            .filter(|(i, _)| self.size(*i) > 0)
            .map(|(i, c)| crate::matrix::Segment {
                name: c.name.to_string(),
                size: self.size(i) as f64,
                color: c.color,
            })
            .collect()
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Split a walk of the disk into categories. `total`, `used` and `available` are the disk's own figures.
pub fn split(
    tree: &Tree,
    layout: &Layout,
    mount: &str,
    space: (u64, u64, u64),
    files: u64,
) -> Summary {
    let (total, used, available) = space;
    let roots: Vec<Root> = layout
        .roots
        .iter()
        .map(|r| Root {
            path: layout.walked(&r.path),
            ..r.clone()
        })
        .collect();
    let paths: HashSet<&Path> = roots.iter().map(|r| r.path.as_path()).collect();
    let mut s = Splitter {
        tree,
        layout,
        roots: &roots,
        paths,
        sizes: vec![0; CATEGORIES.len()],
        items: vec![Vec::new(); CATEGORIES.len()],
        blocked: 0,
    };
    let mut order: Vec<&Root> = roots.iter().collect();
    order.sort_by_key(|r| r.category);
    for r in order {
        match tree.find(&r.path) {
            Some(node) => {
                if tree.nodes[node].unreadable && r.category != SYSTEM {
                    s.blocked += 1;
                }
                s.expand(node, &r.path, r.category, r.hidden);
            }
            // A root can be a single file, like a swap file.
            None => {
                let (Some(parent), Some(name)) = (r.path.parent(), r.path.file_name()) else {
                    continue;
                };
                let Some(p) = tree.find(parent) else { continue };
                if let Some((_, size)) = tree.nodes[p].files.iter().find(|f| *f.0 == *name) {
                    s.add(r.category, r.path.clone(), *size, None, false, 0);
                }
            }
        }
    }
    let Splitter {
        mut sizes,
        items,
        blocked,
        ..
    } = s;
    let measured: u64 = sizes.iter().sum();
    sizes[SYSTEM] += used.saturating_sub(measured);
    let items = items
        .into_iter()
        .map(|mut list| {
            list.sort_by_key(|(i, _)| std::cmp::Reverse(i.size));
            list.truncate(KEEP);
            let mut culprits = 0;
            list.into_iter()
                .map(|(mut item, node)| {
                    if let Some(n) = node
                        && culprits < CULPRITS
                    {
                        culprits += 1;
                        item.culprit = Some(culprit(tree, n, &item.path));
                    }
                    if item.count == 0 {
                        item.used = usage(&layout.walked(&item.path));
                    }
                    item
                })
                .collect()
        })
        .collect();
    Summary {
        version: Summary::VERSION,
        mount: mount.to_string(),
        at: now(),
        took: 0.0,
        total,
        used,
        available,
        measured,
        files,
        sizes,
        items,
        blocked,
    }
}

struct Splitter<'a> {
    tree: &'a Tree,
    layout: &'a Layout,
    roots: &'a [Root],
    paths: HashSet<&'a Path>,
    sizes: Vec<u64>,
    items: Vec<Vec<(Item, Option<usize>)>>,
    blocked: u64,
}

impl Splitter<'_> {
    fn add(
        &mut self,
        cat: usize,
        walked: PathBuf,
        size: u64,
        node: Option<usize>,
        dir: bool,
        count: u64,
    ) {
        self.sizes[cat] += size;
        if size == 0 {
            return;
        }
        let item = Item {
            path: self.layout.shown(&walked),
            size,
            dir,
            count,
            used: None,
            culprit: None,
        };
        self.items[cat].push((item, node));
    }

    /// Count a root's contents: each folder whole (or opened, when it holds another root) and its files.
    fn expand(&mut self, node: usize, path: &Path, cat: usize, hidden: Option<usize>) {
        let tree = self.tree;
        let n = &tree.nodes[node];
        for &d in &n.dirs {
            let name = &tree.nodes[d].name;
            let child = path.join(name);
            if self.paths.contains(child.as_path()) {
                continue;
            }
            let kind = match hidden {
                Some(h) if name.starts_with('.') => h,
                _ => cat,
            };
            let holds = self
                .roots
                .iter()
                .any(|r| r.path != child && r.path.starts_with(&child));
            if holds {
                self.expand(d, &child, kind, None);
            } else {
                if kind != SYSTEM {
                    self.blocked += unreadable_under(tree, d);
                }
                self.add(kind, child, tree.nodes[d].size, Some(d), true, 0);
            }
        }
        for (name, size) in &n.files {
            let kind = match hidden {
                Some(h) if name.starts_with('.') => h,
                _ => cat,
            };
            self.add(kind, path.join(name), *size, None, false, 0);
        }
        if n.rest.0 > 0 {
            self.add(cat, path.to_path_buf(), n.rest.1, None, false, n.rest.0);
        }
    }
}

/// Folders under `node` (itself included) that could not be read; lost+found is never readable and not news.
fn unreadable_under(tree: &Tree, node: usize) -> u64 {
    let mut count = 0;
    let mut stack = vec![node];
    while let Some(i) = stack.pop() {
        let n = &tree.nodes[i];
        if n.unreadable && n.name != "lost+found" {
            count += 1;
        }
        stack.extend(&n.dirs);
    }
    count
}

/// Folders that are one thing as far as the user is concerned: "mostly in" stops at them.
pub fn is_whole(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "node_modules"
        || BUILD_CACHES.contains(&lower.as_str())
        || [
            ".app",
            ".framework",
            ".photoslibrary",
            ".fcpbundle",
            ".logicx",
            ".imovielibrary",
            ".bundle",
            ".vmwarevm",
            ".pvm",
            ".utm",
            ".sparsebundle",
            ".xcarchive",
        ]
        .iter()
        .any(|e| lower.ends_with(e))
}

/// Where the space inside the folder `node` (shown at `shown`) is: follow the biggest subfolder down for as long
/// as it holds most of its parent.
pub fn culprit(tree: &Tree, node: usize, shown: &Path) -> Culprit {
    let mut chain = Vec::new();
    let (mut at, mut size, mut path) = (node, tree.nodes[node].size, shown.to_path_buf());
    for _ in 0..DEPTH {
        let Some(&best) = tree.nodes[at]
            .dirs
            .iter()
            .max_by_key(|&&d| tree.nodes[d].size)
        else {
            break;
        };
        let b = &tree.nodes[best];
        if b.size == 0 || (b.size as f64) < size as f64 * DOMINANT {
            break;
        }
        path = path.join(&b.name);
        chain.push(Part {
            path: path.clone(),
            size: b.size,
            dir: true,
        });
        (at, size) = (best, b.size);
        if is_whole(&b.name) {
            break;
        }
    }
    // A single huge file at the bottom (a video, a disk image) is the real answer.
    let whole = chain.last().is_some_and(|p| {
        p.path
            .file_name()
            .is_some_and(|n| is_whole(&n.to_string_lossy()))
    });
    if !whole
        && let Some((name, s)) = tree.nodes[at].files.first()
        && *s as f64 >= size as f64 * DOMINANT
        && *s > 0
    {
        chain.push(Part {
            path: path.join(name),
            size: *s,
            dir: false,
        });
    }
    let n = &tree.nodes[node];
    let mut top: Vec<Part> = n
        .dirs
        .iter()
        .map(|&d| Part {
            path: shown.join(&tree.nodes[d].name),
            size: tree.nodes[d].size,
            dir: true,
        })
        .chain(n.files.iter().map(|(name, s)| Part {
            path: shown.join(name),
            size: *s,
            dir: false,
        }))
        .collect();
    top.sort_by_key(|p| std::cmp::Reverse(p.size));
    top.truncate(3);
    Culprit { chain, top }
}

/// When a file was last opened (its access time, when newer than its change) or else changed. Folders use
/// their change time: every walk reads them, so their access times say nothing.
pub fn usage(path: &Path) -> Option<Usage> {
    let meta = fs::metadata(path).ok()?;
    let secs = |t: std::io::Result<SystemTime>| {
        t.ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
    };
    let changed = secs(meta.modified())?;
    let opened = secs(meta.accessed()).filter(|&a| !meta.is_dir() && a > changed + 60);
    Some(match opened {
        Some(at) => Usage { at, opened: true },
        None => Usage {
            at: changed,
            opened: false,
        },
    })
}

/* ---------- Labels ---------- */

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

const BUILD_CACHES: [&str; 13] = [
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::du::{Progress, scan};

    fn item(path: &str, dir: bool, used: Option<u64>) -> Item {
        Item {
            path: PathBuf::from(path),
            size: 1,
            dir,
            count: 0,
            used: used.map(|at| Usage { at, opened: false }),
            culprit: None,
        }
    }

    #[test]
    fn labels_follow_fix_storage() {
        let now = 1_000 * DAY;
        let v = |i: &Item, c| classify(i, c, now);
        assert_eq!(
            v(&item("/p/node_modules", true, None), DOCUMENTS).0,
            Verdict::Junk
        );
        assert_eq!(v(&item("/p/x", true, None), CACHES).0, Verdict::Junk);
        assert_eq!(
            v(&item("/p/target", true, None), DEVELOPER).0,
            Verdict::Unused
        );
        assert_eq!(
            v(&item("/var/log/journal", true, None), SYSTEM).1,
            "systemd journal · sudo journalctl --vacuum-size=500M shrinks it"
        );
        let old = v(&item("/h/notes", true, Some(now - 400 * DAY)), DOCUMENTS);
        assert_eq!(old, (Verdict::Unused, "not touched in 1 year".into()));
        let fresh = v(&item("/h/notes", true, Some(now - 40 * DAY)), DOCUMENTS);
        assert_eq!(fresh, (Verdict::Yours, "changed 1 month ago".into()));
        assert_eq!(short_age(3 * DAY), "3d");
        assert_eq!(short_age(70 * DAY), "2mo");
    }

    #[test]
    fn splits_a_disk_into_categories_once_each() {
        let dir = std::env::temp_dir().join(format!("gtop-storage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let home = dir.join("home");
        for p in [
            "Pictures/2024",
            ".cache/pip",
            ".mozilla",
            "code/app/node_modules",
        ] {
            fs::create_dir_all(home.join(p)).unwrap();
        }
        fs::write(home.join("Pictures/2024/a.jpg"), vec![1u8; 700_000]).unwrap();
        fs::write(home.join(".cache/pip/x"), vec![1u8; 300_000]).unwrap();
        fs::write(home.join(".mozilla/p"), vec![1u8; 100_000]).unwrap();
        fs::write(home.join("code/app/node_modules/m.js"), vec![1u8; 900_000]).unwrap();
        let tree = scan(&dir, &Progress::default()).unwrap();
        let layout = Layout {
            top: dir.clone(),
            home: home.clone(),
            prefix: None,
            look_only: None,
            roots: vec![
                Root {
                    path: home.clone(),
                    category: DOCUMENTS,
                    hidden: Some(APPS),
                },
                root(home.join("Pictures"), PHOTOS),
                root(home.join(".cache"), CACHES),
            ],
        };
        let s = split(&tree, &layout, "/", (100 << 20, 10 << 20, 90 << 20), 4);
        fs::remove_dir_all(&dir).unwrap();
        assert!(s.size(PHOTOS) >= 700_000, "{:?}", s.sizes);
        assert!(s.size(CACHES) >= 300_000 && s.size(CACHES) < 700_000);
        assert!(
            s.size(APPS) >= 100_000 && s.size(APPS) < 300_000,
            "dot-folders"
        );
        assert!(s.size(DOCUMENTS) >= 900_000);
        assert_eq!(
            s.sizes.iter().sum::<u64>(),
            10 << 20,
            "the rest is System data"
        );
        let code = &s.items(DOCUMENTS)[0];
        assert_eq!(code.path, home.join("code"));
        let c = code.culprit.as_ref().unwrap();
        assert_eq!(
            c.chain.last().unwrap().path,
            home.join("code/app/node_modules")
        );
    }
}
