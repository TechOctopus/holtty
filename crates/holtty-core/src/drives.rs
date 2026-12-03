//! The drives the Disk page can switch between, after fix-storage's drive list: the drive holding your home folder first, then other drives with files on them, Windows
//! partitions and other Linux installs (look only), and boot partitions (look only). Network, memory and
//! container filesystems are left out.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Holds your home folder or the system.
    Main,
    /// Another drive with your files.
    Data,
    /// A Windows system partition, seen from Linux.
    Windows,
    /// Another Linux install's root.
    Linux,
    /// /boot, /boot/efi or an EFI partition.
    Boot,
}

#[derive(Clone, Debug)]
pub struct Drive {
    /// Unique per filesystem.
    pub id: String,
    /// What its button says: the mount point, a label, a volume name.
    pub name: String,
    /// The mount people know (the one holding home, else the filesystem's own).
    pub mount: String,
    /// Where the whole filesystem is visible; the walk starts here.
    pub top: PathBuf,
    pub fstype: String,
    pub read_only: bool,
    pub kind: Kind,
    pub total: u64,
    pub used: u64,
    pub available: u64,
}

impl Drive {
    /// Why nothing may be removed from it, if nothing may.
    pub fn look_only(&self) -> Option<String> {
        match self.kind {
            Kind::Windows => Some("Windows partition, look only · clean it up from Windows".into()),
            Kind::Linux => Some("Another Linux install, look only · clean it up from that system".into()),
            Kind::Boot => Some(
                "Boot partition, look only · removing files here can stop your computer from starting".into(),
            ),
            _ if self.read_only => Some(if self.fstype.contains("ntfs") || self.fstype == "fuseblk" {
                "Mounted read-only · Windows may be hibernated (fast startup); shut Windows down fully to write here"
                    .into()
            } else {
                "This drive is mounted read-only".into()
            }),
            _ => None,
        }
    }
}

/// The drives, the one holding `home` first.
pub fn list(home: &Path) -> Vec<Drive> {
    #[cfg(target_os = "linux")]
    {
        linux(home)
    }
    #[cfg(not(target_os = "linux"))]
    {
        others(home)
    }
}

fn order(k: Kind) -> u8 {
    match k {
        Kind::Main => 0,
        Kind::Data => 1,
        Kind::Windows => 2,
        Kind::Linux => 3,
        Kind::Boot => 4,
    }
}

fn sort(drives: &mut [Drive]) {
    drives.sort_by(|a, b| {
        order(a.kind)
            .cmp(&order(b.kind))
            .then_with(|| a.mount.cmp(&b.mount))
    });
}

/* ---------- Linux: from the mount table ---------- */

#[cfg(target_os = "linux")]
struct Mount {
    /// major:minor, the same for every mount of one filesystem.
    id: String,
    root: String,
    point: String,
    fstype: String,
    source: String,
    read_only: bool,
}

/// Filesystems that hold files on a disk.
#[cfg(target_os = "linux")]
const DISK_FS: [&str; 20] = [
    "ext2", "ext3", "ext4", "xfs", "btrfs", "f2fs", "jfs", "reiserfs", "zfs", "bcachefs", "nilfs2",
    "ntfs", "ntfs3", "fuseblk", "exfat", "vfat", "msdos", "hfsplus", "hfs", "apfs",
];

/// Mount points of container runtimes and the system, not the user's drives.
#[cfg(target_os = "linux")]
fn not_a_drive(point: &str) -> bool {
    let under = |p: &str| point == p || point.starts_with(&format!("{p}/"));
    ["/proc", "/sys", "/dev", "/snap"].iter().any(|p| under(p))
        || [
            "/var/lib/docker/",
            "/var/lib/containers/",
            "/var/lib/kubelet/",
            "/run/containerd",
            "/run/docker",
        ]
        .iter()
        .any(|p| point.starts_with(p))
        || (point.starts_with("/run/user/") && (point.contains("/doc") || point.contains("/gvfs")))
}

#[cfg(target_os = "linux")]
fn mounts() -> Vec<Mount> {
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let f: Vec<&str> = left.split(' ').collect();
            let r: Vec<&str> = right.split(' ').collect();
            let options = f.get(5)?;
            let ro = |o: &str| o.split(',').any(|x| x == "ro");
            Some(Mount {
                id: f.get(2)?.to_string(),
                root: unescape(f.get(3)?),
                point: unescape(f.get(4)?),
                fstype: r.first()?.to_string(),
                source: unescape(r.get(1)?),
                read_only: ro(options) || r.get(2).is_some_and(|s| ro(s)),
            })
        })
        .collect()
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

/// Filesystem labels, by device path.
#[cfg(target_os = "linux")]
fn labels() -> std::collections::HashMap<PathBuf, String> {
    let mut out = std::collections::HashMap::new();
    for e in std::fs::read_dir("/dev/disk/by-label")
        .into_iter()
        .flatten()
        .flatten()
    {
        if let Ok(dev) = std::fs::canonicalize(e.path()) {
            let label = e.file_name().to_string_lossy().replace("\\x20", " ");
            out.insert(dev, label);
        }
    }
    out
}

#[cfg(unix)]
fn space(path: &Path) -> (u64, u64, u64) {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return (0, 0, 0);
    };
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return (0, 0, 0);
    }
    let frag = s.f_frsize as u64;
    let total = s.f_blocks as u64 * frag;
    let available = (s.f_bavail as u64 * frag).min(total);
    // As the Storage card counts it: what is not available to you is in use.
    (total, total - available, available)
}

#[cfg(target_os = "linux")]
fn linux(home: &Path) -> Vec<Drive> {
    use std::collections::HashMap;
    let all = mounts();
    let within = |path: &str, folder: &str| {
        folder == "/" || path == folder || path.starts_with(&format!("{folder}/"))
    };
    let home_str = home.to_string_lossy();
    let home_mount = all
        .iter()
        .filter(|m| within(&home_str, &m.point))
        .max_by_key(|m| m.point.len());
    // A later mount on the same point hides an earlier one.
    let mut visible: Vec<&Mount> = Vec::new();
    for m in &all {
        visible.retain(|v| v.point != m.point);
        visible.push(m);
    }
    let mut groups: HashMap<&str, Vec<&Mount>> = HashMap::new();
    for m in visible {
        if DISK_FS.contains(&m.fstype.as_str()) && !not_a_drive(&m.point) {
            groups.entry(&m.id).or_default().push(m);
        }
    }
    let labels = labels();
    let mut drives = Vec::new();
    for (id, mut list) in groups {
        list.sort_by(|a, b| {
            a.point
                .len()
                .cmp(&b.point.len())
                .then_with(|| a.point.cmp(&b.point))
        });
        let is_home = home_mount.is_some_and(|h| h.id == id);
        let is_system = list.iter().any(|m| m.point == "/");
        // Show the mount people know: the one holding home, else "/", else the whole filesystem's.
        let shown = list
            .iter()
            .find(|m| is_home && home_mount.is_some_and(|h| h.point == m.point))
            .or_else(|| list.iter().find(|m| m.point == "/"))
            .or_else(|| list.iter().find(|m| m.root == "/"))
            .copied()
            .unwrap_or(list[0]);
        let top = PathBuf::from(&list.iter().find(|m| m.root == "/").unwrap_or(&shown).point);
        let exists = |p: &str| top.join(p).exists();
        let kind = if is_home || is_system {
            Kind::Main
        } else if exists("Windows/System32") {
            Kind::Windows
        } else if list
            .iter()
            .any(|m| ["/boot", "/boot/efi", "/efi"].contains(&m.point.as_str()))
            || (["vfat", "msdos"].contains(&shown.fstype.as_str()) && exists("EFI"))
        {
            Kind::Boot
        } else if exists("etc/os-release") && exists("usr") {
            Kind::Linux
        } else {
            Kind::Data
        };
        let label = std::fs::canonicalize(&shown.source)
            .ok()
            .and_then(|d| labels.get(&d).cloned())
            .unwrap_or_default();
        let point = shown.point.clone();
        let name = match kind {
            Kind::Windows if !label.is_empty() => label,
            Kind::Windows => "windows".into(),
            Kind::Main | Kind::Boot => point.clone(),
            _ => {
                // Removable drives are mounted at /run/media/<you>/<label> or /media/…: the label is the name.
                let removable = point.starts_with("/run/media/") || point.starts_with("/media/");
                if removable {
                    Path::new(&point)
                        .file_name()
                        .map_or_else(|| point.clone(), |n| n.to_string_lossy().into_owned())
                } else if kind == Kind::Linux && !label.is_empty() {
                    label
                } else {
                    point.clone()
                }
            }
        };
        let (total, used, available) = space(Path::new(&point));
        drives.push(Drive {
            id: id.to_string(),
            name,
            mount: point,
            top,
            fstype: shown.fstype.clone(),
            read_only: shown.read_only,
            kind,
            total,
            used,
            available,
        });
    }
    // The drive holding home first among the main ones.
    sort(&mut drives);
    if let Some(i) = drives
        .iter()
        .position(|d| home_mount.is_some_and(|h| d.mount == h.point))
    {
        let d = drives.remove(i);
        drives.insert(0, d);
    }
    drives
}

/* ---------- macOS and Windows: from sysinfo ---------- */

#[cfg(not(target_os = "linux"))]
fn others(home: &Path) -> Vec<Drive> {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return Vec::new();
    };
    let main = disks
        .iter()
        .filter(|d| d.total_space() > 0 && home.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.mount_point().to_path_buf());
    let mut drives = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for d in disks.iter().filter(|d| d.total_space() > 0) {
        let point = d.mount_point().to_path_buf();
        let is_main = Some(&point) == main.as_ref();
        // On a Mac, the startup disk and the volumes you plug in; the system's own volumes stay out.
        if cfg!(target_os = "macos") && !is_main {
            let name = point
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !point.starts_with("/Volumes/")
                || name.starts_with("com.apple")
                || name == "Recovery"
            {
                continue;
            }
        }
        if !seen.insert(point.clone()) {
            continue;
        }
        let mount = point.display().to_string();
        let volume = d.name().to_string_lossy().into_owned();
        let kind = if is_main {
            Kind::Main
        } else if cfg!(target_os = "windows") && point.join("Windows").join("System32").exists() {
            Kind::Windows
        } else {
            Kind::Data
        };
        let name = if cfg!(target_os = "macos") {
            if is_main {
                if volume.is_empty() {
                    "Macintosh HD".into()
                } else {
                    volume
                }
            } else {
                point
                    .file_name()
                    .map_or_else(|| mount.clone(), |n| n.to_string_lossy().into_owned())
            }
        } else if volume.is_empty() {
            mount.clone()
        } else {
            format!("{} {volume}", mount.trim_end_matches('\\'))
        };
        // A Mac starts from a sealed, read-only system volume; your files are on the Data volume beside
        // it, which / shows through firmlinks. Whether they can be changed is up to that one.
        let read_only = if cfg!(target_os = "macos") && point == Path::new("/") {
            disks
                .iter()
                .find(|v| v.mount_point() == Path::new("/System/Volumes/Data"))
                .is_some_and(|v| v.is_read_only())
        } else {
            d.is_read_only()
        };
        let total = d.total_space();
        let available = d.available_space().min(total);
        drives.push(Drive {
            id: mount.clone(),
            name,
            mount,
            top: point,
            fstype: d.file_system().to_string_lossy().into_owned(),
            // A Mac starts from a sealed, read-only system volume; your files are on the Data volume
            // beside it, which / shows through firmlinks. Whether they can be changed is up to that one.
            read_only,
            kind,
            total,
            used: total - available,
            available,
        });
    }
    sort(&mut drives);
    drives
}

/// The space on a drive now, for one that is not the Storage card's.
pub fn space_of(mount: &str) -> Option<(u64, u64, u64)> {
    #[cfg(unix)]
    {
        Some(space(Path::new(mount))).filter(|s| s.0 > 0)
    }
    #[cfg(not(unix))]
    {
        let disks = sysinfo::Disks::new_with_refreshed_list().ok()?;
        let d = disks.iter().find(|d| d.mount_point() == Path::new(mount))?;
        let total = d.total_space();
        let available = d.available_space().min(total);
        Some((total, total - available, available))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn lists_the_drive_holding_home_first() {
        let home = std::env::home_dir().unwrap();
        let drives = list(&home);
        let first = drives.first().expect("a drive");
        assert_eq!(first.kind, Kind::Main);
        assert!(home.starts_with(&first.mount), "{first:?}");
        assert!(first.total > 0 && first.used <= first.total);
        assert!(
            drives
                .iter()
                .all(|d| !d.mount.starts_with("/proc") && !d.mount.starts_with("/snap/"))
        );
        assert_eq!(unescape("/media/My\\040Disk"), "/media/My Disk");
    }
}
