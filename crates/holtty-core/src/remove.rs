//! Removing what fills the disk, with fix-storage's rules (github.com/govijr/fix-storage, MIT): things go to
//! the Trash, where they can be put back, except caches and what is already
//! in the Trash, which are deleted for good. Folders the system or your account needs, anything a package
//! manager owns and anything outside the folders the scan looks at are never removed. Every removal is
//! checked again here, whatever the page asked for.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::storage::{CACHES, Layout, SYSTEM, TRASH};

const MAC: bool = cfg!(target_os = "macos");
const WINDOWS: bool = cfg!(target_os = "windows");

fn os_name() -> &'static str {
    if MAC {
        "macOS"
    } else if WINDOWS {
        "Windows"
    } else {
        "Linux"
    }
}

/// Caches and the Trash are deleted for good; everything else goes to the Trash.
pub fn deletes_for_good(category: usize) -> bool {
    category == CACHES || category == TRASH
}

/// The categories that can be cleared at once.
pub fn clearable(category: usize) -> bool {
    deletes_for_good(category)
}

/// Linux folders a package manager or the system owns: what is inside is removed with that tool.
const LINUX_MANAGED: [&str; 23] = [
    "/usr",
    "/etc",
    "/boot",
    "/efi",
    "/var",
    "/opt",
    "/root",
    "/bin",
    "/sbin",
    "/lib",
    "/lib32",
    "/lib64",
    "/libx32",
    "/proc",
    "/sys",
    "/dev",
    "/snap",
    "/nix",
    "/.snapshots",
    "/timeshift",
    "/swapfile",
    "/swap",
    "/home/linuxbrew",
];

/// Folders whose removal would break the system or your account, whatever is inside.
fn protected(layout: &Layout) -> Vec<PathBuf> {
    let home = &layout.home;
    let h = |p: &str| home.join(p);
    let mut v: Vec<PathBuf> = layout.roots.iter().map(|r| r.path.clone()).collect();
    v.extend([PathBuf::from("/"), home.clone(), layout.top.clone()]);
    if MAC {
        for p in [
            "/System",
            "/Library",
            "/usr",
            "/usr/local/bin",
            "/usr/local/lib",
            "/opt/homebrew/bin",
            "/opt/homebrew/lib",
        ] {
            v.push(PathBuf::from(p));
        }
        for p in [
            "Library",
            "Library/Keychains",
            "Library/Preferences",
            "Library/Mail",
            "Library/Messages",
            "Library/Accounts",
            "Library/Cookies",
            "Library/Calendars",
            "Library/Safari",
            "Library/Photos",
            "Library/Biome",
        ] {
            v.push(h(p));
        }
    } else if WINDOWS {
        for p in [
            "AppData",
            "AppData\\Local",
            "AppData\\Roaming",
            "AppData\\LocalLow",
        ] {
            v.push(h(p));
        }
    } else {
        v.push(PathBuf::from("/home"));
        for p in [
            ".local",
            ".local/share",
            ".config",
            ".local/share/Trash",
            ".local/share/keyrings",
            ".local/share/kwalletd",
            ".gnupg",
            ".ssh",
            ".pki",
            ".password-store",
            ".mozilla",
            ".thunderbird",
            ".config/google-chrome",
            ".config/chromium",
            ".config/BraveSoftware",
        ] {
            v.push(h(p));
        }
    }
    v
}

/// Why Holtty will not remove `path` (of `category`), or `None` when it may.
pub fn cannot_remove(path: &Path, category: usize, layout: &Layout) -> Option<String> {
    if category == SYSTEM {
        return Some(format!(
            "{} manages System data · the label says how to shrink it.",
            os_name()
        ));
    }
    if let Some(why) = &layout.look_only {
        return Some(format!("{why}."));
    }
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Some("Not a real path.".into());
    }
    if protected(layout).iter().any(|p| p == path) {
        return Some(format!("{} or your account needs this folder.", os_name()));
    }
    let s = path.to_string_lossy();
    if MAC {
        if s.starts_with("/System/") || s.starts_with("/private/") {
            return Some("macOS manages this.".into());
        }
    } else if WINDOWS {
        let lower = s.to_lowercase();
        let managed = [
            "\\windows\\",
            "\\program files\\",
            "\\program files (x86)\\",
            "\\programdata\\",
        ];
        if managed
            .iter()
            .any(|m| lower.get(2..).is_some_and(|rest| rest.starts_with(m)))
        {
            return Some("Windows or an installer manages this · uninstall it in Settings.".into());
        }
    } else {
        if LINUX_MANAGED
            .iter()
            .any(|d| path.starts_with(d) && path != Path::new(d))
        {
            return Some("Linux or a package manager manages this.".into());
        }
        if path.starts_with(layout.home.join(".local/share/flatpak")) {
            return Some("Flatpak manages this · use flatpak uninstall.".into());
        }
    }
    let known = layout
        .roots
        .iter()
        .any(|r| path.starts_with(&r.path) && path != r.path);
    if !known {
        return Some("Outside the folders Holtty looks at.".into());
    }
    None
}

/// Delete for good. A link is removed itself, never what it points to.
pub fn delete_for_good(path: &Path, category: usize) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let done = if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    done.map_err(|e| e.to_string())?;
    if category == TRASH {
        forget_trash_info(path);
    }
    Ok(())
}

/// After something in a trash's files/ folder is deleted for good, its .trashinfo goes too.
fn forget_trash_info(path: &Path) {
    let (Some(files), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    if files.file_name().is_some_and(|f| f == "files")
        && let Some(trash) = files.parent()
    {
        let mut info = name.to_os_string();
        info.push(".trashinfo");
        let _ = fs::remove_file(trash.join("info").join(info));
    }
}

/// Move a file or folder to the Trash, where it can be put back, and return roughly where it went.
pub fn move_to_trash(path: &Path, layout: &Layout) -> Result<PathBuf, String> {
    #[cfg(target_os = "macos")]
    {
        mac_trash(path)?;
        Ok(layout
            .home
            .join(".Trash")
            .join(path.file_name().unwrap_or_default()))
    }
    #[cfg(target_os = "windows")]
    {
        let _ = layout;
        windows_trash(path)?;
        Ok(PathBuf::from("Recycle Bin").join(path.file_name().unwrap_or_default()))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        linux_trash(path, &layout.home)
    }
}

/// Whether [`put_back`] can undo a move to the Trash here: only where Holtty knows exactly where the thing
/// went, which is the Linux trash it files things in itself. The Mac and Windows trashes pick their own names.
pub const CAN_PUT_BACK: bool = !MAC && !WINDOWS;

/// Undo [`move_to_trash`]: move `trashed` (what it returned) back to `original`, and drop its .trashinfo
/// so the file manager does not list it in the Trash any more. Nothing is overwritten: if something took
/// the old place meanwhile, it stays in the Trash.
pub fn put_back(trashed: &Path, original: &Path) -> Result<(), String> {
    if !CAN_PUT_BACK {
        return Err("Open the Trash to put it back.".into());
    }
    if fs::symlink_metadata(original).is_ok() {
        return Err("something else is in its place now".into());
    }
    if original.parent().is_none_or(|p| !p.is_dir()) {
        return Err("the folder it was in is gone".into());
    }
    fs::rename(trashed, original).map_err(|e| e.to_string())?;
    forget_trash_info(trashed);
    Ok(())
}

#[cfg(target_os = "macos")]
fn mac_trash(path: &Path) -> Result<(), String> {
    use std::process::Command;
    // macOS 15 has a trash command; before, Finder does it (and asks once to be allowed to).
    let out = if Path::new("/usr/bin/trash").exists() {
        Command::new("/usr/bin/trash").arg(path).output()
    } else {
        Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "tell application \"Finder\" to delete (POSIX file (item 1 of argv) as alias)",
                "-e",
                "end run",
            ])
            .arg(path)
            .output()
    }
    .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            "The Trash refused it.".into()
        } else {
            err
        })
    }
}

#[cfg(target_os = "windows")]
fn windows_trash(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };
    // A list of paths ending in two NULs.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(format!("The Recycle Bin refused it (error {code})."))
    }
}

/// The freedesktop.org trash that every Linux desktop shares, so the file manager can put things back.
/// https://specifications.freedesktop.org/trash-spec/latest/
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn linux_trash(path: &Path, home: &Path) -> Result<PathBuf, String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

    let uid = unsafe { libc::getuid() };
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let mine = data.join("Trash");
    let mkdir = |p: &Path| {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(p)
            .map_err(|e| format!("could not make {}: {e}", p.display()))
    };
    // Things go to the trash on their own drive: the home trash, or one at the top of the drive.
    let (trash, top) = if Some(meta.dev()) == device_of(&mine) {
        (mine, None)
    } else {
        let top = mount_top(path).ok_or("could not tell which drive this is on")?;
        let shared = top.join(".Trash");
        let sticky =
            fs::symlink_metadata(&shared).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0);
        let trash = if sticky {
            shared.join(uid.to_string())
        } else {
            let own = top.join(format!(".Trash-{uid}"));
            mkdir(&own)?;
            let m = fs::symlink_metadata(&own).map_err(|e| e.to_string())?;
            if !m.is_dir() || m.uid() != uid {
                return Err(format!(
                    "{} is not a trash folder this account owns",
                    own.display()
                ));
            }
            own
        };
        (trash, Some(top))
    };
    let (files, info) = (trash.join("files"), trash.join("info"));
    mkdir(&files)?;
    mkdir(&info)?;
    // On another drive's trash the path is kept relative to that drive's top.
    let original = match &top {
        Some(t) => path.strip_prefix(t).unwrap_or(path).to_path_buf(),
        None => path.to_path_buf(),
    };
    let body = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        encode(&original.to_string_lossy()),
        local_time()
    );
    let name = path
        .file_name()
        .ok_or("Not a real path.")?
        .to_string_lossy()
        .into_owned();
    let (stem, ext) = match (meta.is_dir(), name.rfind('.')) {
        (false, Some(i)) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
        _ => (name.clone(), String::new()),
    };
    for n in 1..1000 {
        let candidate = if n == 1 {
            name.clone()
        } else {
            format!("{stem}.{n}{ext}")
        };
        let info_path = info.join(format!("{candidate}.trashinfo"));
        // Claiming the .trashinfo name first keeps two programs from picking the same name.
        let mut f = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&info_path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
        drop(f);
        let dest = files.join(&candidate);
        if fs::symlink_metadata(&dest).is_ok() {
            // A leftover without its .trashinfo: pick another name.
            let _ = fs::remove_file(&info_path);
            continue;
        }
        if let Err(e) = fs::rename(path, &dest) {
            let _ = fs::remove_file(&info_path);
            return Err(if e.raw_os_error() == Some(libc::EXDEV) {
                "the trash for this drive is on another filesystem".into()
            } else {
                e.to_string()
            });
        }
        return Ok(dest);
    }
    Err("the trash has no free name for this".into())
}

/// Device of a path, or of its nearest folder that exists.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn device_of(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    path.ancestors()
        .find_map(|p| fs::metadata(p).ok())
        .map(|m| m.dev())
}

/// The top of the drive `path` is on: the highest folder above it on the same device.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn mount_top(path: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let dev = fs::symlink_metadata(path).ok()?.dev();
    let mut top = path.parent()?.to_path_buf();
    while let Some(up) = top.parent() {
        if fs::metadata(up).ok()?.dev() != dev {
            break;
        }
        top = up.to_path_buf();
    }
    Some(top)
}

/// Percent-encodes a path the way .trashinfo files expect, keeping the slashes.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn encode(path: &str) -> String {
    let mut out = String::new();
    for b in path.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'/'
            | b'!'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Local time as YYYY-MM-DDThh:mm:ss.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn local_time() -> String {
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&now, &mut tm) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec
    )
}

/// What clearing a category removes: everything directly inside its folders, except other roots.
pub fn clear_plan(category: usize, layout: &Layout) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in layout.roots.iter().filter(|r| r.category == category) {
        let Ok(entries) = fs::read_dir(&root.path) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if layout.roots.iter().any(|r| r.path == p) {
                continue;
            }
            out.push(p);
        }
    }
    out
}

/// What clearing a category did.
#[derive(Debug, Default)]
pub struct Cleared {
    pub removed: usize,
    /// In use, protected, or refused.
    pub skipped: usize,
}

/// Delete a category's contents for good, checking each item again first.
pub fn clear(category: usize, layout: &Layout, mut progress: impl FnMut(&Path)) -> Cleared {
    let mut out = Cleared::default();
    if !clearable(category) {
        return out;
    }
    for p in clear_plan(category, layout) {
        progress(&p);
        let ok =
            cannot_remove(&p, category, layout).is_none() && delete_for_good(&p, category).is_ok();
        if ok {
            out.removed += 1;
        } else {
            out.skipped += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{DOCUMENTS, Root};

    fn layout(home: &Path) -> Layout {
        Layout {
            top: PathBuf::from("/"),
            home: home.to_path_buf(),
            prefix: None,
            look_only: None,
            roots: vec![
                Root {
                    path: home.to_path_buf(),
                    category: DOCUMENTS,
                    hidden: None,
                },
                Root {
                    path: home.join(".cache"),
                    category: CACHES,
                    hidden: None,
                },
            ],
        }
    }

    #[test]
    fn keeps_what_the_system_and_account_need() {
        // A real absolute path on every platform (C:\… on Windows, /tmp/… or /var/folders/… elsewhere).
        let home = std::env::temp_dir().join("someone");
        let l = layout(&home);
        assert!(cannot_remove(&home, DOCUMENTS, &l).is_some());
        assert!(
            cannot_remove(&home.join(".cache"), CACHES, &l).is_some(),
            "a root itself"
        );
        #[cfg(unix)]
        assert!(cannot_remove(Path::new("/etc/passwd"), DOCUMENTS, &l).is_some());
        assert!(cannot_remove(&home.join("x/../y"), DOCUMENTS, &l).is_some());
        assert!(cannot_remove(&home.join("anything"), SYSTEM, &l).is_some());
        assert!(
            cannot_remove(&std::env::temp_dir().join("elsewhere"), DOCUMENTS, &l).is_some(),
            "outside the roots"
        );
        assert_eq!(
            cannot_remove(&home.join("old-project"), DOCUMENTS, &l),
            None
        );
        assert_eq!(cannot_remove(&home.join(".cache/pip"), CACHES, &l), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn moves_to_the_freedesktop_trash_and_clears_caches() {
        let base = std::env::temp_dir().join(format!("holtty-remove-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let home = base.join("home");
        fs::create_dir_all(home.join(".cache/pip")).unwrap();
        fs::create_dir_all(home.join("old project")).unwrap();
        fs::write(home.join("old project/a.txt"), "x").unwrap();
        fs::write(home.join(".cache/blob"), "x").unwrap();
        let l = layout(&home);
        // SAFETY: tests in this module do not read the environment concurrently.
        unsafe { std::env::set_var("XDG_DATA_HOME", base.join("data")) };
        let dest = move_to_trash(&home.join("old project"), &l).unwrap();
        unsafe { std::env::remove_var("XDG_DATA_HOME") };
        assert_eq!(dest, base.join("data/Trash/files/old project"));
        assert!(dest.join("a.txt").exists() && !home.join("old project").exists());
        let info = fs::read_to_string(base.join("data/Trash/info/old project.trashinfo")).unwrap();
        assert!(info.contains("old%20project"), "{info}");
        // Put back: home again, and gone from the trash with its .trashinfo.
        put_back(&dest, &home.join("old project")).unwrap();
        assert!(home.join("old project/a.txt").exists() && !dest.exists());
        assert!(!base.join("data/Trash/info/old project.trashinfo").exists());
        // Never over something that took its place.
        unsafe { std::env::set_var("XDG_DATA_HOME", base.join("data")) };
        let dest = move_to_trash(&home.join("old project"), &l).unwrap();
        unsafe { std::env::remove_var("XDG_DATA_HOME") };
        fs::create_dir_all(home.join("old project")).unwrap();
        assert!(put_back(&dest, &home.join("old project")).is_err());
        assert!(dest.join("a.txt").exists());
        let c = clear(CACHES, &l, |_| {});
        assert_eq!((c.removed, c.skipped), (2, 0));
        assert!(fs::read_dir(home.join(".cache")).unwrap().next().is_none());
        fs::remove_dir_all(&base).unwrap();
    }
}
