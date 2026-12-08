//! The Disk page, opened from the Storage card: what fills the drive, after fix-storage. A dot bar of the disk by category, the categories, and a folder browser with labels (junk,
//! unused, system), ages and "mostly in …". Things can be moved to the Trash, and caches and the Trash
//! cleared, with two clicks; `remove` checks every request against fix-storage's rules again. The last scan
//! is saved, so the page and the Storage card open with results instead of a wait; Rescan measures again.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{ClickEvent, Context, Div, MouseMoveEvent, div, prelude::*, px};
use holtty_core::Snapshot;
use holtty_core::access;
use holtty_core::drives::{self, Drive};
use holtty_core::du::{self, Entry, Progress, Tree};
use holtty_core::format::bytes;
use holtty_core::ramp::Rgb;
use holtty_core::remove;
use holtty_core::sampler::Disk;
use holtty_core::storage::{
    self, CATEGORIES, Culprit, Item, Layout, Summary, TRASH, Usage, Verdict,
};

use super::kit::{
    self, SUCCESS, card, cell, columns, dots, empty, fg, headline, icon_button, muted, rich, row,
    selected, small, subhead, swatch, tag, tool_button, top, warning_fg,
};
use super::memory::{crumb, relative};
use super::more;
use crate::Dashboard;
use crate::dots::{Bar, Piece, Probe};
use crate::icons::icon;
use crate::theme::{self, p, space, text};

/// How long the walk of the whole disk is kept after the page closes (tens of MiB on a big disk).
const KEEP_TREE: Duration = Duration::from_secs(5 * 60);
const SHOWN: usize = 40;
/// Column widths after the name: size, dots, share, age, actions.
const COLS: [f32; 5] = [78., 84., 40., 44., 62.];
/// The Categories card's width beside the folders.
const SIDE: f32 = 360.;
/// The least the folders need beside the categories: a readable name, the columns and the card's padding.
const BROWSER_MIN: f32 = 560.;
/// Not measured yet, while a first scan runs.
const UNMEASURED: Rgb = Rgb::hex(0x5a5a5a);

struct Scan {
    /// The drive being measured.
    mount: String,
    progress: Arc<Progress>,
    rx: Receiver<(Option<Tree>, Option<Summary>)>,
}

/// A folder measured on its own, when the walk of the whole disk is not at hand.
struct Sub {
    path: PathBuf,
    progress: Arc<Progress>,
    rx: Receiver<Option<Tree>>,
}

/// A removal or a clearing running on its own thread.
struct Action {
    /// The path being removed, or "clear:<category>".
    key: String,
    /// What the status line says meanwhile.
    doing: String,
    /// The item being deleted right now, while clearing.
    current: Arc<Mutex<PathBuf>>,
    rx: Receiver<Done>,
}

enum Done {
    Removed {
        path: PathBuf,
        size: u64,
        category: usize,
        /// Where it went, when it went to the Trash.
        result: Result<Option<PathBuf>, String>,
    },
    Cleared {
        category: usize,
        cleared: remove::Cleared,
        /// What the category still holds.
        left: u64,
    },
}

/// The last thing moved to the Trash, while it can still be put back from its outcome line.
struct Undo {
    /// The drive whose scan counted it.
    mount: String,
    original: PathBuf,
    trashed: PathBuf,
    size: u64,
    category: usize,
}

/// A folder opened in the browser.
struct Level {
    path: PathBuf,
    size: u64,
    /// Where it is in a walk; `None` until it has been measured.
    at: Option<(Rc<Tree>, usize)>,
}

#[derive(Clone)]
enum Open {
    Node(Rc<Tree>, usize),
    Measure,
}

/// One line of the browser.
struct Line {
    path: PathBuf,
    size: u64,
    dir: bool,
    count: u64,
    used: Option<Usage>,
    culprit: Option<Culprit>,
    open: Option<Open>,
}

impl Line {
    fn item(&self) -> Item {
        Item {
            path: self.path.clone(),
            size: self.size,
            dir: self.dir,
            count: self.count,
            used: self.used,
            culprit: None,
        }
    }
}

pub struct DiskView {
    /// The last scan of each drive, by mount point.
    summaries: HashMap<String, Summary>,
    /// The walk of a whole drive, while it is kept.
    tree: Option<(String, Rc<Tree>)>,
    running: Option<Scan>,
    drives: Vec<Drive>,
    drives_at: Option<Instant>,
    /// The drive on screen, by mount point.
    drive: Option<String>,
    /// The Storage card's drive, whose space the snapshot has live.
    main: Option<String>,
    pub closed: Option<Instant>,
    category: Option<usize>,
    stack: Vec<Level>,
    junk: bool,
    shown: usize,
    hover: Option<usize>,
    probe: Probe,
    sub: Option<Sub>,
    ages: HashMap<PathBuf, Option<Usage>>,
    layout: Option<Layout>,
    action: Option<Action>,
    /// The outcome of the last removal: text, and whether it failed.
    note: Option<(String, bool)>,
    /// What that removal moved to the Trash, when it can be put back (Linux).
    undo: Option<Undo>,
    /// Whether Holtty may read every folder (macOS), and when that was last looked at.
    access: Option<bool>,
    access_at: Instant,
}

/// The folder the scans and the recent readings are saved in.
pub(crate) fn saved_dir() -> Option<PathBuf> {
    let home = std::env::home_dir()?;
    let dir = if cfg!(target_os = "macos") {
        home.join("Library/Caches")
    } else if cfg!(target_os = "windows") {
        std::env::var_os("LOCALAPPDATA").map_or_else(|| home.join("AppData/Local"), PathBuf::from)
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| home.join(".cache"))
    };
    Some(dir.join("holtty"))
}

/// Where a drive's last scan is saved: one file per drive, named after its mount point.
fn saved(mount: &str) -> Option<PathBuf> {
    let name: String = mount
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    Some(saved_dir()?.join(format!("disk-{name}.json")))
}

/// Save a scan, atomically, for the next start.
fn save(summary: &Summary) {
    let Some(path) = saved(&summary.mount) else {
        return;
    };
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    if let Ok(json) = serde_json::to_vec(summary) {
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

fn name_of(p: &Path) -> String {
    p.file_name().map_or_else(
        || p.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

impl DiskView {
    pub fn load() -> Self {
        // Every saved scan (disk.json is where versions before the drive list kept the one scan).
        let mut summaries: HashMap<String, Summary> = HashMap::new();
        let files = saved_dir().and_then(|d| std::fs::read_dir(d).ok());
        for e in files.into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if !(name.starts_with("disk") && name.ends_with(".json")) {
                continue;
            }
            let Some(s) = std::fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice::<Summary>(&b).ok())
                .filter(|s| s.version == Summary::VERSION && s.sizes.len() == CATEGORIES.len())
            else {
                continue;
            };
            if summaries.get(&s.mount).is_none_or(|old| old.at < s.at) {
                summaries.insert(s.mount.clone(), s);
            }
        }
        DiskView {
            summaries,
            tree: None,
            running: None,
            drives: Vec::new(),
            drives_at: None,
            drive: None,
            main: None,
            closed: None,
            category: None,
            stack: Vec::new(),
            junk: false,
            shown: SHOWN,
            hover: None,
            probe: Probe::default(),
            sub: None,
            ages: HashMap::new(),
            layout: None,
            action: None,
            note: None,
            undo: None,
            access: access::full_disk_access(),
            access_at: Instant::now(),
        }
    }

    /// Whether macOS keeps folders from Holtty: Full Disk Access is off.
    pub fn limited(&self) -> bool {
        self.access == Some(false)
    }

    /// The saved scan of a drive.
    pub fn summary_of(&self, mount: &str) -> Option<&Summary> {
        self.summaries.get(mount)
    }

    fn mount(&self) -> &str {
        self.drive.as_deref().unwrap_or_default()
    }

    /// The scan of the drive on screen.
    fn current(&self) -> Option<&Summary> {
        self.summaries.get(self.mount())
    }

    fn current_mut(&mut self) -> Option<&mut Summary> {
        let m = self.mount().to_string();
        self.summaries.get_mut(&m)
    }

    /// The walk of the drive on screen, if it is kept.
    fn tree_here(&self) -> Option<&Rc<Tree>> {
        self.tree
            .as_ref()
            .filter(|(m, _)| m == self.mount())
            .map(|(_, t)| t)
    }

    /// The scan running on the drive on screen.
    fn running_here(&self) -> Option<&Scan> {
        self.running.as_ref().filter(|r| r.mount == self.mount())
    }

    fn selected(&self) -> Option<&Drive> {
        self.drives.iter().find(|d| d.mount == self.mount())
    }

    /// The drive on screen's total, used and available space.
    fn space(&self, snap: &Disk) -> (u64, u64, u64) {
        match self.selected() {
            Some(d) if d.mount != snap.mount => (d.total, d.used, d.available),
            _ => (snap.total, snap.used, snap.available),
        }
    }

    pub fn opened(&mut self, d: &Disk) {
        self.closed = None;
        self.hover = None;
        if self.action.is_none() {
            self.note = None;
            self.undo = None;
        }
        self.main = Some(d.mount.clone());
        if self
            .drives_at
            .is_none_or(|at| at.elapsed() > Duration::from_secs(30))
        {
            let home = std::env::home_dir().unwrap_or_else(|| PathBuf::from("/"));
            self.drives = drives::list(&home);
            self.drives_at = Some(Instant::now());
        }
        // The Storage card's drive is always there, whatever the list found.
        if !self.drives.iter().any(|x| x.mount == d.mount) {
            self.drives.insert(
                0,
                Drive {
                    id: d.mount.clone(),
                    name: d.mount.clone(),
                    mount: d.mount.clone(),
                    top: PathBuf::from(&d.mount),
                    fstype: String::new(),
                    read_only: false,
                    kind: drives::Kind::Main,
                    total: d.total,
                    used: d.used,
                    available: d.available,
                },
            );
        }
        let mount = match &self.drive {
            Some(m) if self.drives.iter().any(|x| &x.mount == m) => m.clone(),
            _ => d.mount.clone(),
        };
        self.select_drive(&mount);
    }

    /// Show another drive. Its saved scan shows straight away; one never measured is measured now.
    fn select_drive(&mut self, mount: &str) {
        let Some(drive) = self.drives.iter().find(|d| d.mount == mount).cloned() else {
            return;
        };
        if self.drive.as_deref() != Some(mount) {
            self.drive = Some(mount.to_string());
            self.category = None;
            self.stack.clear();
            self.junk = false;
            self.shown = SHOWN;
            self.hover = None;
            self.ages.clear();
        }
        self.layout = Some(Layout::for_drive(&drive));
        let partial = self.current().is_some_and(|s| s.limited) && !self.limited();
        if (self.current().is_none() || partial) && self.running_here().is_none() {
            self.start();
        }
        self.pick_category();
    }

    fn pick_category(&mut self) {
        if self.category.is_none()
            && let Some(s) = self.current()
        {
            self.category = (0..CATEGORIES.len()).max_by_key(|&i| s.size(i));
        }
    }

    /// Measure the drive on screen.
    fn start(&mut self) {
        let Some(mut drive) = self.selected().cloned() else {
            return;
        };
        if let Some(old) = self.running.take() {
            old.progress.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(s) = drives::space_of(&drive.mount) {
            (drive.total, drive.used, drive.available) = s;
        }
        let layout = Layout::for_drive(&drive);
        self.layout = Some(layout.clone());
        let progress = Arc::new(Progress::default());
        let (tx, rx) = mpsc::channel();
        let p = progress.clone();
        let limited = self.limited();
        let (mount, space) = (
            drive.mount.clone(),
            (drive.total, drive.used, drive.available),
        );
        let tag = mount.clone();
        thread::Builder::new()
            .name("holtty-disk".into())
            .spawn(move || {
                let started = Instant::now();
                let tree = du::scan(&layout.top, &p);
                let summary = tree.as_ref().map(|t| {
                    let mut s =
                        storage::split(t, &layout, &mount, space, p.files.load(Ordering::Relaxed));
                    s.took = started.elapsed().as_secs_f32();
                    s.limited = limited;
                    s
                });
                if let Some(s) = &summary {
                    save(s);
                }
                let _ = tx.send((tree, summary));
            })
            .expect("disk thread");
        self.running = Some(Scan {
            mount: tag,
            progress,
            rx,
        });
    }

    pub fn poll(&mut self, on_page: bool) -> bool {
        let mut fresh = false;
        if on_page {
            self.closed = None;
        } else if self.closed.is_some_and(|at| at.elapsed() > KEEP_TREE) {
            self.tree = None;
            self.stack.clear();
            self.closed = None;
        }
        if let Some(scan) = &self.running {
            match scan.rx.try_recv() {
                Ok((tree, summary)) => {
                    let mount = scan.mount.clone();
                    self.tree = tree.map(|t| (mount.clone(), Rc::new(t)));
                    if let Some(s) = summary {
                        self.summaries.insert(mount.clone(), s);
                    }
                    self.running = None;
                    if mount == self.mount() {
                        self.stack.clear();
                        self.ages.clear();
                        self.pick_category();
                    }
                    if let Some(d) = self.drives.iter_mut().find(|d| d.mount == mount)
                        && let Some(s) = drives::space_of(&mount)
                    {
                        (d.total, d.used, d.available) = s;
                    }
                    fresh = true;
                }
                Err(TryRecvError::Disconnected) => self.running = None,
                Err(TryRecvError::Empty) => fresh |= on_page,
            }
        }
        if let Some(a) = &self.action {
            match a.rx.try_recv() {
                Ok(done) => {
                    self.action = None;
                    self.finish(done);
                    fresh = true;
                }
                Err(TryRecvError::Disconnected) => self.action = None,
                Err(TryRecvError::Empty) => fresh |= on_page,
            }
        }
        // Full Disk Access turned on: measure again, now with every folder (on the page; elsewhere the
        // saved scan is redone when the page opens).
        if self.access_at.elapsed() > Duration::from_secs(2) {
            self.access_at = Instant::now();
            let now = access::full_disk_access();
            if now != self.access {
                let granted = self.limited();
                self.access = now;
                if granted && on_page && self.action.is_none() {
                    self.start();
                }
                fresh = true;
            }
        }
        if !on_page {
            return fresh;
        }
        // A folder opened without a walk at hand gets measured on its own.
        if let Some(top) = self.stack.last()
            && top.at.is_none()
            && self.sub.as_ref().is_none_or(|s| s.path != top.path)
        {
            if let Some(old) = self.sub.take() {
                old.progress.cancel.store(true, Ordering::Relaxed);
            }
            let path = top.path.clone();
            let walked = self
                .layout
                .as_ref()
                .map_or_else(|| path.clone(), |l| l.walked(&path));
            let progress = Arc::new(Progress::default());
            let (tx, rx) = mpsc::channel();
            let p = progress.clone();
            thread::Builder::new()
                .name("holtty-folder".into())
                .spawn(move || {
                    let _ = tx.send(du::scan(&walked, &p));
                })
                .expect("folder thread");
            self.sub = Some(Sub { path, progress, rx });
        }
        if let Some(sub) = &self.sub {
            match sub.rx.try_recv() {
                Ok(tree) => {
                    if let Some(t) = tree {
                        let t = Rc::new(t);
                        for l in self
                            .stack
                            .iter_mut()
                            .filter(|l| l.path == sub.path && l.at.is_none())
                        {
                            l.size = t.nodes[Tree::ROOT].size;
                            l.at = Some((t.clone(), Tree::ROOT));
                        }
                    }
                    self.sub = None;
                    fresh = true;
                }
                Err(TryRecvError::Disconnected) => self.sub = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        // When the things on screen were last opened or changed.
        let wanted: Vec<PathBuf> = self
            .lines()
            .0
            .into_iter()
            .take(self.shown)
            .filter(|l| l.used.is_none() && l.count == 0)
            .map(|l| l.path)
            .filter(|p| !self.ages.contains_key(p))
            .take(80)
            .collect();
        for p in wanted {
            let walked = self
                .layout
                .as_ref()
                .map_or_else(|| p.clone(), |l| l.walked(&p));
            self.ages.insert(p, storage::usage(&walked));
            fresh = true;
        }
        fresh
    }

    /// Why `path` cannot be removed from here, if it cannot.
    fn blocked(&self, line: &Line, category: usize) -> Option<String> {
        if line.count > 0 {
            return Some("Open the folder to remove its files one by one.".into());
        }
        let Some(layout) = &self.layout else {
            return Some("Measure the disk first.".into());
        };
        remove::cannot_remove(&line.path, category, layout)
    }

    /// Something is being measured or removed: removing waits.
    fn busy(&self) -> bool {
        self.action.is_some() || self.running.is_some()
    }

    /// Move a line to the Trash, or delete it for good in Caches and the Trash, on its own thread.
    fn remove(&mut self, line: &Line, category: usize) {
        if self.busy() || self.blocked(line, category).is_some() {
            return;
        }
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let (path, size) = (line.path.clone(), line.size);
        let for_good = remove::deletes_for_good(category);
        let (tx, rx) = mpsc::channel();
        let target = path.clone();
        thread::Builder::new()
            .name("holtty-remove".into())
            .spawn(move || {
                // Checked again here: the rules, not the page, decide.
                let result = match remove::cannot_remove(&target, category, &layout) {
                    Some(why) => Err(why),
                    None if for_good => remove::delete_for_good(&target, category).map(|()| None),
                    None => remove::move_to_trash(&target, &layout).map(Some),
                };
                let _ = tx.send(Done::Removed {
                    path: target,
                    size,
                    category,
                    result,
                });
            })
            .expect("remove thread");
        self.note = None;
        self.undo = None;
        self.action = Some(Action {
            key: path.to_string_lossy().into_owned(),
            doing: if for_good {
                format!("Deleting {}…", name_of(&path))
            } else {
                format!("Moving {} to the Trash…", name_of(&path))
            },
            current: Arc::default(),
            rx,
        });
    }

    /// Delete everything in Caches or the Trash for good, then measure what is left.
    fn clear(&mut self, category: usize) {
        if self.busy() || !remove::clearable(category) {
            return;
        }
        let Some(layout) = self.layout.clone() else {
            return;
        };
        let current: Arc<Mutex<PathBuf>> = Arc::default();
        let (tx, rx) = mpsc::channel();
        let now = current.clone();
        thread::Builder::new()
            .name("holtty-clear".into())
            .spawn(move || {
                let cleared = remove::clear(category, &layout, |p| {
                    if let Ok(mut c) = now.lock() {
                        *c = p.to_path_buf();
                    }
                });
                let left = layout
                    .roots
                    .iter()
                    .filter(|r| r.category == category)
                    .filter_map(|r| du::scan(&layout.walked(&r.path), &Default::default()))
                    .map(|t| t.nodes[Tree::ROOT].size)
                    .sum();
                let _ = tx.send(Done::Cleared {
                    category,
                    cleared,
                    left,
                });
            })
            .expect("clear thread");
        self.note = None;
        self.undo = None;
        self.action = Some(Action {
            key: format!("clear:{category}"),
            doing: if category == TRASH {
                "Emptying the Trash…".into()
            } else {
                format!("Clearing {}…", CATEGORIES[category].name.to_lowercase())
            },
            current,
            rx,
        });
    }

    /// Bring the saved scan and the browser up to date after a removal, as fix-storage does.
    fn finish(&mut self, done: Done) {
        // Folder walks that held the removed things are out of date: measure again when shown.
        self.tree = None;
        match done {
            Done::Removed {
                path,
                result: Err(e),
                ..
            } => {
                let first = e
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(160)
                    .collect::<String>();
                self.note = Some((
                    format!("Could not remove {}: {first}", name_of(&path)),
                    true,
                ));
            }
            Done::Removed {
                path,
                size,
                category,
                result: Ok(trashed),
            } => {
                for l in self.stack.iter_mut().filter(|l| path.starts_with(&l.path)) {
                    l.size = l.size.saturating_sub(size);
                    l.at = None;
                }
                self.ages.remove(&path);
                if let Some(s) = self.current_mut() {
                    s.sizes[category] = s.sizes[category].saturating_sub(size);
                    if let Some(items) = s.items.get_mut(category) {
                        items.retain(|i| i.path != path);
                        for i in items.iter_mut().filter(|i| path.starts_with(&i.path)) {
                            i.size = i.size.saturating_sub(size);
                            i.culprit = None;
                        }
                    }
                    match &trashed {
                        // Still on the disk, now in the Trash.
                        Some(dest) => {
                            s.sizes[TRASH] += size;
                            let item = Item {
                                path: dest.clone(),
                                size,
                                dir: path.is_dir() || dest.is_dir(),
                                count: 0,
                                used: None,
                                culprit: None,
                            };
                            let list = &mut s.items[TRASH];
                            list.push(item);
                            list.sort_by_key(|i| std::cmp::Reverse(i.size));
                        }
                        None => {
                            s.measured = s.measured.saturating_sub(size);
                            s.used = s.used.saturating_sub(size);
                            s.available += size;
                        }
                    }
                    save(s);
                }
                self.undo = trashed
                    .as_ref()
                    .filter(|_| remove::CAN_PUT_BACK)
                    .map(|dest| Undo {
                        mount: self.mount().to_string(),
                        original: path.clone(),
                        trashed: dest.clone(),
                        size,
                        category,
                    });
                self.note = Some((
                    match trashed {
                        Some(_) => format!(
                            "Moved {} ({}) to the Trash. Empty the Trash to get the space back.",
                            name_of(&path),
                            bytes(size as f64)
                        ),
                        None => format!("Deleted {} ({}).", name_of(&path), bytes(size as f64)),
                    },
                    false,
                ));
            }
            Done::Cleared {
                category,
                cleared,
                left,
            } => {
                let mut freed = 0;
                if let Some(s) = self.current_mut() {
                    let before = s.sizes[category];
                    freed = before.saturating_sub(left);
                    s.sizes[category] = left;
                    s.items[category].retain(|i| i.path.exists());
                    s.measured = s.measured.saturating_sub(freed);
                    s.used = s.used.saturating_sub(freed);
                    s.available += freed;
                    save(s);
                }
                self.stack.clear();
                self.ages.clear();
                let name = if category == TRASH {
                    "The Trash".to_string()
                } else {
                    CATEGORIES[category].name.to_string()
                };
                let skipped = cleared.skipped;
                self.note = Some((
                    format!(
                        "{name}: {} cleared.{}",
                        bytes(freed as f64),
                        match skipped {
                            0 => String::new(),
                            1 => " 1 item was in use or protected and left alone.".into(),
                            n => format!(" {n} items were in use or protected and left alone."),
                        }
                    ),
                    false,
                ));
            }
        }
    }

    /// Undo the last move to the Trash: the thing goes back where it was, and the scan counts it there again.
    fn put_back(&mut self) {
        let Some(u) = self.undo.take() else { return };
        let name = name_of(&u.original);
        if let Err(e) = remove::put_back(&u.trashed, &u.original) {
            self.note = Some((format!("Could not put {name} back: {e}."), true));
            return;
        }
        self.tree = None;
        for l in self
            .stack
            .iter_mut()
            .filter(|l| u.original.starts_with(&l.path))
        {
            l.size += u.size;
            l.at = None;
        }
        if let Some(s) = self.summaries.get_mut(&u.mount) {
            s.sizes[TRASH] = s.sizes[TRASH].saturating_sub(u.size);
            s.items[TRASH].retain(|i| i.path != u.trashed);
            s.sizes[u.category] += u.size;
            if let Some(items) = s.items.get_mut(u.category) {
                let mut inside = false;
                for i in items.iter_mut().filter(|i| u.original.starts_with(&i.path)) {
                    i.size += u.size;
                    inside = true;
                }
                if !inside {
                    items.push(Item {
                        path: u.original.clone(),
                        size: u.size,
                        dir: u.original.is_dir(),
                        count: 0,
                        used: None,
                        culprit: None,
                    });
                    items.sort_by_key(|i| std::cmp::Reverse(i.size));
                }
            }
            save(s);
        }
        self.note = Some((format!("Put {name} back."), false));
    }

    /// One folder up; false at the top.
    pub fn up(&mut self) -> bool {
        self.shown = SHOWN;
        self.stack.pop().is_some()
    }

    fn select(&mut self, category: usize) {
        self.category = Some(category);
        self.stack.clear();
        self.junk = false;
        self.shown = SHOWN;
    }

    /// The lines at the place on screen, biggest first, and whether that place is measured.
    fn lines(&self) -> (Vec<Line>, bool) {
        let Some(cat) = self.category else {
            return (Vec::new(), self.running_here().is_none());
        };
        let age = |p: &PathBuf| self.ages.get(p).copied().flatten();
        match self.stack.last() {
            None => {
                let Some(s) = self.current() else {
                    return (Vec::new(), false);
                };
                let lines = s
                    .items(cat)
                    .iter()
                    .map(|i| {
                        let open = i.dir.then(|| {
                            let node = self.tree_here().and_then(|t| {
                                let walked = self.layout.as_ref()?.walked(&i.path);
                                Some((t.clone(), t.find(&walked)?))
                            });
                            node.map_or(Open::Measure, |(t, n)| Open::Node(t, n))
                        });
                        Line {
                            path: i.path.clone(),
                            size: i.size,
                            dir: i.dir,
                            count: i.count,
                            used: i.used.or_else(|| age(&i.path)),
                            culprit: i.culprit.clone(),
                            open,
                        }
                    })
                    .collect();
                (lines, true)
            }
            Some(Level { at: None, .. }) => (Vec::new(), false),
            Some(Level {
                path,
                at: Some((tree, node)),
                ..
            }) => {
                let mut culprits = 0;
                let lines = tree
                    .entries(*node)
                    .into_iter()
                    .map(|(e, size)| match e {
                        Entry::Dir(i) => {
                            let p = path.join(&tree.nodes[i].name);
                            let culprit = (culprits < 6).then(|| {
                                culprits += 1;
                                storage::culprit(tree, i, &p)
                            });
                            Line {
                                used: age(&p),
                                path: p,
                                size,
                                dir: true,
                                count: 0,
                                culprit,
                                open: Some(Open::Node(tree.clone(), i)),
                            }
                        }
                        Entry::File(name, _) => {
                            let p = path.join(name);
                            Line {
                                used: age(&p),
                                path: p,
                                size,
                                dir: false,
                                count: 0,
                                culprit: None,
                                open: None,
                            }
                        }
                        Entry::Rest { count, .. } => Line {
                            path: path.clone(),
                            size,
                            dir: false,
                            count,
                            used: None,
                            culprit: None,
                            open: None,
                        },
                    })
                    .collect();
                (lines, true)
            }
        }
    }

    fn open(&mut self, line: &Line) {
        let at = match &line.open {
            Some(Open::Node(t, n)) => Some((t.clone(), *n)),
            Some(Open::Measure) => None,
            None => return,
        };
        self.stack.push(Level {
            path: line.path.clone(),
            size: line.size,
            at,
        });
        self.shown = SHOWN;
    }

    /// Open every folder on the way to where the space is, landing in the one that holds it.
    fn go_there(&mut self, line: &Line) {
        let Some(c) = &line.culprit else { return };
        self.open(line);
        let folders: Vec<_> = c.chain.iter().filter(|p| p.dir).collect();
        // The last folder of the chain is the answer itself: land in the folder above it.
        let stop = if c.chain.last().is_some_and(|p| p.dir) {
            folders.len().saturating_sub(1)
        } else {
            folders.len()
        };
        for part in folders.into_iter().take(stop) {
            let at = self
                .stack
                .last()
                .and_then(|l| l.at.clone())
                .and_then(|(t, n)| {
                    let name = part.path.file_name()?.to_string_lossy().into_owned();
                    let child = *t.nodes[n].dirs.iter().find(|&&d| t.nodes[d].name == name)?;
                    Some((t, child))
                });
            self.stack.push(Level {
                path: part.path.clone(),
                size: part.size,
                at,
            });
        }
    }
}

impl Dashboard {
    pub(super) fn disk_page(
        &self,
        snap: &Snapshot,
        time: f32,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let v = &self.pages.disk;
        let Some(d) = &snap.disk else {
            return div().child(card().child(top().child(div().ml_auto().child(kit::status(
                "No disk found",
                None,
                time,
            )))));
        };
        let summary = v.current();
        let running = v.running_here();
        let (space_total, space_used, space_free) = v.space(d);

        let status = match (running, summary) {
            _ if v.action.is_some() => {
                let a = v.action.as_ref().expect("checked");
                let now = a.current.lock().map(|c| c.clone()).unwrap_or_default();
                if now.as_os_str().is_empty() {
                    a.doing.clone()
                } else {
                    let shown = v
                        .layout
                        .as_ref()
                        .map_or_else(|| now.display().to_string(), |l| l.tilde(&now));
                    format!("{} {shown}", a.doing.trim_end_matches('…'))
                }
            }
            (Some(r), _) => {
                let waiting = r.progress.waiting.lock().ok().and_then(|w| w.clone());
                match (waiting, v.layout.as_ref()) {
                    (Some(w), Some(l)) => format!("Waiting for {}…", l.tilde(&l.shown(&w))),
                    _ => format!(
                        "Measuring · {} so far · {} files",
                        bytes(r.progress.bytes.load(Ordering::Relaxed) as f64),
                        kit::group_digits(r.progress.files.load(Ordering::Relaxed))
                    ),
                }
            }
            (None, Some(s)) => {
                format!("Measured {}", kit::ago(storage::now().saturating_sub(s.at)))
            }
            (None, None) => "Not measured yet".into(),
        };
        let rescan = tool_button("rescan", Some("refresh"), "Rescan", false).on_click(cx.listener(
            |d, _: &ClickEvent, _, cx| {
                d.pages.disk.start();
                cx.notify();
            },
        ));
        // One button per drive; none when there is only one.
        let drive_buttons =
            div()
                .flex()
                .flex_wrap()
                .gap(space::XS)
                .min_w(px(0.))
                .when(v.drives.len() > 1, |el| {
                    el.children(v.drives.iter().enumerate().map(|(i, drive)| {
                        let mount = drive.mount.clone();
                        let mut about = format!(
                            "{} · {} of {} used",
                            drive.mount,
                            bytes(drive.used as f64),
                            bytes(drive.total as f64)
                        );
                        if let Some(why) = drive.look_only() {
                            about.push_str(&format!(" · {why}"));
                        }
                        tool_button(
                            ("drive", i),
                            None,
                            drive.name.clone(),
                            drive.mount == v.mount(),
                        )
                        .tooltip(kit::tip(about))
                        .on_click(cx.listener(
                            move |d, _: &ClickEvent, _, cx| {
                                d.pages.disk.select_drive(&mount);
                                d.pages.arm = None;
                                cx.notify();
                            },
                        ))
                    }))
                });

        // The bar: the categories of the last scan, or what a first scan has measured so far.
        let (pieces, lead) = match (summary, running) {
            (Some(s), _) => (
                CATEGORIES
                    .iter()
                    .enumerate()
                    .map(|(i, c)| Piece {
                        id: i,
                        color: c.color,
                        size: s.size(i) as f64,
                    })
                    .collect(),
                false,
            ),
            (None, Some(r)) => (
                vec![Piece {
                    id: usize::MAX,
                    color: UNMEASURED,
                    size: r.progress.bytes.load(Ordering::Relaxed) as f64,
                }],
                true,
            ),
            _ => (Vec::new(), false),
        };
        let total = space_total as f64;
        let caption = match (v.hover, summary) {
            (Some(h), Some(s)) if h < CATEGORIES.len() => format!(
                "{} · {} · {} of the disk",
                CATEGORIES[h].name,
                bytes(s.size(h) as f64),
                kit::share(s.size(h) as f64, total)
            ),
            _ => String::new(),
        };
        let (p1, p2) = (pieces.clone(), v.probe.clone());
        let bar = div()
            .id("disk-bar")
            .mt(space::M)
            .cursor_pointer()
            .on_mouse_move(cx.listener(move |d, ev: &MouseMoveEvent, _, cx| {
                let h = Bar::at(&p2, &p1, total, ev.position).filter(|&h| h < CATEGORIES.len());
                if d.pages.disk.hover != h {
                    d.pages.disk.hover = h;
                    cx.notify();
                }
            }))
            .on_hover(cx.listener(|d, on: &bool, _, cx| {
                if !on {
                    d.pages.disk.hover = None;
                    cx.notify();
                }
            }))
            .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                if let Some(h) = d.pages.disk.hover {
                    d.pages.disk.select(h);
                    cx.notify();
                }
            }))
            .child(
                Bar {
                    pieces,
                    total,
                    rows: 7,
                    hover: v.hover,
                    lead,
                    seed: 0,
                    time,
                    probe: v.probe.clone(),
                }
                .element(),
            );
        let summary_card = card()
            .child(
                top().child(drive_buttons).child(
                    div()
                        .ml_auto()
                        .flex()
                        .items_center()
                        .gap(space::M)
                        .min_w(px(0.))
                        .child(kit::status(
                            status,
                            (running.is_some() || v.action.is_some()).then_some(SUCCESS),
                            time,
                        ))
                        .child(rescan),
                ),
            )
            .child(headline(
                format!("{} used", bytes(space_used as f64)),
                vec![
                    format!("of {}", bytes(space_total as f64)),
                    format!("{} free", bytes(space_free as f64)),
                    format!("{} full", kit::share(space_used as f64, space_total as f64)),
                ],
            ))
            .child(bar)
            .child(div().min_h(px(18.)).text_size(text::META).child(caption))
            .children(
                v.layout
                    .as_ref()
                    .and_then(|l| l.look_only.clone())
                    .map(|why| kit::aside("lock", &format!("{why}.")).mt(space::XS)),
            )
            .when(
                v.limited() && v.mount() == v.main.as_deref().unwrap_or_default(),
                |el| el.child(super::access_notice("disk-access", false, cx).mt(space::S)),
            );

        // Categories beside the folders, or above them when the window is too narrow for both.
        let wide = width >= SIDE + f32::from(space::M) + BROWSER_MIN;
        div()
            .child(summary_card)
            .children(v.note.as_ref().map(|(text, error)| {
                // Undo over confirm: what went to the Trash can be put back right here.
                let back = v.undo.is_some().then(|| {
                    tool_button("put-back", Some("undo"), "Put back", false).on_click(cx.listener(
                        |d, _: &ClickEvent, _, cx| {
                            d.pages.disk.put_back();
                            cx.notify();
                        },
                    ))
                });
                // As tall as the button either way, so the cards below stay put when it goes.
                div()
                    .flex()
                    .items_center()
                    .gap(space::M)
                    .min_h(theme::CONTROL)
                    .child(kit::note(text, *error).flex_1())
                    .children(back)
            }))
            .child(
                div()
                    .flex()
                    .when(wide, |el| el.items_start())
                    .when(!wide, |el| el.flex_col())
                    .gap(space::M)
                    .child(self.disk_categories(summary, wide, cx))
                    .child(self.disk_browser(summary, space_total, cx)),
            )
    }

    fn disk_categories(
        &self,
        summary: Option<&Summary>,
        wide: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let v = &self.pages.disk;
        let biggest = summary
            .map_or(1, |s| s.sizes.iter().copied().max().unwrap_or(1))
            .max(1) as f64;
        let rows = CATEGORIES.iter().enumerate().map(|(i, c)| {
            let on = Some(i) == v.category;
            let size = summary.map(|s| s.size(i));
            div()
                .id(("disk-cat", i))
                .flex()
                .items_center()
                .gap(space::S)
                .h(px(32.))
                .px(space::S)
                .rounded(theme::RADIUS)
                .cursor_pointer()
                .text_color(if on { fg() } else { muted() })
                .when(on, |el| {
                    el.bg(selected()).font_weight(gpui::FontWeight::MEDIUM)
                })
                .hover(|s| s.bg(selected()))
                .on_hover(cx.listener(move |d, over: &bool, _, cx| {
                    let h = over.then_some(i);
                    if d.pages.disk.hover != h {
                        d.pages.disk.hover = h;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
                    d.pages.disk.select(i);
                    cx.notify();
                }))
                .child(swatch(c.color))
                .child(div().flex_1().min_w(px(0.)).truncate().child(c.name))
                .child(
                    cell(76.)
                        .text_color(fg())
                        .child(size.map_or("—".into(), |s| bytes(s as f64))),
                )
                .child(dots(size.unwrap_or(0) as f64, biggest, c.color, 6.))
        });
        let blocked = summary.map_or(0, |s| s.blocked);
        card()
            .when(wide, |el| el.w(px(SIDE)).flex_shrink_0())
            .px(space::S)
            .py(space::M)
            .child(subhead("Categories"))
            .child(
                div()
                    .flex()
                    // Above the folders, two to a line, so the card stays short.
                    .when(wide, |el| el.flex_col())
                    .when(!wide, |el| el.grid().grid_cols(2).gap_x(space::M))
                    .gap_y(px(1.))
                    .children(rows),
            )
            .when(blocked > 0, |el| {
                el.child(
                    div()
                        .mt(space::M)
                        .mx(space::S)
                        .text_size(text::MICRO)
                        .text_color(muted())
                        .child(format!(
                            "{} folder{} could not be read and count as System data.",
                            kit::group_digits(blocked),
                            if blocked == 1 { "" } else { "s" }
                        )),
                )
            })
    }

    fn disk_browser(&self, summary: Option<&Summary>, total: u64, cx: &mut Context<Self>) -> Div {
        let v = &self.pages.disk;
        let Some(cat) = v.category else {
            return card()
                .flex_1()
                .min_w(px(0.))
                .child(empty(if v.running_here().is_some() {
                    "Measuring the disk. The first scan takes a while on a big disk."
                } else {
                    "Nothing measured yet."
                }));
        };
        let c = &CATEGORIES[cat];
        let layout = v.layout.as_ref();
        let tilde = |p: &Path| layout.map_or_else(|| p.display().to_string(), |l| l.tilde(p));
        let place = v
            .stack
            .last()
            .map_or_else(|| summary.map_or(0, |s| s.size(cat)), |l| l.size);
        let mut crumbs = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::XXS)
            .min_w(px(0.))
            .child(
                crumb("disk-crumb-top", Some(c.color), c.name, v.stack.is_empty()).on_click(
                    cx.listener(|d, _: &ClickEvent, _, cx| {
                        d.pages.disk.stack.clear();
                        d.pages.disk.shown = SHOWN;
                        cx.notify();
                    }),
                ),
            );
        for (k, l) in v.stack.iter().enumerate() {
            let name = if k == 0 {
                tilde(&l.path)
            } else {
                l.path.file_name().map_or_else(
                    || l.path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                )
            };
            crumbs = crumbs.child(div().text_color(muted()).child("/")).child(
                crumb(("disk-crumb", k), None, name, k + 1 == v.stack.len()).on_click(cx.listener(
                    move |d, _: &ClickEvent, _, cx| {
                        d.pages.disk.stack.truncate(k + 1);
                        d.pages.disk.shown = SHOWN;
                        cx.notify();
                    },
                )),
            );
        }
        let meta = div()
            .flex()
            .flex_shrink_0()
            .items_baseline()
            .gap(space::M)
            .child(div().font_weight(gpui::FontWeight::MEDIUM).child(
                if summary.is_some() || !v.stack.is_empty() {
                    bytes(place as f64)
                } else {
                    String::new()
                },
            ))
            .child(
                div()
                    .text_size(text::META)
                    .text_color(muted())
                    .child(format!(
                        "{} of the disk",
                        kit::share(place as f64, total as f64)
                    )),
            );
        let mut b = card()
            .flex_1()
            .min_w(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::M)
                    .min_h(px(20.))
                    .child(crumbs)
                    .child(meta),
            )
            .when(v.stack.is_empty(), |el| {
                el.child(
                    div()
                        .mt(space::XS)
                        .mx(px(6.))
                        .text_size(text::META)
                        .text_color(muted())
                        .child(c.blurb),
                )
            });

        let (lines, done) = v.lines();
        let now = storage::now();
        let labelled: Vec<(Line, Verdict, String)> = lines
            .into_iter()
            .map(|l| {
                let (verdict, reason) = storage::classify(&l.item(), cat, now);
                (l, verdict, reason)
            })
            .collect();
        let spare: u64 = labelled
            .iter()
            .filter(|(_, v, _)| matches!(v, Verdict::Junk | Verdict::Unused))
            .map(|(l, ..)| l.size)
            .sum();
        let clear = (v.stack.is_empty()
            && remove::clearable(cat)
            && summary.is_some_and(|s| s.size(cat) > 0))
        .then(|| self.clear_button(cat, cx));
        if spare > 0 || v.junk || clear.is_some() {
            b = b.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::S)
                    .min_h(px(28.))
                    .mt(space::M)
                    .mb(px(6.))
                    .child(
                        div()
                            .mr_auto()
                            .pl(px(6.))
                            .text_size(text::META)
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(warning_fg())
                            .child(if spare > 0 {
                                format!("{} probably not needed", bytes(spare as f64))
                            } else {
                                String::new()
                            }),
                    )
                    .when(spare > 0 || v.junk, |el| {
                        el.child(
                            tool_button("junk", None, "Only junk and unused", v.junk).on_click(
                                cx.listener(|d, _: &ClickEvent, _, cx| {
                                    d.pages.disk.junk = !d.pages.disk.junk;
                                    d.pages.disk.shown = SHOWN;
                                    cx.notify();
                                }),
                            ),
                        )
                    })
                    .children(clear),
            );
        } else {
            b = b.child(div().h(px(10.)));
        }
        let shown: Vec<&(Line, Verdict, String)> = labelled
            .iter()
            .filter(|(_, verdict, _)| !v.junk || matches!(verdict, Verdict::Junk | Verdict::Unused))
            .collect();
        let count = shown.len();
        let rows: Vec<Div> = shown
            .into_iter()
            .take(v.shown)
            .enumerate()
            .map(|(k, (line, verdict, reason))| {
                self.disk_row(k, line, *verdict, reason, place, c.color, cx)
            })
            .collect();
        let waiting = if v.running_here().is_some() && v.stack.is_empty() {
            "Measuring…"
        } else {
            "Measuring this folder…"
        };
        b.child(
            div()
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(kit::border())
                .children(rows)
                .when(count > v.shown, |el| {
                    el.child(more(
                        "more-disk",
                        count - v.shown,
                        SHOWN,
                        |d| d.pages.disk.shown += SHOWN,
                        cx,
                    ))
                })
                .when(!done, |el| el.child(empty(waiting)))
                .when(done && count == 0, |el| {
                    el.child(empty(if v.junk {
                        "Nothing labelled junk or unused here."
                    } else {
                        "Nothing here."
                    }))
                }),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn disk_row(
        &self,
        k: usize,
        line: &Line,
        verdict: Verdict,
        reason: &str,
        place: u64,
        tone: Rgb,
        cx: &mut Context<Self>,
    ) -> Div {
        let v = &self.pages.disk;
        let layout = v.layout.as_ref();
        let tilde = |p: &Path| layout.map_or_else(|| p.display().to_string(), |l| l.tilde(p));
        let base = |p: &Path| {
            p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        };
        let name = if line.count > 0 {
            if v.stack.is_empty() {
                format!(
                    "{} smaller files in {}",
                    kit::group_digits(line.count),
                    tilde(&line.path)
                )
            } else {
                format!("{} smaller files", kit::group_digits(line.count))
            }
        } else {
            let n = if v.stack.is_empty() {
                tilde(&line.path)
            } else {
                base(&line.path)
            };
            format!("{n}{}", if line.dir { "/" } else { "" })
        };
        let label = div()
            .flex()
            .items_center()
            .gap(space::S)
            .min_w(px(0.))
            .child(icon(if line.dir { "folder" } else { "file" }, muted()))
            .child(
                div()
                    .truncate()
                    .text_color(if line.count > 0 { muted() } else { fg() })
                    .child(name),
            );
        let path = line.path.clone();
        let opener = |el: Div| -> Div {
            if line.open.is_none() {
                return el;
            }
            let path = path.clone();
            div().min_w(px(0.)).child(
                el.id(("disk-open", k))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
                        let line = d
                            .pages
                            .disk
                            .lines()
                            .0
                            .into_iter()
                            .find(|l| l.path == path && l.count == 0);
                        if let Some(l) = line {
                            d.pages.disk.open(&l);
                        }
                        cx.notify();
                    })),
            )
        };
        let mut name_col = div()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(space::S)
            .child(opener(label));
        if let Some(t) = verdict.tag() {
            name_col = name_col.child(tag(t, matches!(verdict, Verdict::Junk | Verdict::Unused)));
        }
        let walked = layout.map_or_else(|| line.path.clone(), |l| l.walked(&line.path));
        let reveal = if line.dir || line.count > 0 {
            walked
        } else {
            walked
                .parent()
                .map_or_else(|| walked.clone(), Path::to_path_buf)
        };
        let main = columns()
            .child(name_col)
            .child(cell(COLS[0]).child(bytes(line.size as f64)))
            .child(dots(line.size as f64, place as f64, tone, 6.))
            .child(small(COLS[2], kit::share(line.size as f64, place as f64)))
            .child(small(
                COLS[3],
                line.used.map_or(String::new(), |u| {
                    storage::short_age(storage::now().saturating_sub(u.at))
                }),
            ))
            .child(
                cell(COLS[4])
                    .relative()
                    .gap(space::XXS)
                    .child(kit::on_row_hover(
                        icon_button(("disk-reveal", k), "files", true)
                            .tooltip(kit::tip("Show in the file manager"))
                            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                cx.open_with_system(&reveal)
                            })),
                    ))
                    .child(self.trash_button(k, line, cx)),
            );
        let mut lines = Vec::new();
        if !reason.is_empty() {
            lines.push(div().child(reason.to_string()));
        }
        if let Some(c) = &line.culprit {
            if let Some(last) = c.chain.last() {
                let (mut text, mut runs) = kit::rich_text(vec![
                    ("└ mostly in".into(), false),
                    (relative(&last.path, &line.path, last.dir), true),
                    (
                        format!(
                            "{} · {}",
                            bytes(last.size as f64),
                            kit::share(last.size as f64, line.size as f64)
                        ),
                        false,
                    ),
                ]);
                // "Go there" ends the same paragraph, so the line wraps as one piece of text.
                let link = line.open.is_some().then(|| {
                    text.push_str("   ");
                    let at = text.len()..text.len() + "Go there".len();
                    text.push_str("Go there");
                    let style = gpui::HighlightStyle {
                        color: Some(fg()),
                        font_weight: Some(gpui::FontWeight::MEDIUM),
                        underline: Some(gpui::UnderlineStyle {
                            thickness: px(1.),
                            ..Default::default()
                        }),
                        ..Default::default()
                    };
                    runs.push((at.clone(), style));
                    at
                });
                let styled = gpui::StyledText::new(text).with_highlights(runs);
                lines.push(div().min_w(px(0.)).child(match link {
                    Some(at) => {
                        let path = line.path.clone();
                        let this = cx.entity().downgrade();
                        gpui::InteractiveText::new(("go", k), styled)
                            .on_click(vec![at], move |_, _, cx| {
                                this.update(cx, |d, cx| {
                                    let line = d
                                        .pages
                                        .disk
                                        .lines()
                                        .0
                                        .into_iter()
                                        .find(|l| l.path == path && l.count == 0);
                                    if let Some(l) = line {
                                        d.pages.disk.go_there(&l);
                                    }
                                    cx.notify();
                                })
                                .ok();
                            })
                            .into_any_element()
                    }
                    None => styled.into_any_element(),
                }));
            } else if c.top.len() > 1 {
                let mut parts = vec![("└ spread over".to_string(), false)];
                for (i, t) in c.top.iter().enumerate() {
                    parts.push((base(&t.path), true));
                    parts.push((
                        format!(
                            "{}{}",
                            bytes(t.size as f64),
                            if i + 1 < c.top.len() { "," } else { "" }
                        ),
                        false,
                    ));
                }
                lines.push(rich(parts));
            }
        }
        let removing = v
            .action
            .as_ref()
            .is_some_and(|a| a.key == line.path.to_string_lossy());
        row(main, lines).when(removing, |el| el.opacity(0.45))
    }

    /// Move to Trash (or Delete for good in Caches and the Trash): the first press arms it, the second acts.
    fn trash_button(&self, k: usize, line: &Line, cx: &mut Context<Self>) -> gpui::AnyElement {
        let v = &self.pages.disk;
        let Some(cat) = v.category else {
            return div().into_any_element();
        };
        let for_good = remove::deletes_for_good(cat);
        let verb = if for_good {
            "Delete for good"
        } else {
            "Move to Trash"
        };
        if let Some(why) = v.blocked(line, cat) {
            return kit::on_row_hover(icon_button(("disk-trash-off", k), "trash", false))
                .tooltip(kit::tip(why))
                .into_any_element();
        }
        if v.busy() {
            let why = if v.running.is_some() {
                "Wait for the scan to finish."
            } else {
                "Wait for the current removal to finish."
            };
            return kit::on_row_hover(icon_button(("disk-trash-wait", k), "trash", false))
                .tooltip(kit::tip(why))
                .into_any_element();
        }
        let key = format!("trash:{}", line.path.display());
        let path = line.path.clone();
        let on_click = cx.listener({
            let key = key.clone();
            move |d, _: &ClickEvent, _, cx| {
                if d.press(&key) {
                    let line = d
                        .pages
                        .disk
                        .lines()
                        .0
                        .into_iter()
                        .find(|l| l.path == path && l.count == 0);
                    if let Some(l) = line {
                        d.pages.disk.remove(&l, cat);
                    }
                }
                cx.notify();
            }
        });
        if self.armed(&key) {
            // The confirm button covers the right of the row instead of pushing the columns over.
            // An opaque backing, so the tinted button does not show the icons under it.
            div()
                .absolute()
                .right_0()
                .rounded(theme::RADIUS)
                .bg(p().surface)
                .child(
                    kit::armed(tool_button(
                        ("disk-trash", k),
                        None,
                        format!("{verb}?"),
                        false,
                    ))
                    .on_click(on_click),
                )
                .into_any_element()
        } else {
            kit::on_row_hover(icon_button(("disk-trash", k), "trash", true))
                .tooltip(kit::tip(verb))
                .on_click(on_click)
                .into_any_element()
        }
    }

    /// "Clear all caches" or "Empty the Trash", armed by the first press.
    fn clear_button(&self, cat: usize, cx: &mut Context<Self>) -> gpui::AnyElement {
        let v = &self.pages.disk;
        let key = format!("clear:{cat}");
        let trash = cat == TRASH;
        let lower = CATEGORIES[cat].name.to_lowercase();
        if v.action.as_ref().is_some_and(|a| a.key == key) {
            return tool_button(
                "disk-clear",
                None,
                if trash { "Emptying…" } else { "Clearing…" },
                false,
            )
            .child(kit::spinner())
            .into_any_element();
        }
        if v.busy() {
            return tool_button(
                "disk-clear",
                None,
                if trash {
                    "Empty the Trash".to_string()
                } else {
                    format!("Clear all {lower}")
                },
                false,
            )
            .opacity(0.64)
            .tooltip(kit::tip("Wait for the scan or removal to finish."))
            .into_any_element();
        }
        let armed = self.armed(&key);
        let label = match (armed, trash) {
            (true, true) => "Empty the Trash for good?".to_string(),
            (true, false) => format!("Delete all {lower} for good?"),
            (false, true) => "Empty the Trash".to_string(),
            (false, false) => format!("Clear all {lower}"),
        };
        let b = tool_button("disk-clear", None, label, false).on_click(cx.listener(
            move |d, _: &ClickEvent, _, cx| {
                if d.press(&format!("clear:{cat}")) {
                    d.pages.disk.clear(cat);
                }
                cx.notify();
            },
        ));
        if armed {
            kit::armed(b).into_any_element()
        } else {
            b.text_color(kit::error_fg()).into_any_element()
        }
    }
}
