//! Updates from the project's GitHub releases.
//!
//! A release build (the `self-update` feature) looks for a newer release a little after it starts and every
//! six hours after, and when there is one it offers it; nothing is downloaded until it is asked to. Then it
//! downloads the build for this platform, checks it against the release's `SHA256SUMS` and puts it in place
//! of the running copy: the new version starts the next time Holtty opens, or at once from "Restart to
//! update". A build from source never looks.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO: &str = "https://github.com/TechOctopus/holtty";

/// The first look, once the app has settled after starting.
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(feature = "self-update"), allow(dead_code))]
pub enum Status {
    /// This build does not update itself: it was built from source.
    Off,
    /// Not looked yet.
    Idle,
    Checking,
    /// This is the newest release.
    Current,
    /// A newer release is out, and is offered.
    Available(String),
    /// Downloading a release, with the share downloaded so far.
    Installing(String, f32),
    /// Installed: it runs from the next start.
    Ready(String),
    Failed(String),
}

#[cfg_attr(not(feature = "self-update"), allow(dead_code))]
enum Cmd {
    /// Look for a newer release.
    Check,
    /// Install the release the last check found.
    Install,
}

pub struct Updater {
    pub status: Status,
    /// Where this executable was started from, so a restart starts the new version from the same place.
    pub exe: Option<PathBuf>,
    started: Instant,
    /// When the last check was asked for; the next automatic one is `EVERY` after it.
    asked: Option<Instant>,
    worker: Option<(Sender<Cmd>, Receiver<Status>)>,
}

impl Updater {
    pub fn new() -> Self {
        let exe = std::env::current_exe().ok();
        #[cfg(feature = "self-update")]
        let worker = {
            if let Some(exe) = &exe {
                install::cleanup(exe);
            }
            Some(worker::start(exe.clone()))
        };
        #[cfg(not(feature = "self-update"))]
        let worker = None;
        Updater {
            status: if worker.is_some() {
                Status::Idle
            } else {
                Status::Off
            },
            exe,
            started: Instant::now(),
            asked: None,
            worker,
        }
    }

    /// Take what the worker sent, and start a check when one is due. True when the status changed.
    pub fn poll(&mut self) -> bool {
        let Some((_, rx)) = &self.worker else {
            return false;
        };
        let mut fresh = false;
        while let Ok(s) = rx.try_recv() {
            self.status = s;
            fresh = true;
        }
        let due = match self.asked {
            None => self.started.elapsed() >= FIRST,
            Some(at) => at.elapsed() >= EVERY,
        };
        if due && self.idle() {
            self.check();
        }
        fresh
    }

    /// Whether nothing is under way or waiting for a restart, so a check may start.
    fn idle(&self) -> bool {
        !matches!(
            self.status,
            Status::Off | Status::Checking | Status::Installing(..) | Status::Ready(_)
        )
    }

    /// Look for a newer release now.
    pub fn check(&mut self) {
        if !self.idle() {
            return;
        }
        self.asked = Some(Instant::now());
        self.send(Cmd::Check);
    }

    /// Install the release a check found.
    pub fn install(&mut self) {
        if matches!(self.status, Status::Available(_)) {
            self.send(Cmd::Install);
        }
    }

    fn send(&mut self, cmd: Cmd) {
        if let Some((tx, _)) = &self.worker {
            let _ = tx.send(cmd);
        }
    }
}

#[cfg(feature = "self-update")]
mod worker {
    //! The thread that talks to GitHub, downloads and installs, so the window never waits on the network.

    use std::io::Read;
    use std::path::PathBuf;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::thread;
    use std::time::Duration;

    use sha2::{Digest, Sha256};

    use super::{Cmd, Status, VERSION, install};

    /// The release build for this platform: `holtty-0.2.0-linux-x86_64.tar.gz` and the like.
    pub fn asset_name(version: &str) -> Option<String> {
        let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", _) => "macos-universal.zip",
            ("linux", "x86_64") => "linux-x86_64.tar.gz",
            ("linux", "aarch64") => "linux-aarch64.tar.gz",
            ("windows", "x86_64") => "windows-x86_64.zip",
            _ => return None,
        };
        Some(format!("holtty-{version}-{platform}"))
    }

    const LATEST: &str = "https://api.github.com/repos/TechOctopus/holtty/releases/latest";
    const SUMS: &str = "SHA256SUMS";
    /// No build comes near this; a bigger download is not ours.
    const MAX_SIZE: u64 = 512 * 1024 * 1024;

    /// What a check found: a release newer than this one, and where its build for this platform is.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Release {
        pub version: String,
        pub asset: String,
        pub url: String,
        pub size: u64,
        pub sums: String,
    }

    pub fn start(exe: Option<PathBuf>) -> (Sender<Cmd>, Receiver<Status>) {
        let (cmds, inbox) = mpsc::channel::<Cmd>();
        let (out, status) = mpsc::channel();
        thread::Builder::new()
            .name("holtty-update".into())
            .spawn(move || {
                let agent = agent();
                let mut found: Option<Release> = None;
                let mut installed: Option<String> = None;
                for cmd in inbox {
                    let install = match cmd {
                        Cmd::Check => {
                            let _ = out.send(Status::Checking);
                            match latest(&agent, LATEST) {
                                Err(e) => {
                                    let _ = out.send(Status::Failed(e));
                                    continue;
                                }
                                Ok(None) => {
                                    let _ = out.send(Status::Current);
                                    continue;
                                }
                                Ok(Some(r)) => found = Some(r),
                            }
                            false
                        }
                        Cmd::Install => true,
                    };
                    let Some(r) = found.clone() else { continue };
                    let status = if installed.as_ref() == Some(&r.version) {
                        Status::Ready(r.version.clone())
                    } else if !install {
                        Status::Available(r.version.clone())
                    } else {
                        match get(&agent, &r, exe.as_deref(), &out) {
                            Ok(()) => {
                                installed = Some(r.version.clone());
                                Status::Ready(r.version.clone())
                            }
                            Err(e) => Status::Failed(e),
                        }
                    };
                    let _ = out.send(status);
                }
            })
            .expect("update thread");
        (cmds, status)
    }

    fn agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .user_agent(format!("holtty/{VERSION}"))
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_global(Some(Duration::from_secs(30 * 60)))
            .build()
            .into()
    }

    /// The latest release, when it is newer than this version.
    pub fn latest(agent: &ureq::Agent, url: &str) -> Result<Option<Release>, String> {
        let body = agent
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .call()
            .and_then(|mut r| r.body_mut().read_to_string())
            .map_err(|e| match e {
                ureq::Error::StatusCode(404) => "No release has been published yet.".to_string(),
                ureq::Error::StatusCode(403 | 429) => {
                    "GitHub is limiting requests right now. Holtty will try again later."
                        .to_string()
                }
                e => format!("Could not reach GitHub ({e})."),
            })?;
        pick(&body, VERSION)
    }

    /// From GitHub's answer for the latest release, the release to install over `current`, if newer.
    pub fn pick(json: &str, current: &str) -> Result<Option<Release>, String> {
        let bad = || "GitHub sent an answer Holtty does not understand.".to_string();
        let v: serde_json::Value = serde_json::from_str(json).map_err(|_| bad())?;
        let tag = v["tag_name"].as_str().ok_or_else(bad)?;
        let version = tag.strip_prefix('v').unwrap_or(tag);
        let (Ok(latest), Ok(ours)) = (
            semver::Version::parse(version),
            semver::Version::parse(current),
        ) else {
            return Err(format!(
                "The latest release, {tag}, is not a version Holtty knows how to read."
            ));
        };
        if latest <= ours {
            return Ok(None);
        }
        let asset = asset_name(version)
            .ok_or_else(|| "There are no builds for this platform.".to_string())?;
        let assets = v["assets"].as_array().ok_or_else(bad)?;
        let find = |name: &str| assets.iter().find(|a| a["name"].as_str() == Some(name));
        let build = find(&asset)
            .ok_or_else(|| format!("Holtty {version} has no build for this platform yet."))?;
        let sums =
            find(SUMS).ok_or_else(|| format!("Holtty {version} has no {SUMS} to check it by."))?;
        let url = |a: &serde_json::Value| a["browser_download_url"].as_str().map(str::to_string);
        Ok(Some(Release {
            version: version.to_string(),
            url: url(build).ok_or_else(bad)?,
            size: build["size"].as_u64().unwrap_or(0),
            sums: url(sums).ok_or_else(bad)?,
            asset,
        }))
    }

    /// Download the release, check it, and install it in place of `exe`.
    fn get(
        agent: &ureq::Agent,
        r: &Release,
        exe: Option<&std::path::Path>,
        out: &Sender<Status>,
    ) -> Result<(), String> {
        let exe = exe.ok_or("Holtty could not tell where it runs from.")?;
        let sums = download(agent, &r.sums, 0, |_| {})?;
        let want = checksum(&String::from_utf8_lossy(&sums), &r.asset)
            .ok_or_else(|| format!("{SUMS} has no line for {}.", r.asset))?;
        let mut last = -1.0;
        let archive = download(agent, &r.url, r.size, |k| {
            // A message per percent is plenty.
            if k - last >= 0.01 {
                last = k;
                let _ = out.send(Status::Installing(r.version.clone(), k));
            }
        })?;
        let got = format!("{:x}", Sha256::digest(&archive));
        if got != want {
            return Err(
                "The download does not match its checksum, so it was not installed.".into(),
            );
        }
        install::put(&archive, &r.asset, exe)
    }

    /// Download `url`, telling `progress` the share done when the size is known.
    pub fn download(
        agent: &ureq::Agent,
        url: &str,
        size: u64,
        mut progress: impl FnMut(f32),
    ) -> Result<Vec<u8>, String> {
        let failed = |e: &dyn std::fmt::Display| format!("The download failed ({e}).");
        let mut response = agent.get(url).call().map_err(|e| failed(&e))?;
        let mut reader = response.body_mut().with_config().limit(MAX_SIZE).reader();
        let mut data = Vec::with_capacity(size as usize);
        let mut chunk = vec![0; 64 * 1024];
        loop {
            let n = reader.read(&mut chunk).map_err(|e| failed(&e))?;
            if n == 0 {
                break;
            }
            data.extend_from_slice(&chunk[..n]);
            if size > 0 {
                progress((data.len() as f64 / size as f64).min(1.0) as f32);
            }
        }
        Ok(data)
    }

    /// The SHA-256 a `sha256sum`-style list gives for `name`.
    pub fn checksum(list: &str, name: &str) -> Option<String> {
        list.lines().find_map(|line| {
            let (hash, file) = line.trim().split_once(char::is_whitespace)?;
            (file.trim().trim_start_matches('*') == name).then(|| hash.to_ascii_lowercase())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn release_json(tag: &str, names: &[&str]) -> String {
            let assets: Vec<_> = names
                .iter()
                .map(|n| {
                    serde_json::json!({
                        "name": n,
                        "size": 10,
                        "browser_download_url": format!("https://example.com/{n}"),
                    })
                })
                .collect();
            serde_json::json!({ "tag_name": tag, "assets": assets }).to_string()
        }

        #[test]
        fn picks_only_a_newer_release_with_a_build_and_sums() {
            let build = asset_name("0.2.0").unwrap();
            let json = release_json("v0.2.0", &[&build, SUMS]);
            let r = pick(&json, "0.1.0").unwrap().unwrap();
            assert_eq!(r.version, "0.2.0");
            assert_eq!(r.asset, build);
            assert_eq!(r.url, format!("https://example.com/{build}"));
            assert_eq!(r.sums, "https://example.com/SHA256SUMS");
            assert_eq!(pick(&json, "0.2.0").unwrap(), None);
            assert_eq!(pick(&json, "0.10.0").unwrap(), None);
            assert!(pick(&release_json("v0.2.0", &[SUMS]), "0.1.0").is_err());
            assert!(pick(&release_json("v0.2.0", &[&build]), "0.1.0").is_err());
            assert!(pick(&release_json("nightly", &[&build, SUMS]), "0.1.0").is_err());
        }

        #[test]
        fn reads_sha256sum_lines() {
            let list = "ABC123  holtty-0.2.0-linux-x86_64.tar.gz\ndef456 *holtty-0.2.0-windows-x86_64.zip\n";
            assert_eq!(
                checksum(list, "holtty-0.2.0-linux-x86_64.tar.gz").as_deref(),
                Some("abc123")
            );
            assert_eq!(
                checksum(list, "holtty-0.2.0-windows-x86_64.zip").as_deref(),
                Some("def456")
            );
            assert_eq!(checksum(list, "holtty-0.2.0-macos-universal.zip"), None);
        }

        /// The whole path from GitHub's answer to a replaced binary, against a server on this machine.
        #[cfg(target_os = "linux")]
        #[test]
        fn downloads_checks_and_installs_from_a_server() {
            use std::io::{BufRead, BufReader, Write};
            use std::net::TcpListener;

            let build = asset_name("9.0.0").unwrap();
            let archive = install::tests::tar_gz(&[
                ("holtty-9.0.0/bin/holtty-app", b"new app".as_slice()),
                ("holtty-9.0.0/bin/holtty", b"new cli".as_slice()),
            ]);
            let sums = format!("{:x}  {build}\n", Sha256::digest(&archive));
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", server.local_addr().unwrap());
            let json = serde_json::json!({
                "tag_name": "v9.0.0",
                "assets": [
                    { "name": build, "size": archive.len(), "browser_download_url": format!("{base}/build") },
                    { "name": SUMS, "size": sums.len(), "browser_download_url": format!("{base}/sums") },
                ],
            })
            .to_string();
            let files = [
                ("/latest", json.into_bytes()),
                ("/build", archive),
                ("/sums", sums.into_bytes()),
            ];
            thread::spawn(move || {
                for stream in server.incoming() {
                    let mut stream = stream.unwrap();
                    let mut line = String::new();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    reader.read_line(&mut line).unwrap();
                    while reader.read_line(&mut String::new()).unwrap() > 2 {}
                    let path = line.split_whitespace().nth(1).unwrap_or("");
                    let body = &files.iter().find(|(p, _)| *p == path).unwrap().1;
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    stream.write_all(head.as_bytes()).unwrap();
                    stream.write_all(body).unwrap();
                }
            });

            let dir = install::tests::temp("e2e");
            let exe = dir.join("holtty-app");
            std::fs::write(&exe, "old app").unwrap();
            std::fs::write(dir.join("holtty"), "old cli").unwrap();
            let agent = agent();
            let r = latest(&agent, &format!("{base}/latest")).unwrap().unwrap();
            let (out, rx) = mpsc::channel();
            get(&agent, &r, Some(&exe), &out).unwrap();
            assert_eq!(std::fs::read(&exe).unwrap(), b"new app");
            assert_eq!(std::fs::read(dir.join("holtty")).unwrap(), b"new cli");
            assert!(
                matches!(rx.try_iter().last(), Some(Status::Installing(v, k)) if v == "9.0.0" && k == 1.0)
            );
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[cfg(feature = "self-update")]
mod install {
    //! Putting a downloaded build in place of the running one. A binary is written next to the old one and
    //! renamed over it, which a running program allows (Windows only once the old file is moved aside). On
    //! macOS the whole Holtty.app is swapped for the new one.

    use std::fs;
    use std::io::{self, Read};
    use std::path::{Path, PathBuf};

    /// A file out of a release archive: its path inside the archive, contents and Unix mode.
    pub struct Entry {
        pub path: PathBuf,
        pub data: Vec<u8>,
        #[cfg_attr(not(unix), allow(dead_code))]
        pub mode: Option<u32>,
    }

    /// Install the build in `archive` (named `name`) over the copy that runs from `exe`.
    pub fn put(archive: &[u8], name: &str, exe: &Path) -> Result<(), String> {
        let entries = unpack(archive, name)?;
        let done = match bundle_of(exe) {
            Some(bundle) if cfg!(target_os = "macos") => swap_bundle(&entries, &bundle),
            _ => replace_binaries(&entries, exe),
        };
        done.map_err(|e| {
            let place = exe.parent().unwrap_or(exe).display();
            if e.kind() == io::ErrorKind::PermissionDenied {
                format!(
                    "Holtty cannot write to {place}, so it cannot update itself there. Download the new \
                     version from the releases page instead."
                )
            } else {
                format!("The update could not be put in place ({e}).")
            }
        })
    }

    /// Remove what an earlier update left aside: the old binaries on Windows, the old bundle on macOS.
    pub fn cleanup(exe: &Path) {
        // The running app's own name, which differs from BINARY for the portable Windows app (Holtty.exe).
        let _ = fs::remove_file(exe.with_extension("old"));
        for name in [BINARY, CLI] {
            if let Some(dir) = exe.parent() {
                let _ = fs::remove_file(dir.join(name).with_extension("old"));
                let _ = fs::remove_file(dir.join(format!(".{name}.new")));
            }
        }
        if let Some(bundle) = bundle_of(exe) {
            let _ = fs::remove_dir_all(aside(&bundle, "old"));
            let _ = fs::remove_dir_all(aside(&bundle, "new"));
        }
    }

    const BINARY: &str = if cfg!(windows) {
        "holtty-app.exe"
    } else {
        "holtty-app"
    };
    const CLI: &str = if cfg!(windows) {
        "holtty.exe"
    } else {
        "holtty"
    };

    /// The `.app` folder `exe` runs in, if it is `X.app/Contents/MacOS/exe`.
    fn bundle_of(exe: &Path) -> Option<PathBuf> {
        let bundle = exe.parent()?.parent()?.parent()?;
        let inside = exe.parent()?.file_name()? == "MacOS"
            && exe.parent()?.parent()?.file_name()? == "Contents";
        (inside && bundle.extension()? == "app").then(|| bundle.to_path_buf())
    }

    /// `.Holtty.app.old` (or `.new`) next to the bundle: hidden, and on the same disk so it renames.
    fn aside(bundle: &Path, what: &str) -> PathBuf {
        let name = bundle.file_name().unwrap_or_default().to_string_lossy();
        bundle.with_file_name(format!(".{name}.{what}"))
    }

    /// Every file in a `.tar.gz` or `.zip`, refusing paths that would leave the folder it is unpacked in.
    pub fn unpack(archive: &[u8], name: &str) -> Result<Vec<Entry>, String> {
        let bad = |e: &dyn std::fmt::Display| format!("The download could not be unpacked ({e}).");
        let mut entries = Vec::new();
        if name.ends_with(".zip") {
            #[cfg(not(target_os = "linux"))]
            {
                let mut zip =
                    zip::ZipArchive::new(io::Cursor::new(archive)).map_err(|e| bad(&e))?;
                for i in 0..zip.len() {
                    let mut file = zip.by_index(i).map_err(|e| bad(&e))?;
                    if file.is_dir() {
                        continue;
                    }
                    let path = file
                        .enclosed_name()
                        .ok_or_else(|| bad(&"a path leaves the archive"))?;
                    let mode = file.unix_mode();
                    let mut data = Vec::new();
                    file.read_to_end(&mut data).map_err(|e| bad(&e))?;
                    entries.push(Entry { path, data, mode });
                }
            }
            #[cfg(target_os = "linux")]
            {
                let _ = archive;
                return Err(bad(&"unexpected .zip archive on Linux"));
            }
        } else {
            #[cfg(target_os = "linux")]
            {
                use std::path::Component;
                let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
                for file in tar.entries().map_err(|e| bad(&e))? {
                    let mut file = file.map_err(|e| bad(&e))?;
                    if !file.header().entry_type().is_file() {
                        continue;
                    }
                    let path = file.path().map_err(|e| bad(&e))?.into_owned();
                    if !path.components().all(|c| matches!(c, Component::Normal(_))) {
                        return Err(bad(&"a path leaves the archive"));
                    }
                    let mode = file.header().mode().ok();
                    let mut data = Vec::new();
                    file.read_to_end(&mut data).map_err(|e| bad(&e))?;
                    entries.push(Entry { path, data, mode });
                }
            }
            #[cfg(not(target_os = "linux"))]
            {
                let _ = archive;
                return Err(bad(&"unexpected .tar.gz archive on this platform"));
            }
        }
        Ok(entries)
    }

    /// Put the archive's app over `exe`, and its command over the one next to `exe` if there is one.
    fn replace_binaries(entries: &[Entry], exe: &Path) -> io::Result<()> {
        let find = |name: &str| {
            entries
                .iter()
                .find(|e| e.path.file_name().is_some_and(|f| f == name))
        };
        let app = find(BINARY).ok_or_else(|| io::Error::other("the archive has no holtty-app"))?;
        replace(exe, &app.data)?;
        let cli = exe.with_file_name(CLI);
        if let Some(new) = find(CLI)
            && cli.exists()
        {
            replace(&cli, &new.data)?;
        }
        Ok(())
    }

    /// Write `data` next to `target` and rename it over `target`.
    fn replace(target: &Path, data: &[u8]) -> io::Result<()> {
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        let new = target.with_file_name(format!(".{name}.new"));
        fs::write(&new, data)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
        }
        // Windows lets a running program be renamed but not replaced: move it aside first.
        #[cfg(windows)]
        let old = {
            let old = target.with_extension("old");
            let _ = fs::remove_file(&old);
            fs::rename(target, &old)?;
            old
        };
        let placed = fs::rename(&new, target);
        if placed.is_err() {
            let _ = fs::remove_file(&new);
            #[cfg(windows)]
            let _ = fs::rename(&old, target);
        }
        placed
    }

    /// Unpack the archive's `X.app` beside the running bundle, then swap the two.
    fn swap_bundle(entries: &[Entry], bundle: &Path) -> io::Result<()> {
        let staging = aside(bundle, "new");
        let _ = fs::remove_dir_all(&staging);
        let mut any = false;
        for e in entries {
            let mut parts = e.path.components();
            let top = parts.next().map(|c| Path::new(c.as_os_str()));
            if !top.is_some_and(|t| t.extension().is_some_and(|x| x == "app")) {
                continue;
            }
            let path = staging.join(parts.as_path());
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            write_entry(&path, e)?;
            any = true;
        }
        if !any {
            return Err(io::Error::other("the archive has no app"));
        }
        let old = aside(bundle, "old");
        let _ = fs::remove_dir_all(&old);
        fs::rename(bundle, &old)?;
        if let Err(e) = fs::rename(&staging, bundle) {
            let _ = fs::rename(&old, bundle);
            return Err(e);
        }
        let _ = fs::remove_dir_all(&old);
        Ok(())
    }

    fn write_entry(path: &Path, e: &Entry) -> io::Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = e.mode.unwrap_or(0o644);
            if mode & 0o170000 == 0o120000 {
                let target = String::from_utf8_lossy(&e.data).into_owned();
                return std::os::unix::fs::symlink(target, path);
            }
            fs::write(path, &e.data)?;
            fs::set_permissions(path, fs::Permissions::from_mode(mode & 0o7777))
        }
        #[cfg(not(unix))]
        fs::write(path, &e.data)
    }

    #[cfg(test)]
    pub mod tests {
        use super::*;

        pub fn temp(name: &str) -> PathBuf {
            let dir =
                std::env::temp_dir().join(format!("holtty-update-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            dir
        }

        #[cfg(target_os = "linux")]
        pub fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
            let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            let mut tar = tar::Builder::new(gz);
            for (path, data) in files {
                let mut h = tar::Header::new_gnu();
                h.set_size(data.len() as u64);
                h.set_mode(0o755);
                h.set_cksum();
                tar.append_data(&mut h, path, *data).unwrap();
            }
            tar.into_inner().unwrap().finish().unwrap()
        }

        #[cfg(not(target_os = "linux"))]
        fn zip(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
            use std::io::Write;
            let mut z = zip::ZipWriter::new(io::Cursor::new(Vec::new()));
            for (path, data, mode) in files {
                let o = zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored)
                    .unix_permissions(*mode);
                z.start_file(*path, o).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap().into_inner()
        }

        #[test]
        fn finds_the_bundle_a_binary_runs_in() {
            let exe = Path::new("/Applications/Holtty.app/Contents/MacOS/holtty-app");
            assert_eq!(
                bundle_of(exe),
                Some(PathBuf::from("/Applications/Holtty.app"))
            );
            assert_eq!(bundle_of(Path::new("/home/me/.local/bin/holtty-app")), None);
            assert_eq!(
                bundle_of(Path::new("/tmp/x.app/Contents/Resources/holtty-app")),
                None
            );
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn refuses_paths_that_leave_the_archive() {
            let mut h = tar::Header::new_gnu();
            h.set_size(1);
            h.set_mode(0o644);
            // Header::set_path refuses "..", so write the name the way a hostile archive would.
            h.as_old_mut().name[..9].copy_from_slice(b"../escape");
            h.set_cksum();
            let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            let mut tar = tar::Builder::new(gz);
            tar.append(&h, &b"x"[..]).unwrap();
            let archive = tar.into_inner().unwrap().finish().unwrap();
            assert!(unpack(&archive, "a.tar.gz").is_err());
        }

        #[cfg(target_os = "linux")]
        #[test]
        fn replaces_the_app_and_the_command_next_to_it() {
            let dir = temp("binaries");
            let exe = dir.join(BINARY);
            fs::write(&exe, "old app").unwrap();
            fs::write(dir.join(CLI), "old cli").unwrap();
            let archive = tar_gz(&[
                (&format!("holtty-9.0.0/{BINARY}"), b"new app"),
                (&format!("holtty-9.0.0/{CLI}"), b"new cli"),
                ("holtty-9.0.0/README.md", b"readme"),
            ]);
            put(&archive, "holtty-9.0.0-linux-x86_64.tar.gz", &exe).unwrap();
            assert_eq!(fs::read(&exe).unwrap(), b"new app");
            assert_eq!(fs::read(dir.join(CLI)).unwrap(), b"new cli");
            assert!(!dir.join("README.md").exists());
            cleanup(&exe);
            let mut left: Vec<_> = fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            left.sort();
            let mut want = [BINARY, CLI];
            want.sort();
            assert_eq!(left, want);
            fs::remove_dir_all(dir).unwrap();
        }

        #[test]
        fn installs_only_the_app_when_no_command_is_next_to_it() {
            let dir = temp("app-only");
            let exe = dir.join(BINARY);
            fs::write(&exe, "old app").unwrap();
            #[cfg(target_os = "linux")]
            let (archive, name) = (
                tar_gz(&[
                    (&format!("holtty-9.0.0/{BINARY}"), b"new app"),
                    (&format!("holtty-9.0.0/{CLI}"), b"new cli"),
                ]),
                "holtty-9.0.0-linux-x86_64.tar.gz",
            );
            #[cfg(not(target_os = "linux"))]
            let (archive, name) = (
                zip(&[
                    (&format!("holtty-9.0.0/{BINARY}"), b"new app", 0o755),
                    (&format!("holtty-9.0.0/{CLI}"), b"new cli", 0o755),
                ]),
                "holtty-9.0.0-windows-x86_64.zip",
            );
            put(&archive, name, &exe).unwrap();
            assert_eq!(fs::read(&exe).unwrap(), b"new app");
            assert!(!dir.join(CLI).exists());
            fs::remove_dir_all(dir).unwrap();
        }

        #[cfg(all(unix, not(target_os = "linux")))]
        #[test]
        fn swaps_a_whole_bundle() {
            use std::os::unix::fs::PermissionsExt;
            let dir = temp("bundle");
            let bundle = dir.join("Holtty.app");
            fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
            fs::write(bundle.join("Contents/MacOS/holtty-app"), "old").unwrap();
            fs::write(bundle.join("Contents/stale"), "gone after the swap").unwrap();
            let archive = zip(&[
                ("Holtty.app/Contents/Info.plist", b"plist", 0o100644),
                ("Holtty.app/Contents/MacOS/holtty-app", b"new", 0o100755),
            ]);
            let entries = unpack(&archive, "holtty-9.0.0-macos-universal.zip").unwrap();
            swap_bundle(&entries, &bundle).unwrap();
            let exe = bundle.join("Contents/MacOS/holtty-app");
            assert_eq!(fs::read(&exe).unwrap(), b"new");
            assert_eq!(
                fs::metadata(&exe).unwrap().permissions().mode() & 0o777,
                0o755
            );
            assert!(bundle.join("Contents/Info.plist").exists());
            assert!(!bundle.join("Contents/stale").exists());
            assert!(!aside(&bundle, "old").exists());
            assert!(!aside(&bundle, "new").exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
