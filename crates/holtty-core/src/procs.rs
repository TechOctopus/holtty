//! What runs on the machine, for the Processes page (opened from the CPU card) and the Memory page: every
//! process with its share of the CPU, the memory it keeps for itself and what of it is in swap, grouped the way
//! the system already groups them (on Linux one group per service, app scope, login session or container;
//! elsewhere per app). Your own processes can be quit; holtty itself and what
//! started it are left alone.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use sysinfo::{
    Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, Signal, System, Uid, UpdateKind,
    Users,
};

use crate::ramp::Rgb;
use crate::sampler::{Memory, PartKind};
use crate::storage::Category;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupKind {
    Container,
    Scope,
    Service,
    Session,
    Init,
    App,
    Other,
}

#[derive(Clone, Debug)]
pub struct Process {
    pub pid: u32,
    /// When it started, seconds since 1970: with the pid, says which process this is.
    pub start: u64,
    /// A readable name: the program, or for interpreters the program and its script ("node server.js").
    pub name: String,
    /// The kernel's short name for it.
    pub comm: String,
    pub cmd: String,
    pub user: String,
    /// Run by the same user as holtty.
    pub mine: bool,
    /// holtty itself or one of the processes that started it.
    pub guarded: bool,
    pub kernel: bool,
    /// Share of the whole machine (all cores), 0–100, like the CPU graph; all processes add up to it.
    pub cpu: f32,
    /// Memory it keeps for itself, bytes: on Linux its anonymous memory (shared files and libraries not
    /// counted), elsewhere its resident memory.
    pub memory: u64,
    /// Bytes of it swapped out (Linux).
    pub swap: u64,
    /// 0 when the platform does not say.
    pub threads: u32,
    /// "zombie", "stopped", "waiting for disk".
    pub state: Option<&'static str>,
    /// Seconds since it started.
    pub age: u64,
    /// The group it belongs to (its cgroup on Linux, its app elsewhere) and that group's name.
    pub group: String,
    pub group_name: String,
    pub group_kind: GroupKind,
    pub group_about: Option<String>,
    pub unit: Option<String>,
    /// Counts under "Your apps" (else "System") on the Memory page.
    pub apps: bool,
    /// Why holtty will not quit it, if it will not.
    pub blocked: Option<String>,
}

impl Process {
    pub fn can_quit(&self) -> bool {
        self.blocked.is_none()
    }
}

/// Processes of one service, app scope, session, container or app.
#[derive(Clone, Debug)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub kind: GroupKind,
    pub about: Option<String>,
    pub apps: bool,
    /// Biggest first.
    pub processes: Vec<Process>,
    pub memory: u64,
    pub swap: u64,
    pub cpu: f32,
    /// Seconds since its oldest process started.
    pub age: u64,
    /// Why holtty will not quit it as a whole, if it will not.
    pub blocked: Option<String>,
}

impl Group {
    pub fn quittable(&self) -> impl Iterator<Item = &Process> {
        self.processes.iter().filter(|p| p.can_quit())
    }
}

/// The groups, biggest first.
pub fn groups(processes: &[Process]) -> Vec<Group> {
    let mut map: HashMap<&str, Group> = HashMap::new();
    for p in processes.iter().filter(|p| !p.kernel) {
        let g = map.entry(&p.group).or_insert_with(|| Group {
            id: p.group.clone(),
            name: p.group_name.clone(),
            kind: p.group_kind,
            about: p.group_about.clone(),
            apps: p.apps,
            processes: Vec::new(),
            memory: 0,
            swap: 0,
            cpu: 0.0,
            age: 0,
            blocked: None,
        });
        g.memory += p.memory;
        g.swap += p.swap;
        g.cpu += p.cpu;
        g.age = g.age.max(p.age);
        g.processes.push(p.clone());
    }
    let mut out: Vec<Group> = map.into_values().collect();
    for g in &mut out {
        g.processes
            .sort_by_key(|p| std::cmp::Reverse(p.memory + p.swap));
        g.blocked = group_block(g);
        if g.about.is_none()
            && let [only] = g.processes.as_slice()
        {
            g.about = Some(only.cmd.clone());
        }
    }
    out.sort_by(|a, b| {
        (b.memory + b.swap)
            .cmp(&(a.memory + a.swap))
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn group_block(g: &Group) -> Option<String> {
    if !g.apps {
        return Some(if g.kind == GroupKind::Container {
            "A container: stop it with Docker.".into()
        } else {
            "Runs as root or another user; holtty does not stop it.".into()
        });
    }
    let own: Vec<&Process> = g.processes.iter().filter(|p| p.mine).collect();
    let Some(first) = own.first() else {
        return Some(format!(
            "Runs as {}.",
            g.processes
                .first()
                .map_or("another user", |p| p.user.as_str())
        ));
    };
    if g.processes.iter().any(|p| p.guarded) {
        return Some("Runs holtty. Its other processes can be quit one by one.".into());
    }
    if g.kind == GroupKind::Session {
        return Some("A login session. Its processes can be quit one by one.".into());
    }
    if own.iter().all(|p| p.blocked.is_some()) {
        return first.blocked.clone();
    }
    None
}

/* ---------- Memory by what holds it ---------- */

pub const RAM_APPS: usize = 0;
pub const RAM_SYSTEM: usize = 1;
pub const RAM_FILES: usize = 2;
pub const RAM_KERNEL: usize = 3;
pub const RAM_CACHE: usize = 4;

pub static RAM_CATEGORIES: [Category; 5] = [
    Category {
        id: "apps",
        name: "Your apps",
        color: Rgb::hex(0x569cff),
        blurb: if cfg!(target_os = "linux") {
            "Programs running as you, grouped by the service or app that started them. The size is the memory \
             each keeps for itself; shared files and libraries are not counted."
        } else {
            "Programs running as you, grouped by app. The size is the memory each holds in RAM."
        },
    },
    Category {
        id: "services",
        name: "System",
        color: Rgb::hex(0xaa7eff),
        blurb: "Services that run as root or another user, and containers. Shown for reference: holtty does not \
                stop them.",
    },
    Category {
        id: "files",
        name: "Files in RAM",
        color: Rgb::hex(0xffac40),
        blurb: "/tmp and the other RAM disks keep their files in memory, or in swap when memory runs short. \
                Deleting what you no longer need gives that memory back.",
    },
    Category {
        id: "kernel",
        name: "Kernel",
        color: Rgb::hex(0xf06078),
        blurb: "Memory the kernel and drivers use for themselves. It cannot be freed from here.",
    },
    Category {
        id: "cache",
        name: "Cache",
        color: Rgb::hex(0x40c496),
        blurb: "Copies of files kept in RAM so they open faster. The system gives this memory to apps whenever \
                they need it, so it counts as available.",
    },
];

/// The RAM and swap by what holds them.
#[derive(Clone, Debug, Default)]
pub struct Ram {
    pub total: u64,
    pub free: u64,
    pub available: u64,
    pub used: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    /// Per `RAM_CATEGORIES`, in RAM and in swap.
    pub sizes: [u64; 5],
    pub swap: [u64; 5],
    /// What the kernel's and the cache's memory is made of.
    pub kernel: Vec<(&'static str, u64)>,
    pub cache: Vec<(&'static str, u64)>,
    /// Share of the last minute some app waited for memory, 0–100 (Linux).
    pub pressure: Option<f32>,
}

/// Split the memory between your apps, the system, files in RAM, the kernel and the cache.
pub fn ram(processes: &[Process], memory: &Memory) -> Ram {
    #[cfg(target_os = "linux")]
    if let Some(r) = linux_ram(processes) {
        return r;
    }
    let sum = |apps: bool| -> u64 {
        processes
            .iter()
            .filter(|p| p.apps == apps && !p.kernel)
            .map(|p| p.memory)
            .sum()
    };
    let (mine, others) = (sum(true), sum(false));
    let part = |k: PartKind| -> u64 {
        memory
            .parts
            .iter()
            .filter(|p| p.kind == k)
            .map(|p| p.bytes)
            .sum()
    };
    let used = memory.used;
    let (apps_total, files, kernel, compressed) = if memory.parts.is_empty() {
        let apps = (mine + others).min(used);
        (apps, 0, used - apps, 0)
    } else {
        (
            part(PartKind::Apps),
            part(PartKind::Files),
            part(PartKind::Kernel),
            part(PartKind::Compressed),
        )
    };
    let share = if mine + others > 0 {
        mine as f64 / (mine + others) as f64
    } else {
        1.0
    };
    let apps = (apps_total as f64 * share) as u64;
    let mut kernel_parts = vec![("Kernel and drivers", kernel)];
    if compressed > 0 {
        kernel_parts.push(("Compressed memory", compressed));
    }
    Ram {
        total: memory.total,
        free: memory.free,
        available: memory.available,
        used,
        swap_total: memory.swap_total,
        swap_used: memory.swap_used,
        sizes: [
            apps,
            apps_total - apps,
            files,
            kernel + compressed,
            memory.cached.unwrap_or(0),
        ],
        swap: [0, 0, 0, 0, 0],
        kernel: kernel_parts,
        cache: memory
            .cached
            .map(|c| vec![("File cache", c)])
            .unwrap_or_default(),
        pressure: None,
    }
}

#[cfg(target_os = "linux")]
fn linux_ram(processes: &[Process]) -> Option<Ram> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb = |key: &str| -> u64 {
        text.lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                (k == key).then(|| v.split_whitespace().next()?.parse::<u64>().ok())?
            })
            .unwrap_or(0)
            * 1024
    };
    let total = kb("MemTotal");
    if total == 0 {
        return None;
    }
    let (free, shmem, anon) = (kb("MemFree"), kb("Shmem"), kb("AnonPages"));
    let cache = (kb("Buffers") + kb("Cached") + kb("SReclaimable") + kb("SwapCached"))
        .saturating_sub(shmem);
    let kernel = total.saturating_sub(free + cache + shmem + anon);
    let sum = |apps: bool, f: fn(&Process) -> u64| -> u64 {
        processes
            .iter()
            .filter(|p| p.apps == apps && !p.kernel)
            .map(f)
            .sum()
    };
    let apps = anon.min(sum(true, |p| p.memory));
    let swap_total = kb("SwapTotal");
    let swap_used = swap_total.saturating_sub(kb("SwapFree"));
    let (mut apps_swap, mut sys_swap) = (sum(true, |p| p.swap), sum(false, |p| p.swap));
    if apps_swap + sys_swap > swap_used && swap_used > 0 {
        let scale = swap_used as f64 / (apps_swap + sys_swap) as f64;
        apps_swap = (apps_swap as f64 * scale) as u64;
        sys_swap = (sys_swap as f64 * scale) as u64;
    }
    let named = ["SUnreclaim", "PageTables", "SecPageTables", "KernelStack"]
        .iter()
        .map(|k| kb(k))
        .sum::<u64>();
    let pressure = std::fs::read_to_string("/proc/pressure/memory")
        .ok()
        .and_then(|t| {
            let line = t.lines().find(|l| l.starts_with("some"))?;
            line.split_whitespace()
                .find_map(|f| f.strip_prefix("avg60="))?
                .parse()
                .ok()
        });
    let available = kb("MemAvailable");
    Some(Ram {
        total,
        free,
        available,
        used: total.saturating_sub(available),
        swap_total,
        swap_used,
        sizes: [apps, anon - apps, shmem, kernel, cache],
        swap: [
            apps_swap,
            sys_swap,
            swap_used.saturating_sub(apps_swap + sys_swap),
            0,
            0,
        ],
        kernel: vec![
            ("Kernel objects", kb("SUnreclaim")),
            ("Page tables", kb("PageTables") + kb("SecPageTables")),
            ("Kernel stacks", kb("KernelStack")),
            ("Drivers, graphics and other", kernel.saturating_sub(named)),
        ],
        cache: vec![
            ("File cache", kb("Cached").saturating_sub(shmem)),
            ("Disk buffers", kb("Buffers")),
            ("Reclaimable kernel caches", kb("SReclaimable")),
            ("Swap cache", kb("SwapCached")),
        ],
        pressure,
    })
}

/* ---------- Reading and quitting ---------- */

pub struct Processes {
    sys: System,
    users: Users,
    me: Option<Uid>,
    own: u32,
    cores: f32,
}

impl Processes {
    pub fn new() -> Result<Self, sysinfo::Error> {
        let mut p = Processes {
            sys: System::new()?,
            users: Users::new_with_refreshed_list()?,
            me: None,
            own: std::process::id(),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f32,
        };
        p.refresh();
        p.me = p
            .sys
            .process(Pid::from_u32(p.own))
            .and_then(|s| s.user_id().cloned());
        Ok(p)
    }

    fn refresh(&mut self) {
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .without_tasks()
                .with_cpu()
                .with_memory()
                .with_user(UpdateKind::OnlyIfNotSet)
                .with_cmd(UpdateKind::OnlyIfNotSet)
                .with_exe(UpdateKind::OnlyIfNotSet),
        );
    }

    /// Every process now. CPU use is measured since the previous call, so the first reading shows none.
    pub fn read(&mut self) -> Vec<Process> {
        self.refresh();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        // holtty and the processes that started it (the terminal, the session…): quitting one closes holtty.
        let mut guarded = HashSet::new();
        let mut at = Some(Pid::from_u32(self.own));
        while let Some(pid) = at {
            if pid.as_u32() <= 1 || !guarded.insert(pid) {
                break;
            }
            at = self.sys.process(pid).and_then(|p| p.parent());
        }
        let me_root = self
            .me
            .as_ref()
            .map(|u| format!("/user.slice/user-{}.slice", **u));
        let mut names: HashMap<Uid, String> = HashMap::new();
        self.sys
            .processes()
            .values()
            .map(|p| {
                let pid = p.pid().as_u32();
                let kernel = p.thread_kind() == Some(sysinfo::ThreadKind::Kernel);
                let comm = p.name().to_string_lossy().into_owned();
                let argv: Vec<String> = p
                    .cmd()
                    .iter()
                    .map(|a| a.to_string_lossy().into_owned())
                    .collect();
                let name = if kernel {
                    format!("[{comm}]")
                } else {
                    label(&argv, &comm)
                };
                let user = p.user_id().map_or_else(String::new, |uid| {
                    names
                        .entry(uid.clone())
                        .or_insert_with(|| {
                            self.users
                                .get_user_by_id(uid)
                                .map_or_else(|| uid.to_string(), |u| u.name().to_string())
                        })
                        .clone()
                });
                let cmd: String = argv
                    .join(" ")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(400)
                    .collect();
                let mine = self.me.is_some() && p.user_id() == self.me.as_ref();
                let extra = Extra::read(pid);
                let state = match p.status() {
                    ProcessStatus::Zombie => Some("zombie"),
                    ProcessStatus::Stop | ProcessStatus::Tracing => Some("stopped"),
                    ProcessStatus::UninterruptibleDiskSleep => Some("waiting for disk"),
                    _ => None,
                };
                let app = p.exe().and_then(bundle).unwrap_or_else(|| name.clone());
                let named = match (&extra.cgroup, &me_root) {
                    (Some(cg), _) => name_group(cg),
                    _ => Named {
                        name: if kernel { "Kernel".into() } else { app.clone() },
                        kind: GroupKind::App,
                        about: None,
                        unit: None,
                    },
                };
                let apps = match (&extra.cgroup, &me_root) {
                    (Some(cg), Some(root)) => cg == root || cg.starts_with(&format!("{root}/")),
                    _ => mine,
                };
                let mut process = Process {
                    pid,
                    start: p.start_time(),
                    name,
                    comm,
                    cmd: if cmd.is_empty() {
                        format!("[{}]", p.name().to_string_lossy())
                    } else {
                        cmd
                    },
                    user,
                    mine,
                    guarded: guarded.contains(&p.pid()),
                    kernel,
                    cpu: (p.cpu_usage() / self.cores).clamp(0.0, 100.0),
                    memory: if kernel {
                        0
                    } else {
                        extra.anon.unwrap_or_else(|| p.memory())
                    },
                    swap: extra.swap,
                    threads: extra.threads,
                    state,
                    age: now.saturating_sub(p.start_time()),
                    group: extra.cgroup.clone().unwrap_or(app),
                    group_name: named.name,
                    group_kind: named.kind,
                    group_about: named.about,
                    unit: named.unit,
                    apps,
                    blocked: None,
                };
                process.blocked = block_reason(&process);
                process
            })
            .collect()
    }

    /// Ask one of your processes to quit (SIGTERM), or end it at once with `force` (SIGKILL). `start` makes
    /// sure it is still the same process and not a new one that got its number.
    pub fn quit(&self, pid: u32, start: Option<u64>, force: bool) -> Result<(), String> {
        let Some(p) = self.sys.process(Pid::from_u32(pid)) else {
            return Err("It has already quit.".into());
        };
        if start.is_some_and(|s| s != p.start_time()) {
            return Err("It has already quit.".into());
        }
        if self.me.is_none() || p.user_id() != self.me.as_ref() {
            return Err("Only your own processes can be quit here.".into());
        }
        if pid == self.own || pid <= 1 {
            return Err("holtty does not quit itself.".into());
        }
        let sent = if force {
            p.kill()
        } else {
            // Windows has no SIGTERM: there, quitting ends the process.
            p.kill_with(Signal::Term).unwrap_or_else(|| p.kill())
        };
        if sent {
            Ok(())
        } else {
            Err("The system refused.".into())
        }
    }

    /// Whether a process is still running (and is the same one).
    pub fn alive(&self, pid: u32, start: u64) -> bool {
        self.sys
            .process(Pid::from_u32(pid))
            .is_some_and(|p| p.start_time() == start && p.status() != ProcessStatus::Zombie)
    }
}

/// What holtty itself takes from the machine right now, for its stats overlay.
#[derive(Clone, Copy, Debug, Default)]
pub struct Own {
    /// Share of one core, 0–100 per core in use (like top): 150 is one and a half cores.
    pub cpu: f32,
    /// Share of the whole machine, 0–100.
    pub machine: f32,
    /// Resident memory, bytes.
    pub memory: u64,
    /// 0 when the platform does not say.
    pub threads: u32,
}

/// Reads holtty's own process only, which is cheap enough to do every second on any thread.
pub struct OwnUsage {
    sys: System,
    pid: Pid,
    cores: f32,
}

impl OwnUsage {
    pub fn new() -> Option<Self> {
        let mut own = OwnUsage {
            sys: System::new().ok()?,
            pid: Pid::from_u32(std::process::id()),
            cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f32,
        };
        own.refresh();
        Some(own)
    }

    fn refresh(&mut self) {
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[self.pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
    }

    /// CPU use is measured since the previous call.
    pub fn read(&mut self) -> Option<Own> {
        self.refresh();
        let p = self.sys.process(self.pid)?;
        let cpu = p.cpu_usage();
        Some(Own {
            cpu,
            machine: (cpu / self.cores).clamp(0.0, 100.0),
            memory: p.memory(),
            threads: Extra::read(self.pid.as_u32()).threads,
        })
    }
}

/// What Linux tells about a process beyond sysinfo.
#[derive(Default)]
struct Extra {
    anon: Option<u64>,
    swap: u64,
    threads: u32,
    cgroup: Option<String>,
}

impl Extra {
    #[cfg(target_os = "linux")]
    fn read(pid: u32) -> Self {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        let field = |key: &str| {
            status.lines().find_map(|l| {
                l.strip_prefix(key)?
                    .strip_prefix(':')?
                    .split_whitespace()
                    .next()?
                    .parse::<u64>()
                    .ok()
            })
        };
        let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup"))
            .ok()
            .and_then(|t| {
                t.lines().find_map(|l| {
                    l.strip_prefix("0::")
                        .map(|c| c.trim_end_matches('/').to_string())
                })
            })
            .map(|c| if c.is_empty() { "/".into() } else { c });
        Extra {
            anon: field("RssAnon").map(|k| k * 1024),
            swap: field("VmSwap").map_or(0, |k| k * 1024),
            threads: field("Threads").unwrap_or(0) as u32,
            cgroup,
        }
    }
    #[cfg(not(target_os = "linux"))]
    fn read(_: u32) -> Self {
        Extra::default()
    }
}

struct Named {
    name: String,
    kind: GroupKind,
    about: Option<String>,
    unit: Option<String>,
}

/// The group's name from its cgroup: services, app scopes, sessions and containers.
fn name_group(cg: &str) -> Named {
    let leaf = cg
        .rsplit('/')
        .next()
        .filter(|l| !l.is_empty())
        .unwrap_or("/");
    let unescape = |s: &str| s.replace("\\x2d", "-");
    let named = |name: String, kind| Named {
        name,
        kind,
        about: None,
        unit: None,
    };
    let hex = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(id) = leaf
        .strip_prefix("docker-")
        .and_then(|s| s.strip_suffix(".scope"))
        .filter(|s| s.len() == 64 && hex(s))
    {
        return named(format!("container {}", &id[..12]), GroupKind::Container);
    }
    if let Some(rest) = leaf
        .strip_prefix("snap.")
        .and_then(|s| s.strip_suffix(".scope"))
        && let Some((_, app)) = rest.split_once('.')
        && app.len() > 37
        && app.as_bytes()[app.len() - 37] == b'-'
    {
        return named(app[..app.len() - 37].to_string(), GroupKind::Scope);
    }
    if let Some(rest) = leaf.strip_prefix("app-") {
        let (body, kind) = if let Some(b) = rest.strip_suffix(".scope") {
            (b, GroupKind::Scope)
        } else if let Some(b) = rest.strip_suffix(".service") {
            (b, GroupKind::Service)
        } else {
            ("", GroupKind::Other)
        };
        if !body.is_empty() {
            let body = body
                .strip_prefix("gnome-")
                .or_else(|| body.strip_prefix("flatpak-"))
                .unwrap_or(body);
            // A trailing "-1234" or "@abc123" tells instances apart.
            let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            let body = match (body.rsplit_once('@'), body.rsplit_once('-')) {
                (Some((head, tail)), _) if !head.is_empty() && hex(tail) => head,
                (_, Some((head, tail))) if !head.is_empty() && digits(tail) => head,
                _ => body,
            };
            return named(unescape(body), kind);
        }
    }
    if let Some(rest) = leaf
        .strip_prefix("t3code-")
        .and_then(|s| s.strip_suffix(".scope"))
        && let Some((role, id)) = rest.split_once('-')
        && hex(id)
    {
        return Named {
            name: format!("{role} agent {}", &id[..id.len().min(6)]),
            kind: GroupKind::Scope,
            about: Some("An agent of a T3 Code thread".into()),
            unit: None,
        };
    }
    if let Some(id) = leaf
        .strip_prefix("session-")
        .and_then(|s| s.strip_suffix(".scope"))
    {
        return Named {
            name: format!("Login session {id}"),
            kind: GroupKind::Session,
            about: Some("An SSH or console login and what runs in it".into()),
            unit: None,
        };
    }
    if leaf == "init.scope" {
        return if cg.contains("/user@") {
            Named {
                name: "systemd --user".into(),
                kind: GroupKind::Init,
                about: Some("Starts and watches your services".into()),
                unit: None,
            }
        } else {
            named("systemd".into(), GroupKind::Init)
        };
    }
    if let Some(name) = leaf.strip_suffix(".service") {
        return Named {
            name: unescape(name),
            kind: GroupKind::Service,
            about: None,
            unit: Some(leaf.to_string()),
        };
    }
    let name = leaf
        .strip_suffix(".slice")
        .or_else(|| leaf.strip_suffix(".scope"))
        .unwrap_or(leaf);
    named(name.to_string(), GroupKind::Other)
}

/// Parts of the desktop session; quitting one can end the session.
fn desktop(leaf: &str) -> bool {
    [
        "org.gnome.",
        "gnome-",
        "dbus",
        "pipewire",
        "wireplumber",
        "xdg-",
        "at-spi",
        "gvfs",
        "gcr-",
        "gpg-agent",
        "ssh-agent",
        "evolution-",
        "ibus",
        "dconf",
        "filter-chain",
    ]
    .iter()
    .any(|p| leaf.starts_with(p))
}

/// Why holtty will not quit a process (None: it may).
fn block_reason(p: &Process) -> Option<String> {
    if p.kernel {
        return Some("Part of the kernel.".into());
    }
    if !p.mine {
        let who = if p.user.is_empty() {
            "another user"
        } else {
            &p.user
        };
        return Some(format!("Runs as {who}; only {who} can stop it."));
    }
    if p.guarded {
        return Some("Runs holtty.".into());
    }
    if p.comm.starts_with("sshd") {
        return Some("Keeps an SSH connection open.".into());
    }
    if p.group_kind == GroupKind::Init || p.comm == "(sd-pam)" {
        return Some("Your session manager.".into());
    }
    let leaf = p.group.rsplit('/').next().unwrap_or("");
    if p.group.contains("/session.slice/") || (p.group.starts_with('/') && desktop(leaf)) {
        return Some("Part of the desktop session.".into());
    }
    if p.unit.as_deref() == Some("t3code.service") {
        return Some("Runs T3 Code; quitting it ends every T3 thread.".into());
    }
    None
}

/// Programs that run a script; the script names the process better.
fn interpreter(program: &str) -> bool {
    matches!(
        program,
        "node"
            | "nodejs"
            | "bun"
            | "deno"
            | "ruby"
            | "perl"
            | "java"
            | "sh"
            | "bash"
            | "dash"
            | "zsh"
            | "npm"
            | "npx"
            | "uv"
            | "uvx"
            | "php"
    ) || program
        .strip_prefix("python")
        .is_some_and(|v| v.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
}

/// A readable name: the program ("firefox"), or for an interpreter the
/// program and its script ("node server.js", "python3 bot.py", "node vite" for a package's script).
fn label(argv: &[String], comm: &str) -> String {
    // A process that rewrote its title has one argument with spaces in it.
    let split: Vec<String>;
    let argv = match argv {
        [one] if one.contains(' ') && !Path::new(one).exists() => {
            split = one.split_whitespace().map(String::from).collect();
            &split[..]
        }
        _ => argv,
    };
    let Some(first) = argv.first() else {
        return comm.to_string();
    };
    let program = Path::new(first)
        .file_name()
        .map_or_else(String::new, |f| f.to_string_lossy().into_owned());
    let program = program.strip_suffix(".exe").unwrap_or(&program);
    if !interpreter(program) {
        return if program.is_empty() || program.len() > 40 {
            comm.to_string()
        } else {
            program.to_string()
        };
    }
    if argv.get(1).is_some_and(|a| a == "-c") {
        return format!("{program} -c");
    }
    let Some(script) = argv.iter().skip(1).find(|a| !a.starts_with('-')) else {
        return program.to_string();
    };
    let parts: Vec<&str> = script.split('/').filter(|p| !p.is_empty()).collect();
    let last = parts.last().copied().unwrap_or_default();
    // node_modules/.bin/foo or …/node_modules/foo/dist/x.js: the package says more than the file.
    let package = script.split_once("node_modules/").map(|(_, rest)| {
        let rest = rest.strip_prefix(".bin/").unwrap_or(rest);
        let mut it = rest.split('/');
        match it.next() {
            Some(scope) if scope.starts_with('@') => {
                format!("{scope}/{}", it.next().unwrap_or_default())
            }
            Some(name) => name.to_string(),
            None => String::new(),
        }
    });
    let generic = ["index.", "main.", "server.", "cli.", "app."]
        .iter()
        .any(|g| last.starts_with(g) && last[g.len()..].bytes().all(|b| b.is_ascii_lowercase()));
    let what = match package {
        Some(p) if !p.is_empty() => p,
        _ if generic && parts.len() > 1 => parts[parts.len() - 2..].join("/"),
        _ => last.to_string(),
    };
    format!("{program} {what}")
}

/// The macOS app a program belongs to: the outermost ".app" in its path.
fn bundle(exe: &Path) -> Option<String> {
    exe.components().find_map(|c| {
        let s = c.as_os_str().to_str()?;
        s.strip_suffix(".app").map(str::to_string)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &str) -> Vec<String> {
        s.split(' ').map(String::from).collect()
    }

    #[test]
    fn names_scripts_after_the_script() {
        let cases = [
            ("node /srv/app/server.js", "node", "node app/server.js"),
            ("/usr/bin/python3 -u bot.py", "python3", "python3 bot.py"),
            ("/usr/bin/python3.12 -c x", "python3", "python3.12 -c"),
            (
                "node /p/node_modules/.bin/vite --port 3",
                "node",
                "node vite",
            ),
            (
                "node /p/node_modules/@scope/pkg/dist/x.js",
                "node",
                "node @scope/pkg",
            ),
            ("/usr/bin/firefox -P x", "firefox", "firefox"),
        ];
        for (cmd, comm, want) in cases {
            assert_eq!(label(&argv(cmd), comm), want, "{cmd}");
        }
        // A process that rewrote its title into one argument.
        assert_eq!(label(&["/opt/t3 serve".into()], "node-MainThread"), "t3");
        assert_eq!(label(&[], "kworker"), "kworker");
    }

    #[cfg(unix)]
    #[test]
    fn quits_own_processes_only() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .unwrap();
        let pid = child.id();
        let mut procs = Processes::new().unwrap();
        let list = procs.read();
        let me = list.iter().find(|p| p.pid == pid).expect("listed");
        assert!(me.mine && me.can_quit(), "{me:?}");
        assert!(
            list.iter()
                .any(|p| p.pid == std::process::id() && p.guarded)
        );
        assert!(procs.quit(std::process::id(), None, false).is_err());
        procs.quit(pid, None, false).unwrap();
        let status = child.wait().unwrap();
        assert!(!status.success());
    }

    #[test]
    fn names_groups_after_their_cgroup() {
        let n = |cg: &str| name_group(cg).name;
        let user = "/user.slice/user-1000.slice/user@1000.service";
        assert_eq!(
            n(&format!("{user}/app.slice/app-gnome-firefox-4242.scope")),
            "firefox"
        );
        assert_eq!(n(&format!("{user}/app.slice/t3code.service")), "t3code");
        assert_eq!(n(&format!("{user}/init.scope")), "systemd --user");
        assert_eq!(
            n("/user.slice/user-1000.slice/session-3.scope"),
            "Login session 3"
        );
        assert_eq!(
            n(
                "/system.slice/docker-0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef.scope"
            ),
            "container 0123456789ab"
        );
        assert_eq!(
            n("/system.slice/systemd\\x2djournald.service"),
            "systemd-journald"
        );
        assert_eq!(
            name_group(&format!("{user}/app.slice/t3code.service"))
                .unit
                .as_deref(),
            Some("t3code.service")
        );
    }

    #[test]
    fn reads_its_own_usage() {
        let spin = |ms| {
            let t = std::time::Instant::now();
            while t.elapsed() < std::time::Duration::from_millis(ms) {
                std::hint::black_box(t.elapsed());
            }
        };
        // sysinfo leaves the first interval out while a process has no CPU time yet, as a new test has.
        spin(50);
        let mut own = OwnUsage::new().unwrap();
        spin(300);
        let u = own.read().unwrap();
        assert!(u.memory > 0, "{u:?}");
        assert!(u.cpu >= 0.0 && u.machine <= 100.0, "{u:?}");
        // On Windows sysinfo's process CPU over a short interval reads far lower than the time spent.
        if !cfg!(target_os = "windows") {
            assert!(u.cpu > 1.0, "{u:?}");
        }
        if cfg!(target_os = "linux") {
            assert!(u.threads >= 1);
        }
    }

    #[test]
    fn finds_the_app_bundle() {
        let p = Path::new(
            "/Applications/Google Chrome.app/Contents/Frameworks/Helper.app/Contents/MacOS/Helper",
        );
        assert_eq!(bundle(p).as_deref(), Some("Google Chrome"));
        assert_eq!(bundle(Path::new("/usr/bin/zsh")), None);
    }
}
