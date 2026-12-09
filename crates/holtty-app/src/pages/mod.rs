//! The pages a card opens in a dialog over the dashboard: Processes (the CPU card), Memory (what holds the RAM
//! and swap), GPU and Network (which processes use them), Temperature (every sensor and fan) and Disk (what fills the drive, by category). Your own processes and apps can be quit with two
//! clicks, and force quit if they do not quit within 5 seconds. The About page, from the title bar, holds the
//! version and its updates; the Settings page, also from the title bar, the color theme and appearance.

mod about;
mod disk;
mod gpu;
pub mod kit;
mod memory;
mod network;
mod processes;
mod settings;
mod temperature;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt, BoxShadow, ClickEvent, Context, Div, FontWeight, IntoElement,
    Modifiers, Pixels, Size, Stateful, div, ease_out_quint, point, prelude::*, px,
};
use holtty_core::Snapshot;
use holtty_core::format::bytes;
use holtty_core::procs::{self, Group, Process, Processes, Ram};
use holtty_core::usage::{GpuUsage, GpuUse, NetUsage, NetUse};

use crate::Dashboard;
use crate::theme::{self, p, space, text};

pub use disk::DiskView;
pub(crate) use disk::saved_dir;
use gpu::GpuView;
use kit::{border, icon_button};
use memory::MemView;
use network::NetView;
use processes::ProcView;
pub use temperature::TempLog;

/// How often the process list is read while a page shows it.
const REFRESH: Duration = Duration::from_secs(2);
/// A process asked to quit that is still there after this may be force quit.
const STUBBORN: Duration = Duration::from_secs(5);
/// An armed button forgets the first press after this.
const ARMED: Duration = Duration::from_secs(5);
/// How long the pointer rests on a card before its page's processes are read ahead of a click. Long enough
/// that sweeping across the cards reads nothing, short enough to be done by the time the click comes.
const INTENT: Duration = Duration::from_millis(120);

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Processes,
    Memory,
    Gpu,
    Temperature,
    Disk,
    Network,
    About,
    Settings,
}

impl Page {
    /// The cards' pages in the order the cards read, left to right and top to bottom: the keys 1 to 6.
    pub const CARDS: [Page; 6] = [
        Page::Processes,
        Page::Memory,
        Page::Gpu,
        Page::Temperature,
        Page::Disk,
        Page::Network,
    ];

    /// The number key that opens this page, from the dashboard or any other page.
    pub fn key(self) -> Option<usize> {
        Page::CARDS.iter().position(|p| *p == self).map(|i| i + 1)
    }

    /// The page a number key opens.
    fn of_key(key: &str) -> Option<Page> {
        let n: usize = key.parse().ok()?;
        Page::CARDS.get(n.checked_sub(1)?).copied()
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Processes => "Processes",
            Page::Memory => "Memory",
            Page::Gpu => "GPU",
            Page::Temperature => "Temperature",
            Page::Disk => "Disk",
            Page::Network => "Network",
            Page::About => "About Holtty",
            Page::Settings => "Settings",
        }
    }

    /// What the page reads along with the process list; `None` for the pages that read no processes.
    fn wants(self) -> Option<Want> {
        match self {
            Page::Disk | Page::Temperature | Page::About | Page::Settings => None,
            Page::Network => Some(Want {
                net: true,
                gpu: false,
            }),
            Page::Gpu => Some(Want {
                net: false,
                gpu: true,
            }),
            Page::Processes | Page::Memory => Some(Want::default()),
        }
    }
}

/// Which per-process readings the feed takes along with the process list.
#[derive(Clone, Copy, Default, PartialEq)]
struct Want {
    net: bool,
    gpu: bool,
}

enum Msg {
    List(Vec<Process>),
    /// `None` where the system cannot tell which process uses the network or GPU.
    Net(Option<Vec<NetUse>>),
    Gpu(Option<Vec<GpuUse>>),
    Note(String),
}

/// Processes to ask to quit, or to end at once.
struct Order {
    pids: Vec<(u32, u64)>,
    force: bool,
}

/// The process list, read on its own thread while a page shows it.
struct Feed {
    want: Want,
    rx: Receiver<Msg>,
    orders: Sender<Order>,
    list: Vec<Process>,
    groups: Vec<Group>,
    ram: Option<Ram>,
    loaded: bool,
    /// Each process's traffic and GPU use, when the page wants them: `None` until the first reading,
    /// `Some(None)` where the system cannot tell.
    net: Option<Option<Vec<NetUse>>>,
    gpu: Option<Option<Vec<GpuUse>>>,
}

impl Feed {
    fn start(want: Want) -> Self {
        let (tx, rx) = mpsc::channel();
        let (orders, inbox) = mpsc::channel::<Order>();
        thread::Builder::new()
            .name("holtty-processes".into())
            .spawn(move || {
                let Ok(mut p) = Processes::new() else {
                    let _ = tx.send(Msg::Note("The processes could not be read.".into()));
                    return;
                };
                // Network and GPU use are differences too; their first reading is the baseline.
                let mut net = want.net.then(NetUsage::new).flatten();
                if want.net && net.is_none() {
                    let _ = tx.send(Msg::Net(None));
                }
                let mut gpu = want.gpu.then(GpuUsage::new);
                if let Some(g) = gpu.as_mut()
                    && g.read().is_none()
                {
                    let _ = tx.send(Msg::Gpu(None));
                    gpu = None;
                }
                // CPU use is a difference: a first short interval so the list does not open empty.
                thread::sleep(Duration::from_millis(400));
                loop {
                    if tx.send(Msg::List(p.read())).is_err() {
                        return;
                    }
                    // A reading that failed this time keeps the last one on the page.
                    if let Some(n) = net.as_mut().and_then(NetUsage::read) {
                        let _ = tx.send(Msg::Net(Some(n)));
                    }
                    if let Some(g) = gpu.as_mut() {
                        let _ = tx.send(Msg::Gpu(g.read()));
                    }
                    match inbox.recv_timeout(REFRESH) {
                        Ok(order) => {
                            for (pid, start) in order.pids {
                                if let Err(e) = p.quit(pid, Some(start), order.force) {
                                    let _ = tx.send(Msg::Note(e));
                                }
                            }
                            thread::sleep(Duration::from_millis(300));
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
            .expect("process thread");
        Feed {
            want,
            rx,
            orders,
            list: Vec::new(),
            groups: Vec::new(),
            ram: None,
            loaded: false,
            net: None,
            gpu: None,
        }
    }
}

/// Processes asked to quit, watched until they are gone.
struct Pending {
    /// What the outcome says: the process's or app's name.
    label: String,
    /// The stuck key a Force quit button looks for.
    key: String,
    pids: Vec<(u32, u64)>,
    freed: u64,
    force: bool,
    at: Instant,
}

/// The process row the user clicked. While one is picked it stays highlighted and its list keeps the order
/// it had, so the row does not move away as the numbers change; the numbers themselves stay live.
#[derive(Default)]
pub struct Pick {
    pid: Option<u32>,
    /// The list's pids, in the order shown when the row was picked.
    order: Rc<[u32]>,
}

impl Pick {
    fn on(&self) -> bool {
        self.pid.is_some()
    }

    /// Put `items` back in the order they had when the row was picked; rows that came since go after, in
    /// their own order. Nothing changes while no row is picked.
    pub fn arrange<T>(&self, items: &mut [T], pid: impl Fn(&T) -> u32) {
        if !self.on() {
            return;
        }
        let at: HashMap<u32, usize> = self
            .order
            .iter()
            .enumerate()
            .map(|(i, p)| (*p, i))
            .collect();
        items.sort_by_key(|t| at.get(&pid(t)).copied().unwrap_or(usize::MAX));
    }
}

/// Everything the pages keep between frames.
pub struct Pages {
    pub page: Option<Page>,
    pick: Pick,
    feed: Option<Feed>,
    arm: Option<(String, Instant)>,
    pending: Vec<Pending>,
    /// Keys of processes and apps that did not quit when asked: they get a Force quit button.
    stuck: HashSet<String>,
    note: Option<(String, bool)>,
    procs: ProcView,
    mem: MemView,
    net: NetView,
    gpu: GpuView,
    /// Every temperature sensor over the last 10 minutes, kept while the dashboard runs.
    pub temps: TempLog,
    pub disk: DiskView,
    /// The card the pointer rests on and since when, so its page's processes can be read before the click.
    intent: Option<(Page, Instant)>,
}

impl Pages {
    /// Whether the open page (or dashboard) has anything that animates between 1-second readings.
    pub fn animating(&self) -> bool {
        match self.page {
            None => true,
            Some(Page::Disk | Page::Memory | Page::Processes) => true,
            Some(Page::Gpu) => self.feed.as_ref().is_none_or(|f| f.gpu.is_none()),
            Some(Page::Network) => self.feed.as_ref().is_none_or(|f| f.net.is_none()),
            Some(Page::Temperature | Page::About | Page::Settings) => false,
        }
    }
}

impl Default for Pages {
    fn default() -> Self {
        Pages {
            page: None,
            pick: Pick::default(),
            feed: None,
            arm: None,
            pending: Vec::new(),
            stuck: HashSet::new(),
            note: None,
            procs: ProcView::default(),
            mem: MemView::default(),
            net: NetView::default(),
            gpu: GpuView::default(),
            temps: TempLog::default(),
            disk: DiskView::load(),
            intent: None,
        }
    }
}

impl Dashboard {
    /// Open `page`, over the dashboard or in place of the page that is open.
    pub fn open(&mut self, page: Page) {
        let p = &mut self.pages;
        if p.page == Some(page) {
            return;
        }
        if p.page == Some(Page::Disk) {
            p.disk.closed = Some(Instant::now());
        }
        // What was being quit belongs to the page that is left.
        p.pending.clear();
        p.stuck.clear();
        p.intent = None;
        p.arm = None;
        p.note = None;
        p.pick = Pick::default();
        match page.wants() {
            Some(want) => {
                if p.feed.as_ref().is_none_or(|f| f.want != want) {
                    p.feed = Some(Feed::start(want));
                }
            }
            None => p.feed = None,
        }
        if page == Page::Disk
            && let Some(d) = self.last.as_ref().and_then(|s| s.disk.as_ref())
        {
            p.disk.opened(d);
        }
        match page {
            Page::Network => p.net = NetView::default(),
            Page::Gpu => p.gpu = GpuView::default(),
            _ => {}
        }
        if page == Page::Memory {
            p.mem.opened();
        }
        p.page = Some(page);
    }

    pub fn close(&mut self) {
        let p = &mut self.pages;
        if p.page == Some(Page::Disk) {
            p.disk.closed = Some(Instant::now());
        }
        p.page = None;
        p.pick = Pick::default();
        p.feed = None; // its thread ends at its next send
        p.arm = None;
        p.note = None;
        p.pending.clear();
        p.stuck.clear();
        p.intent = None;
        // Reset card element IDs so GPUI clears any stuck `.active()` pressed state from fast clicks.
        self.cards_epoch = self.cards_epoch.wrapping_add(1);
    }

    /// The pointer came onto a card (`Some`) or left it (`None`).
    pub fn intent(&mut self, page: Option<Page>) {
        let p = &mut self.pages;
        if p.page.is_none() {
            p.intent = page.map(|page| (page, Instant::now()));
        }
    }

    /// Take what the page threads sent. True when something changed.
    pub fn poll_pages(&mut self) -> bool {
        let memory = self.last.as_ref().map(|s| s.memory.clone());
        let p = &mut self.pages;
        let mut fresh = false;
        // Prefetch on intent: with the pointer resting on a card, its page's processes are read already, so
        // the page opens on its list instead of on a placeholder. Leaving the cards drops the reading.
        if p.page.is_none() {
            match p.intent.and_then(|(page, at)| Some((page.wants()?, at))) {
                Some((want, at)) if at.elapsed() >= INTENT => {
                    if p.feed.as_ref().is_none_or(|f| f.want != want) {
                        p.feed = Some(Feed::start(want));
                    }
                }
                Some(_) => {}
                None => p.feed = None,
            }
        }
        if let Some(feed) = &mut p.feed {
            loop {
                match feed.rx.try_recv() {
                    Ok(Msg::List(list)) => {
                        feed.groups = procs::groups(&list);
                        if let Some(m) = &memory {
                            feed.ram = Some(procs::ram(&list, m));
                        }
                        feed.list = list;
                        feed.loaded = true;
                        p.note = settle(&mut p.pending, &mut p.stuck, &feed.list).or(p.note.take());
                    }
                    Ok(Msg::Net(n)) => feed.net = Some(n),
                    Ok(Msg::Gpu(g)) => feed.gpu = Some(g),
                    Ok(Msg::Note(n)) => p.note = Some((n, true)),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        feed.loaded = true;
                        break;
                    }
                }
                // Read ahead under the dashboard, the list waits for its page without drawing anything.
                fresh |= p.page.is_some();
            }
        }
        fresh |= p.disk.poll(p.page == Some(Page::Disk));
        fresh |= p.mem.poll();
        if p.arm.as_ref().is_some_and(|(_, at)| at.elapsed() > ARMED) {
            p.arm = None;
            fresh = true;
        }
        fresh
    }

    /// A key pressed in the window. True when it changed something.
    ///
    /// Keyboard first: 1 to 6 open the cards' pages in the order the cards read, from the dashboard or from
    /// another page; on the Processes page, where typed digits go to the filter (they find a PID), Ctrl+1 to 6
    /// (⌘ on a Mac) do. Ctrl/⌘+F finds a process. Esc steps back: the picked row, the filter, the page.
    pub fn on_key(&mut self, key: &str, typed: Option<&str>, m: Modifiers) -> bool {
        // Ctrl on Linux and Windows, ⌘ on a Mac.
        let shortcut = m.control || m.platform;
        let command = shortcut || m.alt;
        let page = self.pages.page;
        if let Some(to) = Page::of_key(key)
            && !m.alt
            && !m.shift
            && (shortcut || page != Some(Page::Processes))
        {
            self.open(to);
            return true;
        }
        if shortcut && key == "f" {
            self.open(Page::Processes);
            return true;
        }
        if shortcut && key == "," {
            self.open(Page::Settings);
            return true;
        }
        let Some(page) = page else {
            return false;
        };
        match (page, key) {
            (_, "escape") if self.pages.pick.on() => self.pages.pick = Pick::default(),
            (Page::Processes, "escape") if !self.pages.procs.filter.is_empty() => {
                self.pages.procs.filter.clear();
            }
            (_, "escape") => self.close(),
            (Page::Processes, "backspace") => {
                let filter = &mut self.pages.procs.filter;
                if m.platform {
                    // ⌘⌫ deletes to the start, as in any Mac text field.
                    filter.clear();
                } else if command {
                    // Ctrl⌫ (⌥⌫ on a Mac) deletes the last word.
                    let word = filter
                        .trim_end()
                        .trim_end_matches(|c: char| !c.is_whitespace());
                    filter.truncate(word.len());
                } else {
                    filter.pop();
                }
                self.pages.procs.shown = processes::SHOWN;
            }
            (Page::Processes, _) if !command => {
                let Some(t) = typed.filter(|t| !t.chars().any(char::is_control)) else {
                    return false;
                };
                self.type_filter(t);
            }
            (Page::Disk, "backspace" | "left") => return self.pages.disk.up(),
            (Page::Memory, "backspace" | "left") => return self.pages.mem.up(),
            _ => return false,
        }
        true
    }

    /// Text typed or pasted into the Processes filter: one line, at most 60 characters.
    pub fn type_filter(&mut self, text: &str) {
        let p = &mut self.pages;
        let room = 60usize.saturating_sub(p.procs.filter.chars().count());
        let line = text.chars().map(|c| if c.is_control() { ' ' } else { c });
        p.procs.filter.extend(line.take(room));
        p.procs.shown = processes::SHOWN;
        p.arm = None;
    }

    /// A process row that can be picked: a click highlights it and holds the list still, a second click (or
    /// Esc) lets it go. `order` is the list's pids as shown, kept as the order to hold.
    fn pickable(
        &self,
        row: Div,
        pid: u32,
        order: &Rc<[u32]>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let picked = self.pages.pick.pid == Some(pid);
        let order = order.clone();
        let t = theme::p();
        let (on, edge) = (t.selected, t.accent);
        row.relative()
            .id(("pick", pid as usize))
            .cursor_pointer()
            .when(picked, |r| {
                r.bg(on).hover(move |s| s.bg(on)).child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .bg(edge),
                )
            })
            .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
                let pick = &mut d.pages.pick;
                if pick.pid == Some(pid) {
                    *pick = Pick::default();
                } else {
                    pick.pid = Some(pid);
                    pick.order = order.clone();
                }
                cx.notify();
            }))
    }

    /// Press a dangerous button: the first press arms it, the second returns true.
    fn press(&mut self, key: &str) -> bool {
        let p = &mut self.pages;
        let armed = p
            .arm
            .as_ref()
            .is_some_and(|(a, at)| a == key && at.elapsed() <= ARMED);
        if armed {
            p.arm = None;
        } else {
            p.arm = Some((key.to_string(), Instant::now()));
        }
        armed
    }

    fn armed(&self, key: &str) -> bool {
        self.pages
            .arm
            .as_ref()
            .is_some_and(|(a, at)| a == key && at.elapsed() <= ARMED)
    }

    /// Ask processes to quit, or end them; `key` is what a Force quit button looks for if they do not.
    fn send_quit(&mut self, label: String, key: String, targets: Vec<Process>, force: bool) {
        let p = &mut self.pages;
        let Some(feed) = &p.feed else { return };
        let pids: Vec<(u32, u64)> = targets.iter().map(|t| (t.pid, t.start)).collect();
        if pids.is_empty() {
            return;
        }
        let freed = targets.iter().map(|t| t.memory + t.swap).sum();
        let _ = feed.orders.send(Order {
            pids: pids.clone(),
            force,
        });
        p.stuck.remove(&key);
        p.pending.retain(|x| x.key != key);
        p.pending.push(Pending {
            label,
            key,
            pids,
            freed,
            force,
            at: Instant::now(),
        });
        p.note = None;
    }

    /// Whether something with this key is being asked to quit right now.
    fn quitting(&self, key: &str) -> bool {
        self.pages.pending.iter().any(|x| x.key == key)
    }

    /// The open page as a dialog over the dashboard.
    pub fn page_overlay(
        &self,
        snap: &Snapshot,
        time: f32,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let page = self.pages.page?;
        let (vw, vh) = (f32::from(viewport.width), f32::from(viewport.height));
        let page_w = (vw - 32.).min(1280.);
        // What the body has for its cards: the page less its border and padding.
        let width = page_w - 2. - 2. * f32::from(space::L);
        let body = match page {
            Page::Processes => self.processes_page(time, cx),
            Page::Memory => self.memory_page(snap, time, width, cx),
            Page::Gpu => self.gpu_page(snap, time, cx),
            Page::Temperature => self.temperature_page(snap),
            Page::Disk => self.disk_page(snap, time, width, cx),
            Page::Network => self.network_page(snap, time, cx),
            Page::About => self.about_page(cx),
            Page::Settings => self.settings_page(cx),
        };
        let t = p();
        // The title lines up with the cards' left edge and the close button's glyph with their right edge.
        let head = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(space::M)
            .h(px(48.))
            .pl(space::L)
            .pr(px(10.))
            .border_b_1()
            .border_color(border())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .child(div().font_weight(FontWeight::MEDIUM).child(page.title()))
                    .children(page.key().map(|k| {
                        crate::widgets::keycap(k)
                            .id("page-key")
                            .tooltip(kit::tip(format!(
                                "{k} opens this page from the dashboard; {}{k} from any page",
                                kit::SHORTCUT
                            )))
                    })),
            )
            .child(
                icon_button("page-close", "close", true)
                    .tooltip(kit::tip("Close (Esc)"))
                    .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                        d.close();
                        cx.notify();
                    })),
            );
        // Ease-out fades on what just appeared, keyed so that opening a page fades in the scrim and the panel,
        // while switching to another page (1 to 6) fades in only the new content: the panel stays put, and
        // nothing behind it flashes through. With reduced motion, everything just appears.
        let still = theme::still();
        let fade = |el: Stateful<Div>, id: (&'static str, usize)| -> gpui::AnyElement {
            if still {
                return el.into_any_element();
            }
            let fade = Animation::new(std::time::Duration::from_millis(theme::FADE_MS))
                .with_easing(ease_out_quint());
            el.with_animation(id, fade, |el, k| el.opacity(k))
                .into_any_element()
        };
        let backdrop = div()
            .id("backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(t.scrim)
            .occlude()
            .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                d.close();
                cx.notify();
            }));
        let content = div()
            .id(("page-content", page as usize))
            .child(body.flex().flex_col().gap(space::M));
        let panel = div()
            .id("page")
            .occlude()
            .w(px(page_w))
            .h(px((vh - 48.).max(200.)))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(theme::surface_radius())
            .border_1()
            .border_color(t.control)
            .bg(t.bg)
            .shadow(vec![BoxShadow {
                color: t.shadow,
                offset: point(px(0.), px(24.)),
                blur_radius: px(64.),
                spread_radius: px(-20.),
            }])
            .text_size(text::UI)
            .child(head)
            .child(
                div()
                    .id(("page-body", page as usize))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .p(space::L)
                    .child(fade(content, ("content-in", page as usize))),
            );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(fade(backdrop, ("backdrop-in", 0)))
                .child(fade(panel, ("page-in", 0))),
        )
    }

    fn note_line(&self) -> Option<Div> {
        self.pages
            .note
            .as_ref()
            .map(|(text, error)| kit::note(text, *error))
    }
}

/// Check on the processes asked to quit: say when they are gone, or that they did not quit.
fn settle(
    pending: &mut Vec<Pending>,
    stuck: &mut HashSet<String>,
    list: &[Process],
) -> Option<(String, bool)> {
    let alive: HashMap<u32, u64> = list.iter().map(|p| (p.pid, p.start)).collect();
    let mut note = None;
    pending.retain(|x| {
        let left = x
            .pids
            .iter()
            .filter(|(pid, start)| alive.get(pid) == Some(start))
            .count();
        if left == 0 {
            note = Some((
                format!(
                    "{} {}: about {} back.",
                    if x.force { "Force quit" } else { "Quit" },
                    x.label,
                    bytes(x.freed as f64)
                ),
                false,
            ));
            return false;
        }
        let late = x.at.elapsed() > if x.force { Duration::from_millis(1500) } else { STUBBORN };
        if late {
            if x.force {
                note = Some((format!("{}: {left} could not be stopped.", x.label), true));
            } else {
                stuck.insert(x.key.clone());
                note = Some((
                    format!(
                        "{} is still running {} after being asked to quit. Use Force quit to stop it.",
                        x.label,
                        if left == 1 { "a process".to_string() } else { format!("{left} processes") }
                    ),
                    true,
                ));
            }
            return false;
        }
        true
    });
    note
}

/// A "Show 40 more" button under a list.
fn more(
    id: &'static str,
    left: usize,
    step: usize,
    on: impl Fn(&mut Dashboard) + 'static,
    cx: &mut Context<Dashboard>,
) -> impl IntoElement {
    div().flex().justify_center().mt(space::M).child(
        kit::tool_button(id, None, format!("Show {} more", left.min(step)), false).on_click(
            cx.listener(move |d, _: &ClickEvent, _, cx| {
                on(d);
                cx.notify();
            }),
        ),
    )
}

/// Asks for Full Disk Access on a Mac that has not given it: what it is for, how to turn it on, and a button
/// to the list in System Settings. With `dismiss`, a "Not now" that hides it for good (the welcome).
pub fn access_notice(
    id: &'static str,
    dismiss: bool,
    cx: &mut gpui::Context<Dashboard>,
) -> gpui::Div {
    use gpui::{ClickEvent, ParentElement, Styled};
    let t = p();
    let open = kit::accent_button((id, 0usize), Some("lock"), "Open Full Disk Access").on_click(
        cx.listener(|_, _: &ClickEvent, _, cx| {
            cx.open_url(holtty_core::access::SETTINGS_URL);
        }),
    );
    let later = dismiss.then(|| {
        kit::tool_button((id, 1usize), None, "Not now", false).on_click(cx.listener(
            |d, _: &ClickEvent, _, cx| {
                d.dismiss_welcome();
                cx.notify();
            },
        ))
    });
    gpui::div()
        .flex()
        .flex_col()
        .gap(space::S)
        .p(space::M)
        .rounded(theme::control_radius())
        .border_1()
        .border_color(t.accent.opacity(0.35))
        .bg(t.accent.opacity(0.06))
        .child(
            gpui::div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(t.fg)
                .child("Let Holtty see your whole disk"),
        )
        .child(gpui::div().text_size(text::META).text_color(t.muted).child(
            "macOS keeps Desktop, Documents, Downloads, iCloud Drive and other apps' data from Holtty until \
             you give it Full Disk Access, so the Disk page leaves them out. Holtty only adds up sizes; \
             nothing leaves your Mac.",
        ))
        .child(gpui::div().text_size(text::META).text_color(t.muted).child(
            "In the list, turn Holtty on, then choose Quit & Reopen. If it is on already, an update changed \
             Holtty since: select it, remove it with \u{2212}, and add it again with +.",
        ))
        .child(
            gpui::div()
                .flex()
                .gap(space::S)
                .mt(space::XS)
                .child(open)
                .children(later),
        )
}

#[cfg(test)]
mod tests {
    use super::Page;

    #[test]
    fn number_keys_follow_the_cards() {
        for (i, page) in Page::CARDS.iter().enumerate() {
            let key = (i + 1).to_string();
            assert!(Page::of_key(&key) == Some(*page));
            assert_eq!(page.key(), Some(i + 1));
        }
        assert!(Page::of_key("0").is_none() && Page::of_key("7").is_none());
        assert!(Page::of_key("a").is_none() && Page::About.key().is_none());
    }
}
