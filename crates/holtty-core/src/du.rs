//! What fills the drive: the folders on one disk with their sizes, for the Disk page (opened from the
//! Storage card). The walk stays on the disk it starts on, counts the space files take on disk (not their
//! length), counts hard-linked files once, and skips folders it may not read.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Files kept by name in each folder, if they are at least `BIG`; the rest are summed. Keeping every
/// small file's name would cost hundreds of MiB on a disk with millions of files.
const FILES: usize = 8;
const BIG: u64 = 512 * 1024;

/// How far a scan is, read while it runs.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    /// Bytes on disk, this folder and everything under it.
    pub size: u64,
    pub dirs: Vec<usize>,
    /// The largest files directly in this folder, largest first.
    pub files: Vec<(String, u64)>,
    /// The other files directly in this folder: how many and their size.
    pub rest: (u64, u64),
    /// The folder could not be listed (no permission).
    pub unreadable: bool,
}

pub struct Tree {
    pub root: PathBuf,
    pub nodes: Vec<Node>,
    pub files: u64,
    pub unreadable: u64,
    pub took: Duration,
    pub at: Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Dir(usize),
    File(String, u64),
    /// `count` smaller files.
    Rest {
        count: u64,
        size: u64,
    },
}

impl Tree {
    pub const ROOT: usize = 0;

    pub fn path(&self, dir: usize) -> PathBuf {
        let mut names = Vec::new();
        let mut at = Some(dir);
        while let Some(i) = at {
            if i != Self::ROOT {
                names.push(self.nodes[i].name.as_str());
            }
            at = self.nodes[i].parent;
        }
        names.iter().rev().fold(self.root.clone(), |p, n| p.join(n))
    }

    /// The folder at `path`, if the walk went there.
    pub fn find(&self, path: &Path) -> Option<usize> {
        let rest = path.strip_prefix(&self.root).ok()?;
        let mut at = Self::ROOT;
        for part in rest.components() {
            let std::path::Component::Normal(name) = part else {
                return None;
            };
            at = *self.nodes[at]
                .dirs
                .iter()
                .find(|&&d| *self.nodes[d].name == *name)?;
        }
        Some(at)
    }

    /// What is directly in a folder, largest first.
    pub fn entries(&self, dir: usize) -> Vec<(Entry, u64)> {
        let n = &self.nodes[dir];
        let mut out: Vec<(Entry, u64)> = n
            .dirs
            .iter()
            .map(|&d| (Entry::Dir(d), self.nodes[d].size))
            .chain(
                n.files
                    .iter()
                    .map(|(name, size)| (Entry::File(name.clone(), *size), *size)),
            )
            .collect();
        if n.rest.0 > 0 {
            out.push((
                Entry::Rest {
                    count: n.rest.0,
                    size: n.rest.1,
                },
                n.rest.1,
            ));
        }
        out.sort_by_key(|e| std::cmp::Reverse(e.1));
        out
    }
}

struct Queue {
    jobs: Vec<(usize, PathBuf)>,
    busy: usize,
}

struct Walk<'a> {
    nodes: Mutex<Vec<Node>>,
    queue: Mutex<Queue>,
    ready: Condvar,
    progress: &'a Progress,
    unreadable: AtomicU64,
    disk: Disk,
    seen: Mutex<std::collections::HashSet<(u64, u64)>>,
}

/// Walk `root` with a few threads. `None` when cancelled.
pub fn scan(root: &Path, progress: &Progress) -> Option<Tree> {
    let started = Instant::now();
    let walk = Walk {
        nodes: Mutex::new(vec![Node {
            name: root.display().to_string(),
            ..Node::default()
        }]),
        queue: Mutex::new(Queue {
            jobs: vec![(Tree::ROOT, root.to_path_buf())],
            busy: 0,
        }),
        ready: Condvar::new(),
        progress,
        unreadable: AtomicU64::new(0),
        disk: Disk::of(root),
        seen: Mutex::default(),
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| walk.work());
        }
    });
    if progress.cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut nodes = walk.nodes.into_inner().ok()?;
    // A child always comes after its parent, so one backward pass adds every folder into its parent.
    for i in (1..nodes.len()).rev() {
        let (size, parent) = (nodes[i].size, nodes[i].parent);
        if let Some(p) = parent {
            nodes[p].size += size;
        }
    }
    Some(Tree {
        root: root.to_path_buf(),
        nodes,
        files: progress.files.load(Ordering::Relaxed),
        unreadable: walk.unreadable.load(Ordering::Relaxed),
        took: started.elapsed(),
        at: Instant::now(),
    })
}

impl Walk<'_> {
    fn work(&self) {
        loop {
            let job = {
                let Ok(mut q) = self.queue.lock() else { return };
                loop {
                    if self.progress.cancel.load(Ordering::Relaxed) {
                        q.jobs.clear();
                    }
                    if let Some(job) = q.jobs.pop() {
                        q.busy += 1;
                        break job;
                    }
                    if q.busy == 0 {
                        self.ready.notify_all();
                        return;
                    }
                    let Ok(next) = self.ready.wait(q) else { return };
                    q = next;
                }
            };
            let (index, path) = job;
            let listed = self.list(&path);
            let mut jobs = Vec::new();
            if let Ok(mut nodes) = self.nodes.lock() {
                match listed {
                    Some(l) => {
                        let first = nodes.len();
                        for (k, name) in l.dirs.iter().enumerate() {
                            jobs.push((first + k, path.join(name)));
                        }
                        nodes.extend(l.dirs.into_iter().map(|name| Node {
                            name,
                            parent: Some(index),
                            ..Node::default()
                        }));
                        let n = &mut nodes[index];
                        n.dirs = (first..first + jobs.len()).collect();
                        n.size += l.size;
                        n.files = l.files;
                        n.rest = l.rest;
                    }
                    None => {
                        nodes[index].unreadable = true;
                        self.unreadable.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            if let Ok(mut q) = self.queue.lock() {
                q.busy -= 1;
                let more = !jobs.is_empty();
                q.jobs.extend(jobs);
                if more || q.busy == 0 {
                    self.ready.notify_all();
                }
            }
        }
    }

    /// One folder: its subfolders by name, and its files. `None` when it may not be read.
    fn list(&self, path: &Path) -> Option<Listing> {
        let mut l = Listing::default();
        for entry in fs::read_dir(path).ok()?.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = meta.file_type();
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if self.disk.holds(&meta) {
                    l.size += on_disk(&meta);
                    l.dirs.push(name);
                }
                continue;
            }
            if links(&meta) > 1 {
                let Ok(mut seen) = self.seen.lock() else {
                    continue;
                };
                if !seen.insert(id(&meta)) {
                    continue;
                }
            }
            let size = on_disk(&meta);
            l.size += size;
            self.progress.files.fetch_add(1, Ordering::Relaxed);
            self.progress.bytes.fetch_add(size, Ordering::Relaxed);
            l.files.push((name, size));
        }
        l.files.sort_by_key(|f| std::cmp::Reverse(f.1));
        let keep = l
            .files
            .iter()
            .take(FILES)
            .take_while(|f| f.1 >= BIG)
            .count();
        let rest = l.files.split_off(keep);
        l.rest = (rest.len() as u64, rest.iter().map(|f| f.1).sum());
        l.files.shrink_to_fit();
        Some(l)
    }
}

#[derive(Default)]
struct Listing {
    dirs: Vec<String>,
    files: Vec<(String, u64)>,
    rest: (u64, u64),
    size: u64,
}

#[cfg(unix)]
fn on_disk(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.blocks() * 512
}
#[cfg(not(unix))]
fn on_disk(meta: &fs::Metadata) -> u64 {
    meta.len()
}

#[cfg(unix)]
fn links(meta: &fs::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    meta.nlink()
}
#[cfg(not(unix))]
fn links(_: &fs::Metadata) -> u64 {
    1
}

#[cfg(unix)]
fn id(meta: &fs::Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}
#[cfg(not(unix))]
fn id(_: &fs::Metadata) -> (u64, u64) {
    (0, 0)
}

/// Which folders belong to the disk being walked. Another filesystem mounted inside it (/proc, a USB drive,
/// a network share) is left out; on Linux, other mounts of the same device (btrfs subvolumes) stay in.
struct Disk {
    #[cfg(unix)]
    dev: Option<u64>,
    /// Devices mounted from elsewhere.
    #[cfg(unix)]
    foreign: std::collections::HashSet<u64>,
}

impl Disk {
    #[cfg(unix)]
    fn of(root: &Path) -> Self {
        use std::os::unix::fs::MetadataExt;
        let dev = fs::metadata(root).ok().map(|m| m.dev());
        Disk {
            dev,
            foreign: foreign_mounts(root),
        }
    }
    #[cfg(not(unix))]
    fn of(_: &Path) -> Self {
        Disk {}
    }

    #[cfg(unix)]
    fn holds(&self, meta: &fs::Metadata) -> bool {
        use std::os::unix::fs::MetadataExt;
        let d = meta.dev();
        Some(d) == self.dev || (cfg!(target_os = "linux") && !self.foreign.contains(&d))
    }
    #[cfg(not(unix))]
    fn holds(&self, _: &fs::Metadata) -> bool {
        true
    }
}

/// Linux: the devices of every mount whose source differs from the one `root` is mounted from.
#[cfg(target_os = "linux")]
fn foreign_mounts(root: &Path) -> std::collections::HashSet<u64> {
    let Ok(text) = fs::read_to_string("/proc/self/mountinfo") else {
        return Default::default();
    };
    // id parent major:minor root mountpoint options [optional…] - fstype source superoptions
    let mounts: Vec<(u64, String, String)> = text
        .lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let f: Vec<&str> = left.split(' ').collect();
            let (major, minor) = f.get(2)?.split_once(':')?;
            let (major, minor): (u64, u64) = (major.parse().ok()?, minor.parse().ok()?);
            let mut r = right.split(' ');
            let source = format!("{} {}", r.next()?, r.next()?);
            Some((makedev(major, minor), unescape(f.get(4)?), source))
        })
        .collect();
    let root = root.to_string_lossy();
    let Some(own) = mounts
        .iter()
        .filter(|m| root.starts_with(m.1.as_str()))
        .max_by_key(|m| m.1.len())
        .map(|m| m.2.clone())
    else {
        return Default::default();
    };
    mounts
        .into_iter()
        .filter(|m| m.2 != own)
        .map(|m| m.0)
        .collect()
}
#[cfg(all(unix, not(target_os = "linux")))]
fn foreign_mounts(_: &Path) -> std::collections::HashSet<u64> {
    Default::default()
}

#[cfg(target_os = "linux")]
fn makedev(major: u64, minor: u64) -> u64 {
    ((major & 0xffff_f000) << 32)
        | ((major & 0xfff) << 8)
        | ((minor & 0xffff_ff00) << 12)
        | (minor & 0xff)
}

/// mountinfo writes spaces and a few other bytes as octal escapes ("\040").
#[cfg(target_os = "linux")]
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\'
            && i + 3 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 4], 8)
        {
            out.push(v);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_add_up_to_the_root() {
        let dir = std::env::temp_dir().join(format!("holtty-du-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a/b")).unwrap();
        fs::write(dir.join("a/b/big"), vec![1u8; 200_000]).unwrap();
        fs::write(dir.join("a/small"), vec![1u8; 10_000]).unwrap();
        for i in 0..10 {
            fs::write(dir.join(format!("f{i}")), vec![1u8; 600_000]).unwrap();
        }
        fs::write(dir.join("tiny"), vec![1u8; 5_000]).unwrap();
        let tree = scan(&dir, &Progress::default()).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        let root = &tree.nodes[Tree::ROOT];
        let a = root.dirs[0];
        assert_eq!(tree.nodes[a].name, "a");
        assert!(tree.nodes[a].size >= 210_000, "{}", tree.nodes[a].size);
        assert!(root.size >= tree.nodes[a].size + 6_000_000);
        // The eight biggest by name; two more of the big ones and the tiny one summed.
        assert_eq!(root.files.len(), FILES);
        assert_eq!(root.rest.0, 3);
        // Small files are only counted.
        assert!(tree.nodes[a].files.is_empty());
        assert_eq!(tree.nodes[a].rest.0, 1);
        assert_eq!(tree.path(tree.nodes[a].dirs[0]), dir.join("a/b"));
        let entries = tree.entries(Tree::ROOT);
        assert_eq!(entries.len(), FILES + 2);
        assert!(entries.iter().any(|e| e.0 == Entry::Dir(a)));
        assert!(entries.windows(2).all(|w| w[0].1 >= w[1].1));
    }
}
