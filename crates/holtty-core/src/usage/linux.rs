//! Linux: TCP traffic per process from the kernel's socket statistics (`NETLINK_SOCK_DIAG`, as `ss` reads
//! them), and GPU use per process from DRM fdinfo (Intel, AMD, Raspberry Pi and other kernel GPU drivers).
//! Both need no root; without it, only your own processes' sockets and GPU clients can be matched to them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::time::Instant;

use super::{GpuUse, Moved, parse_size};

pub const NET_ABOUT: &str = "Bytes on each process's TCP connections, from the kernel. UDP traffic (QUIC, \
    video calls, DNS) is not counted per process, and other users' processes show only when Holtty runs as root.";
pub const GPU_ABOUT: &str = "NVIDIA: each process's share of the GPU, from its driver. Intel, AMD and other \
    GPUs: the share of time each process kept its busiest engine busy, from the kernel. Only your own \
    processes show unless Holtty runs as root.";

/* ---------- Network ---------- */

const SOCK_DIAG_BY_FAMILY: u16 = 20;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const INET_DIAG_INFO: u16 = 2;
const TCP_LISTEN: u32 = 10;
/// `struct inet_diag_msg`; the attributes follow it.
const DIAG_MSG: usize = 72;
/// Offsets in `struct tcp_info` of `tcpi_bytes_acked` and `tcpi_bytes_received` (Linux 4.1 and later).
const BYTES_ACKED: usize = 120;
const BYTES_RECEIVED: usize = 128;

pub struct NetSource {
    sock: OwnedFd,
    /// Per socket inode: (received, sent) at the last read.
    last: HashMap<u32, (u64, u64)>,
    /// Which process holds each socket inode.
    owner: HashMap<u32, u32>,
    /// Sockets no process Holtty may look into holds (other users'): not looked for again.
    unowned: HashSet<u32>,
    first: bool,
}

/// One TCP socket now: its inode and the bytes it received and sent (acknowledged) since it opened.
#[derive(Debug, PartialEq)]
struct Socket {
    inode: u32,
    rx: u64,
    tx: u64,
}

impl NetSource {
    pub fn open() -> Option<Self> {
        let fd = unsafe {
            libc::socket(
                libc::AF_NETLINK,
                libc::SOCK_DGRAM | libc::SOCK_CLOEXEC,
                libc::NETLINK_INET_DIAG,
            )
        };
        if fd < 0 {
            return None;
        }
        let sock = unsafe { OwnedFd::from_raw_fd(fd) };
        // A kernel that does not answer must not hold up the page.
        let wait = libc::timeval {
            tv_sec: 1,
            tv_usec: 0,
        };
        unsafe {
            libc::setsockopt(
                sock.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_RCVTIMEO,
                (&wait as *const libc::timeval).cast(),
                std::mem::size_of::<libc::timeval>() as u32,
            )
        };
        Some(NetSource {
            sock,
            last: HashMap::new(),
            owner: HashMap::new(),
            unowned: HashSet::new(),
            first: true,
        })
    }

    /// Bytes per process since the previous call; the first call is the baseline and moves nothing.
    pub fn moved(&mut self) -> Option<Moved> {
        let mut now = self.dump(libc::AF_INET as u8)?;
        now.extend(self.dump(libc::AF_INET6 as u8)?);
        let mut deltas = Vec::new();
        for s in &now {
            let (rx, tx) = match self.last.get(&s.inode) {
                Some(&(rx, tx)) => (s.rx.saturating_sub(rx), s.tx.saturating_sub(tx)),
                // Opened since the last read: all of it is new.
                None if !self.first => (s.rx, s.tx),
                None => (0, 0),
            };
            if rx + tx > 0 {
                deltas.push((s.inode, rx, tx));
            }
        }
        self.first = false;
        self.last = now.iter().map(|s| (s.inode, (s.rx, s.tx))).collect();
        // Look up the holders again only for sockets not seen before.
        let new = |i: &u32| !self.owner.contains_key(i) && !self.unowned.contains(i);
        if deltas.iter().any(|(i, _, _)| new(i)) {
            self.owner = socket_owners();
            self.unowned.retain(|i| self.last.contains_key(i));
            self.unowned.extend(
                deltas
                    .iter()
                    .map(|(i, _, _)| *i)
                    .filter(|i| !self.owner.contains_key(i)),
            );
        }
        let mut out = Moved::new();
        for (inode, rx, tx) in deltas {
            // Sockets of processes Holtty cannot look into (other users') stay unmatched.
            if let Some(&pid) = self.owner.get(&inode) {
                let e = out.entry(pid).or_default();
                e.0 += rx;
                e.1 += tx;
            }
        }
        Some(out)
    }

    /// Every TCP socket of one address family that is not listening.
    fn dump(&self, family: u8) -> Option<Vec<Socket>> {
        let mut req = [0u8; 72];
        req[0..4].copy_from_slice(&72u32.to_ne_bytes());
        req[4..6].copy_from_slice(&SOCK_DIAG_BY_FAMILY.to_ne_bytes());
        let flags = (libc::NLM_F_REQUEST | libc::NLM_F_DUMP) as u16;
        req[6..8].copy_from_slice(&flags.to_ne_bytes());
        // struct inet_diag_req_v2: family, protocol, extensions, pad, states, then a zero socket id.
        req[16] = family;
        req[17] = libc::IPPROTO_TCP as u8;
        req[18] = 1 << (INET_DIAG_INFO - 1);
        req[20..24].copy_from_slice(&(!(1u32 << TCP_LISTEN)).to_ne_bytes());
        let mut kernel: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
        kernel.nl_family = libc::AF_NETLINK as u16;
        let sent = unsafe {
            libc::sendto(
                self.sock.as_raw_fd(),
                req.as_ptr().cast(),
                req.len(),
                0,
                (&kernel as *const libc::sockaddr_nl).cast(),
                std::mem::size_of::<libc::sockaddr_nl>() as u32,
            )
        };
        if sent < 0 {
            return None;
        }
        let mut out = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n =
                unsafe { libc::recv(self.sock.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len(), 0) };
            if n <= 0 {
                return None;
            }
            match parse_dump(&buf[..n as usize], &mut out) {
                Batch::More => continue,
                Batch::Done => return Some(out),
                Batch::Failed => return None,
            }
        }
    }
}

enum Batch {
    More,
    Done,
    Failed,
}

/// The netlink messages of one `recv`, added to `out`.
fn parse_dump(mut buf: &[u8], out: &mut Vec<Socket>) -> Batch {
    let u16_at = |b: &[u8], i: usize| u16::from_ne_bytes([b[i], b[i + 1]]);
    let u32_at = |b: &[u8], i: usize| u32::from_ne_bytes(b[i..i + 4].try_into().unwrap());
    let u64_at = |b: &[u8], i: usize| u64::from_ne_bytes(b[i..i + 8].try_into().unwrap());
    while buf.len() >= 16 {
        let len = u32_at(buf, 0) as usize;
        if len < 16 || len > buf.len() {
            return Batch::Failed;
        }
        let msg = &buf[16..len];
        match u16_at(buf, 4) {
            NLMSG_DONE => return Batch::Done,
            NLMSG_ERROR => return Batch::Failed,
            SOCK_DIAG_BY_FAMILY if msg.len() >= DIAG_MSG => {
                let inode = u32_at(msg, 68);
                let mut attrs = &msg[DIAG_MSG..];
                while attrs.len() >= 4 {
                    let alen = u16_at(attrs, 0) as usize;
                    if alen < 4 || alen > attrs.len() {
                        break;
                    }
                    let data = &attrs[4..alen];
                    // Sockets in TIME_WAIT have no inode and belong to no process any more.
                    if u16_at(attrs, 2) == INET_DIAG_INFO
                        && data.len() >= BYTES_RECEIVED + 8
                        && inode != 0
                    {
                        out.push(Socket {
                            inode,
                            rx: u64_at(data, BYTES_RECEIVED),
                            tx: u64_at(data, BYTES_ACKED),
                        });
                    }
                    attrs = &attrs[align(alen).min(attrs.len())..];
                }
            }
            _ => {}
        }
        buf = &buf[align(len).min(buf.len())..];
    }
    Batch::More
}

fn align(n: usize) -> usize {
    (n + 3) & !3
}

/// Socket inode → pid, for every process whose open files Holtty may look at.
fn socket_owners() -> HashMap<u32, u32> {
    let mut out = HashMap::new();
    for pid in pids() {
        let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            if let Some(inode) = fs::read_link(fd.path()).ok().and_then(|l| {
                l.to_str()?
                    .strip_prefix("socket:[")?
                    .strip_suffix(']')?
                    .parse()
                    .ok()
            }) {
                out.entry(inode).or_insert(pid);
            }
        }
    }
    out
}

fn pids() -> impl Iterator<Item = u32> {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
}

/* ---------- GPU ---------- */

/// DRM clients seen at the last read, so their engine time can be turned into a share.
pub struct GpuSource {
    last: HashMap<Client, Engines>,
    at: Instant,
}

/// One open GPU context: the device and the kernel's client id (several file descriptors can share one).
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Client {
    device: String,
    id: u64,
}

/// What one client's fdinfo says.
#[derive(Clone, Debug, Default, PartialEq)]
struct Fdinfo {
    driver: String,
    client: Option<Client>,
    engines: Engines,
    memory: Option<u64>,
}

/// Busy nanoseconds per engine, and how many engines of that kind the GPU has.
type Engines = HashMap<String, (u64, u64)>;

impl GpuSource {
    pub fn open() -> Self {
        GpuSource {
            last: HashMap::new(),
            at: Instant::now(),
        }
    }

    /// GPU clients of every process Holtty may look at; `None` when there are no kernel GPU devices. NVIDIA's
    /// own driver is left to NVML when `nvidia` read it.
    pub fn read(&mut self, nvidia: bool) -> Option<Vec<GpuUse>> {
        if !std::path::Path::new("/dev/dri").exists() {
            return None;
        }
        let now = Instant::now();
        let span = now.duration_since(self.at).as_nanos() as f64;
        self.at = now;
        let mut seen: HashMap<Client, Engines> = HashMap::new();
        let mut per_pid: HashMap<(u32, String), (Option<f32>, Option<u64>)> = HashMap::new();
        for pid in pids() {
            let Ok(fds) = fs::read_dir(format!("/proc/{pid}/fd")) else {
                continue;
            };
            for fd in fds.flatten() {
                let is_dri = fs::read_link(fd.path()).is_ok_and(|l| l.starts_with("/dev/dri/"));
                if !is_dri {
                    continue;
                }
                let Ok(text) = fs::read_to_string(format!(
                    "/proc/{pid}/fdinfo/{}",
                    fd.file_name().to_string_lossy()
                )) else {
                    continue;
                };
                let info = Fdinfo::parse(&text);
                let Some(client) = info.client.clone() else {
                    continue;
                };
                if (nvidia && info.driver.starts_with("nvidia"))
                    || (info.engines.is_empty() && info.memory.is_none())
                    || seen.contains_key(&client)
                {
                    continue;
                }
                let usage = self
                    .last
                    .get(&client)
                    .map(|before| busiest(&info.engines, before, span));
                seen.insert(client, info.engines);
                let e = per_pid.entry((pid, gpu_name(&info.driver))).or_default();
                if let Some(u) = usage {
                    e.0 = Some((e.0.unwrap_or(0.0) + u).min(100.0));
                }
                if let Some(m) = info.memory {
                    e.1 = Some(e.1.unwrap_or(0) + m);
                }
            }
        }
        // A client seen for the first time shows no usage until the next read measures it.
        let measured = !self.last.is_empty();
        self.last = seen;
        Some(
            per_pid
                .into_iter()
                .map(|((pid, device), (usage, memory))| GpuUse {
                    pid,
                    device,
                    usage: usage.or(measured.then_some(0.0)),
                    memory,
                })
                .collect(),
        )
    }
}

/// The busiest engine's share of `span` nanoseconds, 0–100; engines of one kind count as one.
fn busiest(now: &Engines, before: &Engines, span: f64) -> f32 {
    if span <= 0.0 {
        return 0.0;
    }
    now.iter()
        .filter_map(|(name, &(ns, capacity))| {
            let (was, _) = before.get(name)?;
            Some(ns.saturating_sub(*was) as f64 / (span * capacity.max(1) as f64) * 100.0)
        })
        .fold(0.0f64, f64::max)
        .clamp(0.0, 100.0) as f32
}

/// "i915" → "Intel".
fn gpu_name(driver: &str) -> String {
    match driver {
        "i915" | "xe" => "Intel",
        "amdgpu" | "radeon" => "AMD",
        "nouveau" | "nvidia" | "nvidia-drm" => "NVIDIA",
        "v3d" | "vc4" => "VideoCore",
        "panfrost" | "panthor" | "lima" => "Mali",
        "msm" => "Adreno",
        other => other,
    }
    .into()
}

impl Fdinfo {
    fn parse(text: &str) -> Self {
        let mut info = Fdinfo::default();
        let (mut pdev, mut id) = (String::new(), None);
        let mut capacity: HashMap<String, u64> = HashMap::new();
        let mut vram = None;
        for line in text.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key {
                "drm-driver" => info.driver = value.into(),
                "drm-pdev" => pdev = value.into(),
                "drm-client-id" => id = value.parse().ok(),
                _ => {}
            }
            if let Some(engine) = key.strip_prefix("drm-engine-capacity-") {
                if let Ok(n) = value.parse() {
                    capacity.insert(engine.into(), n);
                }
            } else if let Some(engine) = key.strip_prefix("drm-engine-") {
                if let Some(ns) = value.strip_suffix("ns").and_then(|n| n.trim().parse().ok()) {
                    info.engines.insert(engine.into(), (ns, 1));
                }
            } else if let Some(region) = key
                .strip_prefix("drm-memory-")
                .or_else(|| key.strip_prefix("drm-resident-"))
            {
                // Video memory: amdgpu's "vram", i915 and xe's "local0" on cards with their own memory.
                if (region.starts_with("vram") || region.starts_with("local"))
                    && let Some(b) = parse_size(value)
                {
                    vram = Some(vram.unwrap_or(0) + b);
                }
            }
        }
        for (engine, n) in capacity {
            if let Some(e) = info.engines.get_mut(&engine) {
                e.1 = n;
            }
        }
        info.memory = vram;
        info.client = id.map(|id| Client {
            device: if pdev.is_empty() {
                info.driver.clone()
            } else {
                pdev
            },
            id,
        });
        info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_fdinfo() {
        let info = Fdinfo::parse(
            "pos:\t0\nflags:\t02100002\nmnt_id:\t26\ndrm-driver:\ti915\ndrm-client-id:\t7\n\
             drm-pdev:\t0000:00:02.0\ndrm-engine-render:\t2000000 ns\ndrm-engine-video:\t0 ns\n\
             drm-engine-capacity-video:\t2\ndrm-total-system0:\t12 MiB\n",
        );
        assert_eq!(info.driver, "i915");
        assert_eq!(
            info.client,
            Some(Client {
                device: "0000:00:02.0".into(),
                id: 7
            })
        );
        assert_eq!(info.engines["render"], (2_000_000, 1));
        assert_eq!(info.engines["video"], (0, 2));
        assert_eq!(info.memory, None);
        let amd = Fdinfo::parse(
            "drm-driver:\tamdgpu\ndrm-client-id:\t3\ndrm-engine-gfx:\t500 ns\ndrm-memory-vram:\t2048 KiB\n\
             drm-memory-gtt:\t100 KiB\n",
        );
        assert_eq!(amd.memory, Some(2 << 20));
    }

    #[test]
    fn measures_the_busiest_engine() {
        let before = Engines::from([("render".into(), (0, 1)), ("video".into(), (0, 2))]);
        let now = Engines::from([
            ("render".into(), (250_000_000, 1)),
            ("video".into(), (1_000_000_000, 2)),
        ]);
        // One second: render busy a quarter of it, the two video engines half of theirs.
        assert_eq!(busiest(&now, &before, 1e9), 50.0);
        assert_eq!(busiest(&now, &now, 1e9), 0.0);
    }

    #[test]
    fn reads_socket_dumps() {
        // One socket message with a tcp_info attribute, then DONE.
        let mut info = vec![0u8; 232];
        info[BYTES_ACKED..BYTES_ACKED + 8].copy_from_slice(&1500u64.to_ne_bytes());
        info[BYTES_RECEIVED..BYTES_RECEIVED + 8].copy_from_slice(&9000u64.to_ne_bytes());
        let mut diag = vec![0u8; DIAG_MSG];
        diag[68..72].copy_from_slice(&4242u32.to_ne_bytes());
        diag.extend_from_slice(&((4 + info.len()) as u16).to_ne_bytes());
        diag.extend_from_slice(&INET_DIAG_INFO.to_ne_bytes());
        diag.extend_from_slice(&info);
        let message = |kind: u16, body: &[u8]| {
            let mut m = Vec::new();
            m.extend_from_slice(&((16 + body.len()) as u32).to_ne_bytes());
            m.extend_from_slice(&kind.to_ne_bytes());
            m.extend_from_slice(&[0; 10]);
            m.extend_from_slice(body);
            m
        };
        let mut buf = message(SOCK_DIAG_BY_FAMILY, &diag);
        buf.extend(message(NLMSG_DONE, &[0; 4]));
        let mut out = Vec::new();
        assert!(matches!(parse_dump(&buf, &mut out), Batch::Done));
        assert_eq!(
            out,
            vec![Socket {
                inode: 4242,
                rx: 9000,
                tx: 1500
            }]
        );
    }

    #[test]
    fn reads_tcp_sockets() {
        let mut net = NetSource::open().expect("netlink");
        assert!(net.moved().is_some());
        assert!(net.moved().is_some());
    }
}
