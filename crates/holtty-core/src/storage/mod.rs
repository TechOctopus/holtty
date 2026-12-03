//! What fills the drive, by category, for the Disk page and the Storage card: Apps, Developer, Photos, Videos,
//! Documents, Music, System data, Caches and Trash, with the biggest folders of each, a label for what each one
//! probably is, and where the space inside a folder actually is ("mostly in …").
//!
//! The categories, the folders that count toward each and the labels follow fix-storage
//! (github.com/govijr/fix-storage, MIT). The sizes come from one
//! walk of the disk (`du::scan`); whatever the disk reports as used beyond what the walk measured counts as
//! System data (the system itself, snapshots, and folders Holtty may not read).

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::du::Tree;
use crate::ramp::Rgb;

mod labels;
mod roots;

use labels::BUILD_CACHES;
pub use labels::{Verdict, age, ago, classify, short_age};
use roots::*;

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
    /// Measured on a Mac without Full Disk Access, so private folders were left out.
    #[serde(default)]
    pub limited: bool,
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
        limited: false,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::du::scan;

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
        let dir = std::env::temp_dir().join(format!("holtty-storage-{}", std::process::id()));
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
        let tree = scan(&dir, &Default::default()).unwrap();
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
