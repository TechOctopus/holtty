//! What macOS lets Holtty read. Without Full Disk Access, the first time an app opens Desktop, Documents,
//! Downloads, iCloud Drive or another app's data, macOS asks the user, and the call that opened it waits
//! until they answer. A walk of the disk must not open those folders then: it would sit on the question.
//! Other systems have nothing to grant.

use std::path::{Path, PathBuf};

/// Where System Settings lists the apps with Full Disk Access.
pub const SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";

/// Whether Holtty may read everything on the disk: `Some(false)` on a Mac that has not given it Full Disk
/// Access, `None` where there is nothing to give.
///
/// In debug builds `HOLTTY_FULL_DISK_ACCESS=0` (or `1`) pretends, on any system, so the request and what
/// follows it can be seen and worked on without a Mac.
pub fn full_disk_access() -> Option<bool> {
    #[cfg(debug_assertions)]
    match std::env::var("HOLTTY_FULL_DISK_ACCESS").as_deref() {
        Ok("0") => return Some(false),
        Ok("1") => return Some(true),
        _ => {}
    }
    #[cfg(target_os = "macos")]
    {
        // The system's privacy database opens only with Full Disk Access, and trying asks nobody.
        let db = Path::new("/Library/Application Support/com.apple.TCC/TCC.db");
        Some(match std::fs::File::open(db) {
            Ok(_) => true,
            Err(e) => e.kind() != std::io::ErrorKind::PermissionDenied,
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

/// The folders a walk may not open now, both as the user knows them and as the Data volume holds them
/// (/System/Volumes/Data/Users/…). Empty with Full Disk Access and off macOS.
pub fn guarded(home: &Path) -> Vec<PathBuf> {
    if full_disk_access() != Some(false) {
        return Vec::new();
    }
    const IN_HOME: [&str; 9] = [
        "Desktop",
        "Documents",
        "Downloads",
        "Library/Mobile Documents",
        "Library/CloudStorage",
        "Library/Containers",
        "Library/Group Containers",
        "Library/Application Support/AddressBook",
        "Pictures/Photos Library.photoslibrary",
    ];
    let data = Path::new("/System/Volumes/Data");
    let mut out = Vec::new();
    for p in IN_HOME.iter().map(|p| home.join(p)) {
        if let Ok(rest) = p.strip_prefix("/") {
            out.push(data.join(rest));
        }
        out.push(p);
    }
    out
}
