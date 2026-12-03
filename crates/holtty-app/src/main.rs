//! Holtty desktop app: the dashboard as a native GPU-drawn window (GPUI), on macOS, Linux and Windows.
// A window app on Windows: started from Explorer, a release build opens no console beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dots;
mod icons;
mod pages;
mod stats;
mod theme;
mod titlebar;
mod update;
mod widgets;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Application, Bounds, ClickEvent, Context, FocusHandle, IntoElement,
    KeyBinding, KeyDownEvent, Menu, MenuItem, MouseButton, Render, ScrollHandle, Stateful, Timer,
    TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, actions, canvas, div,
    point, prelude::*, px, size,
};
use holtty_core::matrix::Paint;
use holtty_core::ramp;
use holtty_core::view::{self, Cards};
use holtty_core::{History, Point, Sampler, Snapshot};

use crate::dots::{Fill, Graph, Series};
use crate::pages::{Page, Pages, kit};
use crate::stats::Stats;
use crate::theme::{p, space, text};
use crate::update::{Status, Updater};
use crate::widgets::{
    CARD, caption, caption_hint, card, chips, kv, mark, meter_row, reading, value,
};

actions!(holtty, [Quit, About, CheckForUpdates]);

/// Frames per second for the twinkle; the readings themselves come once a second.
const FRAME: Duration = Duration::from_millis(83);
const SAMPLE: Duration = Duration::from_secs(1);
/// How often the recent readings are saved, besides when the window closes and when Holtty quits.
const SAVE_EVERY: Duration = Duration::from_secs(30);

struct Dashboard {
    history: History,
    last: Option<Snapshot>,
    readings: Receiver<Snapshot>,
    started: Instant,
    /// Whether the window had focus at the last frame. Unfocused, the dots stop twinkling and the window
    /// redraws only when a reading arrives, so a dashboard left in the background costs next to nothing.
    active: bool,
    /// The page a card opened, if any, and what it keeps.
    pages: Pages,
    focus: FocusHandle,
    cores: f32,
    /// The overlay with what Holtty itself costs.
    stats: Stats,
    /// Whether a press on the title bar may still turn into moving the window (Linux).
    press: Rc<Cell<bool>>,
    /// The cards' scroll area, read after each layout to see whether the cards fit the window.
    scroll: ScrollHandle,
    fit: Rc<Cell<Fit>>,
    pub updater: Updater,
    /// The first-start welcome is still to be shown (on a Mac without Full Disk Access).
    welcome: bool,
    /// Whether a window shows the dashboard. On a Mac, closing the window keeps Holtty recording in the
    /// Dock; clicking the icon opens the window again on the same history.
    shown: bool,
    /// When the history was last saved.
    saved: Instant,
}

/// Whether the cards show their detail rows. With the window too short for every card in full, the cards
/// drop their details (cores, meters, key/value rows: all of it is in the pages they open) rather than be cut
/// off at the window's edge. Decided from the last layout, so it follows the real content on any platform,
/// font or core count instead of a guessed breakpoint.
#[derive(Clone, Copy, Default)]
struct Fit {
    compact: bool,
    /// The height the full cards needed, per layout (narrow, wide); zero until measured.
    need: [f32; 2],
}

impl Fit {
    /// The fit after a layout in the `wide` arrangement whose scroll area was `height` tall and
    /// overflowed by `overflow`.
    fn next(mut self, wide: bool, height: f32, overflow: f32) -> Fit {
        if height <= 0. {
            return self;
        }
        let need = &mut self.need[wide as usize];
        if !self.compact {
            if overflow > 1. {
                *need = height + overflow;
                self.compact = true;
            }
        } else if *need == 0. || height >= *need {
            // Tall enough again, or this arrangement was never tried in full.
            self.compact = false;
        }
        self
    }
}

impl Dashboard {
    fn new(cx: &mut Context<Self>) -> Self {
        let (tx, rx) = mpsc::channel();
        // The sampler holds GPU driver handles that stay on the thread that opened them.
        thread::Builder::new()
            .name("holtty-sampler".into())
            .spawn(move || {
                let Ok(mut sampler) = Sampler::new() else {
                    return;
                };
                sampler.warm_up();
                loop {
                    let started = Instant::now();
                    if tx.send(sampler.sample()).is_err() {
                        return;
                    }
                    thread::sleep(SAMPLE.saturating_sub(started.elapsed()));
                }
            })
            .expect("sampler thread");

        cx.spawn(async move |this, cx| {
            let mut wait = FRAME;
            loop {
                Timer::after(wait).await;
                let alive = this.update(cx, |d, cx| {
                    let mut fresh = d.poll_pages() | d.stats.poll() | d.updater.poll();
                    while let Ok(snap) = d.readings.try_recv() {
                        d.history.push(Point::from(&snap));
                        d.pages.temps.record(&snap.temperature);
                        d.last = Some(snap);
                        fresh = true;
                    }
                    if d.saved.elapsed() >= SAVE_EVERY {
                        d.save_history();
                    }
                    if d.shown && (fresh || d.active) {
                        cx.notify();
                    }
                    // With the window closed only the readings go on: one look a second is enough.
                    if d.shown { FRAME } else { SAMPLE }
                });
                match alive {
                    Ok(next) => wait = next,
                    Err(_) => break,
                }
            }
        })
        .detach();

        let mut history = History::default();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        history.restore(load_history(), now_ms);

        Dashboard {
            history,
            shown: true,
            saved: Instant::now(),
            last: None,
            readings: rx,
            started: Instant::now(),
            active: true,
            pages: Pages::default(),
            focus: cx.focus_handle(),
            cores: thread::available_parallelism().map_or(1, |n| n.get()) as f32,
            stats: Stats::new(),
            press: Rc::default(),
            scroll: ScrollHandle::new(),
            fit: Rc::default(),
            updater: Updater::new(),
            welcome: welcome_file().is_some_and(|f| !f.exists()),
        }
    }

    /// Save the recent readings, so a Holtty quit and started again goes on from them.
    fn save_history(&mut self) {
        self.saved = Instant::now();
        let Some(path) = history_file() else { return };
        let points: Vec<Point> = self.history.points().copied().collect();
        // Ten minutes of readings are about 100 KB: written here, it is done before a quit goes on.
        let Ok(json) = serde_json::to_vec(&points) else {
            return;
        };
        let _ = path.parent().map(std::fs::create_dir_all);
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    /// The window closed: stop drawing and the pages' own work; the readings go on.
    fn hidden(&mut self) {
        self.shown = false;
        self.active = false;
        if self.pages.page.is_some() {
            self.close();
        }
        self.save_history();
    }

    /// "Not now" on the welcome: it does not come back.
    pub fn dismiss_welcome(&mut self) {
        self.welcome = false;
        if let Some(f) = welcome_file() {
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(f, b"");
        }
    }
}

/// Where the recent readings are saved.
fn history_file() -> Option<std::path::PathBuf> {
    Some(pages::saved_dir()?.join("history.json"))
}

fn load_history() -> Vec<Point> {
    history_file()
        .and_then(|f| std::fs::read(f).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Marks that the welcome was dismissed. Only a Mac has something to ask on the first start.
fn welcome_file() -> Option<std::path::PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    Some(std::env::home_dir()?.join("Library/Application Support/Holtty/welcomed"))
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.active = window.is_window_active();
        theme::follow(window.appearance());
        let building = Instant::now();
        self.stats.begin();
        let body = self.body(window, cx);
        let stats = self.stats.element((1000 / FRAME.as_millis()) as u32);
        let bar = titlebar::shown(window).then(|| {
            titlebar::Bar {
                press: self.press.clone(),
                tools: self.bar_tools(cx),
            }
            .element(window)
        });
        // Focus is kept under the title bar: a press where focus is taken counts as handled, and on Windows
        // a handled press on the bar never reaches the system, which moves the window and runs its buttons.
        let body = body.track_focus(&self.focus);
        let shell = theme::tabular(div())
            .on_action(cx.listener(|d, _: &About, _, cx| {
                d.open(Page::About);
                cx.notify();
            }))
            .on_action(cx.listener(|d, _: &CheckForUpdates, _, cx| {
                d.updater.check();
                d.open(Page::About);
                cx.notify();
            }))
            .on_key_down(cx.listener(|d, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
                // F12 is for developers: the overlay is hidden until it is pressed.
                if k.key == "f12" {
                    d.stats.shown = !d.stats.shown;
                    cx.notify();
                    return;
                }
                let command = k.modifiers.control || k.modifiers.platform || k.modifiers.alt;
                if d.on_page_key(&k.key, k.key_char.as_deref(), command) {
                    cx.notify();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(p().bg)
            .text_color(p().fg)
            .text_size(text::UI)
            .children(bar)
            .child(body.children(stats));
        self.stats.frame(building.elapsed());
        titlebar::frame(shell, window)
    }
}

impl Dashboard {
    /// What the title bar holds besides the window's controls: the update, once there is one to act on,
    /// and the button to the About page, where updates are looked for and turned on or off.
    fn bar_tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut tools = Vec::new();
        if let Some(pill) = self.update_pill(cx) {
            tools.push(pill.into_any_element());
        }
        tools.push(
            kit::icon_button("about", "info", true)
                .tooltip(kit::tip("About Holtty and updates"))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                    d.open(Page::About);
                    cx.notify();
                }))
                .into_any_element(),
        );
        tools
    }

    /// "Update to 0.2.0", "Updating… 40%" or "Restart to update", in the title bar.
    fn update_pill(&self, cx: &mut Context<Self>) -> Option<Stateful<gpui::Div>> {
        let pill = match &self.updater.status {
            Status::Available(v) => kit::accent(kit::tool_button(
                "update",
                Some("download"),
                format!("Update to {v}"),
                false,
            ))
            .tooltip(kit::tip(format!("Download and install Holtty {v}")))
            .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                d.updater.install();
                cx.notify();
            })),
            Status::Installing(_, k) => {
                kit::tool_button("update", None, format!("Updating… {:.0}%", k * 100.), false)
                    .cursor_default()
            }
            Status::Ready(v) => kit::accent(kit::tool_button(
                "update",
                Some("refresh"),
                "Restart to update",
                false,
            ))
            .tooltip(kit::tip(format!(
                "Holtty {v} is installed: restart to use it"
            )))
            .on_click(cx.listener(|d, _: &ClickEvent, _, cx| d.restart(cx))),
            _ => return None,
        };
        Some(pill.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
    }

    /// Start again as the version that was just installed.
    pub fn restart(&self, cx: &mut Context<Self>) {
        if let Some(exe) = &self.updater.exe {
            cx.set_restart_path(exe.clone());
        }
        cx.restart();
    }

    /// Everything under the title bar: the cards, and over them an open page.
    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        // The frame holds what floats (an open page, the stats overlay); the cards scroll inside it when the
        // window is too short for them, instead of cutting off their lower rows.
        let frame = div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col();
        let root = div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .p(space::L)
            .flex()
            .flex_col()
            .gap(space::M);
        let handle = self.scroll.clone();
        let scroll =
            move |root: gpui::Div| root.id("cards").track_scroll(&handle).overflow_y_scroll();
        let wide = window.viewport_size().width >= px(1180.);
        let full = !self.fit.get().compact;
        // After this frame's layout, see whether the cards fit; if that changes how they should be shown,
        // draw again at once rather than at the next reading.
        let (handle, fit, view) = (self.scroll.clone(), self.fit.clone(), cx.entity_id());
        let check = canvas(
            move |_, _, cx| {
                let height = f32::from(handle.bounds().size.height);
                let overflow = f32::from(handle.max_offset().height);
                let was = fit.get();
                let now = was.next(wide, height, overflow);
                fit.set(now);
                if now.compact != was.compact {
                    cx.notify(view);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        let Some(snap) = &self.last else {
            let time = self.started.elapsed().as_secs_f32();
            return frame.child(scroll(skeleton(root, wide, time)));
        };
        let cards = view::cards(snap, &self.history);
        let time = self.started.elapsed().as_secs_f32();
        let points: std::rc::Rc<[Point]> = self.history.points().copied().collect();
        let now = snap.at_ms;
        let series = |pick: fn(&Point) -> Option<f64>, paint, max| Series {
            points: points.clone(),
            now,
            pick,
            paint,
            max,
        };

        let cpu = cpu_card(
            &cards,
            full,
            Graph::new(
                series(|p| Some(p.cpu as f64), Paint::Rows(ramp::CPU), 100.0),
                None,
                time,
            ),
        );
        let memory = memory_card(&cards, full, time);
        let gpu = gpu_card(
            &cards,
            full,
            Graph::new(
                series(|p| p.gpu.map(f64::from), Paint::Rows(ramp::GPU), 100.0),
                None,
                time,
            ),
        );
        let temp = temp_card(
            &cards,
            full,
            Graph::new(
                series(|p| p.temp.map(f64::from), Paint::Rows(ramp::TEMP), 100.0),
                None,
                time,
            ),
        );
        let split = snap
            .disk
            .as_ref()
            .and_then(|d| self.pages.disk.summary_of(&d.mount))
            .map(|s| s.segments())
            .unwrap_or_default();
        let storage = storage_card(&cards, full, split, time);
        let scale = cards.network.scale;
        let net_graph = Graph::new(
            series(|p| Some(p.rx), Paint::Rows(ramp::DOWN), scale),
            Some(series(|p| Some(p.tx), Paint::Rows(ramp::UP), scale)),
            time,
        );
        let network = network_card(&cards, full, net_graph);
        // CPU opens the processes, Memory what holds it, GPU and Network who uses them, Temperature every
        // sensor, Storage what fills the drive.
        let cpu = openable(cpu, "cpu-card", Page::Processes, cx);
        let memory = openable(memory, "memory-card", Page::Memory, cx);
        let gpu = openable(gpu, "gpu-card", Page::Gpu, cx);
        let temp = openable(temp, "temp-card", Page::Temperature, cx);
        let storage = openable(storage, "storage-card", Page::Disk, cx);
        let network = openable(network, "network-card", Page::Network, cx);
        let overlay = self.page_overlay(snap, time, window.viewport_size(), cx);

        let top = [
            cpu.into_any_element(),
            memory.into_any_element(),
            gpu.into_any_element(),
            temp.into_any_element(),
        ];
        // The welcome: before anything else, what a Mac needs Holtty to be given.
        let root = if self.welcome && self.pages.disk.limited() {
            root.child(pages::access_notice("welcome", true, cx).flex_shrink_0())
        } else {
            root
        };
        let root = grid(root, wide, top, storage, network);
        frame.child(scroll(root)).child(check).children(overlay)
    }
}

/// Wide: CPU, Memory, GPU, Temperature over Storage and a three-wide Network. Narrower: two columns.
fn grid(
    root: gpui::Div,
    wide: bool,
    top: [gpui::AnyElement; 4],
    storage: impl IntoElement + Styled,
    network: impl IntoElement + Styled,
) -> gpui::Div {
    let [cpu, memory, gpu, temp] = top;
    // Rows share the height, but never shrink below what their cards hold.
    let row = || div().flex().gap(space::M).flex_1();
    // A bare column for a card to fill. Flex never lets an item's share drop below its own padding, so
    // sizing the cards themselves would leave a one-column card wider than the cards above it.
    let column = || div().flex().min_w(px(0.));
    if wide {
        root.child(
            row()
                .flex_grow()
                .child(cpu)
                .child(memory)
                .child(gpu)
                .child(temp),
        )
        // Storage one column, Network the other three with the two gaps between them, so both edges of
        // Storage line up with the CPU card above it.
        .child(
            row()
                .child(column().flex_1().child(storage))
                .child(column().span_3(space::M).child(network)),
        )
    } else {
        root.child(row().child(cpu).child(memory))
            .child(row().child(gpu).child(temp))
            .child(row().child(storage.flex_1()).child(network.flex_1()))
    }
}

/// Before the first reading: the same cards with their titles and empty dot grids, so nothing moves when
/// the numbers arrive.
fn skeleton(root: gpui::Div, wide: bool, time: f32) -> gpui::Div {
    let blank = |title: &str| {
        card(title, "").child(value("–", "")).child(
            Fill {
                percent: None,
                segments: Vec::new(),
                fallback: ramp::CPU,
                time,
            }
            .element(),
        )
    };
    let top = ["CPU", "Memory", "GPU", "Temperature"].map(|t| blank(t).into_any_element());
    grid(root, wide, top, blank("Storage"), blank("Network"))
}

/// A card that opens a page when clicked.
fn openable(
    card: gpui::Div,
    id: &'static str,
    page: Page,
    cx: &mut Context<Dashboard>,
) -> Stateful<gpui::Div> {
    let t = p();
    let (edge, pressed) = (t.fg.opacity(0.22), t.pressed);
    card.id(id)
        .group(CARD)
        .cursor_pointer()
        .hover(move |s| s.border_color(edge))
        .active(move |s| s.bg(pressed))
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| {
            d.open(page);
            window.focus(&d.focus);
            cx.notify();
        }))
}

trait Span3: Styled + Sized {
    /// Three columns of a four-column row whose fourth is `flex_1`: three shares of what is left after the
    /// row's gaps, plus the two gaps those columns would have between them.
    fn span_3(mut self, gap: gpui::Pixels) -> Self {
        let s = self.style();
        s.flex_grow = Some(3.);
        s.flex_shrink = Some(1.);
        s.flex_basis = Some((gap * 2.).into());
        self
    }
}
impl<T: Styled> Span3 for T {}

/// A card's dot graph. Compact cards let it get shorter, so that even two columns of cards fit a small window.
fn sized(graph: gpui::Canvas<()>, full: bool, mirrored: bool) -> gpui::Canvas<()> {
    if full {
        graph
    } else {
        graph.min_h(px(if mirrored { 72. } else { 40. }))
    }
}

fn cpu_card(cards: &Cards, full: bool, graph: Graph) -> gpui::Div {
    let c = &cards.cpu;
    let cores = div()
        .grid()
        .grid_cols(2)
        .gap_x(space::L)
        .gap_y(space::XS)
        .children(c.cores.iter().map(widgets::core_row));
    let mut details = div().flex().flex_col().gap(space::M).child(cores);
    if let Some(load) = &c.load {
        details = details.child(
            div()
                .pt(space::M)
                .border_t_1()
                .border_color(p().border)
                .child(kv("Load average", load)),
        );
    }
    card("CPU", &c.meta)
        .child(reading(&c.value, "%", full))
        .child(sized(graph.element(), full, false))
        .child(caption("10 min", "Show processes", "now", true))
        .when(full, |c| c.child(details))
}

fn memory_card(cards: &Cards, full: bool, time: f32) -> gpui::Div {
    let m = &cards.memory;
    card("Memory", &m.meta)
        .child(reading(&m.value, &m.unit, full))
        .child(sized(
            Fill {
                percent: Some(m.percent),
                segments: m.segments.clone(),
                fallback: ramp::MEM,
                time,
            }
            .element(),
            full,
            false,
        ))
        .child(caption("0%", "Show what uses memory", "100%", true))
        .when(full, |c| {
            c.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S)
                    .children(m.meters.iter().map(meter_row)),
            )
        })
}

fn gpu_card(cards: &Cards, full: bool, graph: Graph) -> gpui::Div {
    let g = &cards.gpu;
    let mut rows = div().flex().flex_col().gap(space::S);
    if let Some(v) = &g.vram {
        rows = rows.child(meter_row(v));
    }
    card("GPU", &g.meta)
        .child(reading(&g.value, "%", full))
        .child(sized(graph.element(), full, false))
        .child(caption("10 min", "Show processes", "now", true))
        .when(full, |c| {
            c.child(rows.children(g.rows.iter().map(|(k, v)| kv(k, v))))
        })
}

fn temp_card(cards: &Cards, full: bool, graph: Graph) -> gpui::Div {
    let t = &cards.temperature;
    let mut c = card("Temperature", &t.meta)
        .child(reading(&t.value, "°C", full))
        .child(sized(graph.element(), full, false))
        .child(caption_hint(
            "10 min",
            "0–100 °C",
            "Show every sensor",
            "now",
        ));
    if !full {
        return c;
    }
    if !t.chips.is_empty() {
        c = c.child(
            div()
                .flex()
                .flex_col()
                .gap(space::S)
                .child(
                    div()
                        .text_size(text::META)
                        .text_color(p().muted)
                        .child(t.chips_title.clone()),
                )
                .child(chips(&t.chips, t.chip_columns)),
        );
    }
    if !t.rows.is_empty() {
        c = c.child(
            div()
                .flex()
                .flex_col()
                .gap(space::S)
                .children(t.rows.iter().map(|(k, v)| kv(k, v))),
        );
    }
    c
}

/// The Storage card; with a scan of the disk, its fill is split by what fills the disk.
fn storage_card(
    cards: &Cards,
    full: bool,
    split: Vec<holtty_core::matrix::Segment>,
    time: f32,
) -> gpui::Div {
    let s = &cards.storage;
    card("Storage", &s.meta)
        .child(reading(&s.value, &s.unit, full))
        .child(sized(
            Fill {
                percent: s.percent,
                segments: split,
                fallback: ramp::DISK,
                time,
            }
            .element(),
            full,
            false,
        ))
        .child(caption("0%", "Show what fills the disk", "100%", true))
        .when(full, |c| {
            c.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S)
                    .child(meter_row(&s.used))
                    .children(s.rows.iter().map(|(k, v)| kv(k, v))),
            )
        })
}

fn network_card(cards: &Cards, full: bool, graph: Graph) -> gpui::Div {
    let n = &cards.network;
    // Each direction's legend: a mark in its graph's color and a muted name.
    let dir = |name: &str, tint, d: &view::Direction| {
        div()
            .flex()
            .flex_col()
            .gap(space::XS)
            .min_w(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .text_size(text::META)
                    .text_color(p().muted)
                    .child(mark(tint))
                    .child(name.to_string()),
            )
            .child(reading(&d.value, &d.unit, full))
            .when(full, |c| {
                c.child(div().mt(space::XS).child(kv("Peak", &d.peak)))
                    .child(kv("Since boot", &d.total))
            })
    };
    card("Network", &n.meta).child(
        div()
            .flex()
            .flex_1()
            .gap(space::XL)
            // Upload under Download, so the graph keeps most of the card's width. When the row is taller than
            // both, Download stays at the top and Upload settles at the bottom, level with the graph's caption,
            // instead of leaving the card's lower corner empty.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .justify_between()
                    .gap(if full { space::XL } else { space::M })
                    .w(px(240.))
                    .flex_shrink_0()
                    .child(dir("Download", ramp::theme::DOWN, &n.down))
                    .child(dir("Upload", ramp::theme::UP, &n.up)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S)
                    .flex_1()
                    .min_w(px(0.))
                    .child(sized(graph.element(), full, true))
                    .child(caption_hint(
                        "10 min",
                        &n.scale_label,
                        "Show processes",
                        "now",
                    )),
            ),
    )
}

/// The dashboard, kept while its window is closed (macOS), so it goes on recording.
struct Kept(gpui::Entity<Dashboard>);
impl gpui::Global for Kept {}

/// Open the dashboard's window: the one kept from a closed window, or a new one.
fn open_main(cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
    let kept = cx.try_global::<Kept>().map(|k| k.0.clone());
    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            // Our own bar replaces the system's: macOS keeps only its traffic lights, Windows
            // nothing, and Linux draws the whole frame where the compositor allows it.
            titlebar: Some(TitlebarOptions {
                title: Some("Holtty".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(13.), px(12.))),
            }),
            window_decorations: Some(WindowDecorations::Client),
            window_min_size: Some(size(px(760.), px(640.))),
            app_id: Some("holtty".into()),
            ..Default::default()
        },
        |window, cx| {
            let d = kept.unwrap_or_else(|| cx.new(Dashboard::new));
            d.update(cx, |d, _| {
                d.shown = true;
                d.active = true;
                window.focus(&d.focus);
            });
            d
        },
    );
    if let Ok(handle) = opened
        && let Ok(d) = handle.entity(cx)
    {
        cx.set_global(Kept(d));
    }
    cx.activate(true);
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    let app = Application::new().with_assets(icons::Assets);
    // The Dock icon clicked with no window open: show the dashboard again.
    app.on_reopen(|cx| {
        if cx.windows().is_empty() {
            open_main(cx);
        }
    });
    app.run(|cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        if cfg!(target_os = "macos") {
            cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
            cx.set_menus(vec![Menu {
                name: "Holtty".into(),
                items: vec![
                    MenuItem::action("About Holtty", About),
                    MenuItem::action("Check for Updates…", CheckForUpdates),
                    MenuItem::separator(),
                    MenuItem::action("Quit Holtty", Quit),
                ],
            }]);
        }
        open_main(cx);
        cx.on_window_closed(|cx| {
            if !cx.windows().is_empty() {
                return;
            }
            // A Mac app stays in the Dock with its window closed, and Holtty keeps recording there.
            // Elsewhere closing the window quits.
            if cfg!(target_os = "macos")
                && let Some(d) = cx.try_global::<Kept>().map(|k| k.0.clone())
            {
                d.update(cx, |d, _| d.hidden());
            } else {
                cx.quit();
            }
        })
        .detach();
        cx.on_app_quit(|cx| {
            if let Some(d) = cx.try_global::<Kept>().map(|k| k.0.clone()) {
                d.update(cx, |d, _| d.save_history());
            }
            async {}
        })
        .detach();
    });
}
