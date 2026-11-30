//! gtop desktop app: the dashboard as a native GPU-drawn window (GPUI), on macOS, Linux and Windows.

mod dots;
mod icons;
mod pages;
mod stats;
mod titlebar;
mod widgets;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{
    App, Application, Bounds, ClickEvent, Context, FocusHandle, IntoElement, KeyDownEvent, Render,
    Stateful, Timer, TitlebarOptions, Window, WindowBounds, WindowDecorations, WindowOptions, div,
    point, prelude::*, px, size,
};
use gtop_core::matrix::Paint;
use gtop_core::ramp::{self, Rgb, theme};
use gtop_core::view::{self, Cards};
use gtop_core::{History, Point, Sampler, Snapshot};

use crate::dots::{Fill, Graph, Series};
use crate::pages::{Page, Pages};
use crate::stats::Stats;
use crate::widgets::{alpha, caption, card, chips, color, kv, meter_row, value};

/// Frames per second for the twinkle; the readings themselves come once a second.
const FRAME: Duration = Duration::from_millis(83);
const SAMPLE: Duration = Duration::from_secs(1);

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
    /// The overlay with what gtop itself costs.
    stats: Stats,
    /// Whether a press on the title bar may still turn into moving the window (Linux).
    press: Rc<Cell<bool>>,
}

impl Dashboard {
    fn new(cx: &mut Context<Self>) -> Self {
        let (tx, rx) = mpsc::channel();
        // The sampler holds GPU driver handles that stay on the thread that opened them.
        thread::Builder::new()
            .name("gtop-sampler".into())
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
            loop {
                Timer::after(FRAME).await;
                let alive = this.update(cx, |d, cx| {
                    let mut fresh = d.poll_pages() | d.stats.poll();
                    while let Ok(snap) = d.readings.try_recv() {
                        d.history.push(Point::from(&snap));
                        d.last = Some(snap);
                        fresh = true;
                    }
                    if fresh || d.active {
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();

        Dashboard {
            history: History::default(),
            last: None,
            readings: rx,
            started: Instant::now(),
            active: true,
            pages: Pages::default(),
            focus: cx.focus_handle(),
            cores: thread::available_parallelism().map_or(1, |n| n.get()) as f32,
            stats: Stats::new(),
            press: Rc::default(),
        }
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.active = window.is_window_active();
        let building = Instant::now();
        self.stats.begin();
        let body = self.body(window, cx);
        let stats = self.stats.element((1000 / FRAME.as_millis()) as u32);
        let bar = titlebar::shown(window).then(|| {
            let host = self.last.as_ref().and_then(|s| s.host.name.as_deref());
            titlebar::Bar {
                host,
                press: self.press.clone(),
                page: self.pages.page.map(Page::title),
                stats: self.stats.shown,
            }
            .element(
                window,
                cx.listener(|d, _: &ClickEvent, _, cx| {
                    d.stats.shown = !d.stats.shown;
                    cx.notify();
                }),
            )
        });
        let shell = div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|d, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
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
            .bg(color(theme::BG))
            .text_color(color(theme::FG))
            .text_size(px(13.))
            .children(bar)
            .child(body.children(stats));
        self.stats.frame(building.elapsed());
        titlebar::frame(shell, window)
    }
}

impl Dashboard {
    /// Everything under the title bar: the cards, and over them an open page.
    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let root = div()
            .relative()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.));
        let Some(snap) = &self.last else {
            return root.child(
                div()
                    .text_color(color(theme::MUTED))
                    .child("Reading the system…"),
            );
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
            Graph::new(
                series(|p| Some(p.cpu as f64), Paint::Rows(ramp::CPU), 100.0),
                None,
                time,
            ),
        );
        let memory = memory_card(&cards, time);
        let gpu = gpu_card(
            &cards,
            Graph::new(
                series(|p| p.gpu.map(f64::from), Paint::Rows(ramp::GPU), 100.0),
                None,
                time,
            ),
        );
        let temp = temp_card(
            &cards,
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
        let storage = storage_card(&cards, split, time);
        let scale = cards.network.scale;
        let net_graph = Graph::new(
            series(|p| Some(p.rx), Paint::Rows(ramp::DOWN), scale),
            Some(series(|p| Some(p.tx), Paint::Rows(ramp::UP), scale)),
            time,
        );
        let network = network_card(&cards, net_graph);
        // CPU opens the processes, Memory what holds it, Storage what fills the drive.
        let cpu = openable(cpu, "cpu-card", Page::Processes, cx);
        let memory = openable(memory, "memory-card", Page::Memory, cx);
        let storage = openable(storage, "storage-card", Page::Disk, cx);
        let overlay = self.page_overlay(snap, time, window.viewport_size(), cx);

        // Wide: CPU, Memory, GPU, Temperature over Storage and a three-wide Network. Narrower: two columns.
        let wide = window.viewport_size().width >= px(1180.);
        let row = || div().flex().gap(px(12.)).flex_1().min_h(px(0.));
        let root = if wide {
            root.child(
                row()
                    .flex_grow()
                    .child(cpu)
                    .child(memory)
                    .child(gpu)
                    .child(temp),
            )
            .child(row().child(storage.flex_1()).child(network.flex_3()))
        } else {
            root.child(row().child(cpu).child(memory))
                .child(row().child(gpu).child(temp))
                .child(row().child(storage.flex_1()).child(network.flex_1()))
        };
        root.children(overlay)
    }
}

/// A card that opens a page when clicked.
fn openable(
    card: gpui::Div,
    id: &'static str,
    page: Page,
    cx: &mut Context<Dashboard>,
) -> Stateful<gpui::Div> {
    card.id(id)
        .cursor_pointer()
        .hover(|s| s.border_color(alpha(Rgb::hex(0xffffff), 0.22)))
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| {
            d.open(page);
            window.focus(&d.focus);
            cx.notify();
        }))
}

trait Flex3: Styled + Sized {
    fn flex_3(mut self) -> Self {
        let s = self.style();
        s.flex_grow = Some(3.);
        s.flex_shrink = Some(1.);
        s.flex_basis = Some(px(0.).into());
        self
    }
}
impl<T: Styled> Flex3 for T {}

fn cpu_card(cards: &Cards, graph: Graph) -> gpui::Div {
    let c = &cards.cpu;
    let cores = div()
        .grid()
        .grid_cols(2)
        .gap_x(px(16.))
        .gap_y(px(4.))
        .children(c.cores.iter().map(widgets::core_row));
    let mut details = div().flex().flex_col().gap(px(10.)).child(cores);
    if let Some(load) = &c.load {
        details = details.child(
            div()
                .pt(px(10.))
                .border_t_1()
                .border_color(color(theme::BORDER))
                .child(kv("Load average", load)),
        );
    }
    card("CPU", &c.meta)
        .child(value(&c.value, "%"))
        .child(graph.element())
        .child(caption("10 min", "Click for processes", "now"))
        .child(details)
}

fn memory_card(cards: &Cards, time: f32) -> gpui::Div {
    let m = &cards.memory;
    card("Memory", &m.meta)
        .child(value(&m.value, &m.unit))
        .child(
            Fill {
                percent: Some(m.percent),
                segments: m.segments.clone(),
                fallback: ramp::MEM,
                time,
            }
            .element(),
        )
        .child(caption("0%", "Click for apps", "100%"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .children(m.meters.iter().map(meter_row)),
        )
}

fn gpu_card(cards: &Cards, graph: Graph) -> gpui::Div {
    let g = &cards.gpu;
    let mut rows = div().flex().flex_col().gap(px(6.));
    if let Some(v) = &g.vram {
        rows = rows.child(meter_row(v));
    }
    card("GPU", &g.meta)
        .child(value(&g.value, "%"))
        .child(graph.element())
        .child(caption("10 min", "", "now"))
        .child(rows.children(g.rows.iter().map(|(k, v)| kv(k, v))))
}

fn temp_card(cards: &Cards, graph: Graph) -> gpui::Div {
    let t = &cards.temperature;
    let mut c = card("Temperature", &t.meta)
        .child(value(&t.value, "°C"))
        .child(graph.element())
        .child(caption("10 min · 0–100 °C", "", "now"));
    if !t.chips.is_empty() {
        c = c.child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(color(theme::MUTED))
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
                .gap(px(6.))
                .children(t.rows.iter().map(|(k, v)| kv(k, v))),
        );
    }
    c
}

/// The Storage card; with a scan of the disk, its fill is split by what fills the disk.
fn storage_card(cards: &Cards, split: Vec<gtop_core::matrix::Segment>, time: f32) -> gpui::Div {
    let s = &cards.storage;
    card("Storage", &s.meta)
        .child(value(&s.value, &s.unit))
        .child(
            Fill {
                percent: s.percent,
                segments: split,
                fallback: ramp::DISK,
                time,
            }
            .element(),
        )
        .child(caption("0%", "Click for folders", "100%"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(meter_row(&s.used))
                .children(s.rows.iter().map(|(k, v)| kv(k, v))),
        )
}

fn network_card(cards: &Cards, graph: Graph) -> gpui::Div {
    let n = &cards.network;
    let dir = |name: &str, tint, d: &view::Direction| {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .min_w(px(0.))
            .child(
                div()
                    .text_color(color(tint))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(name.to_string()),
            )
            .child(div().my(px(4.)).child(value(&d.value, &d.unit)))
            .child(kv("Peak", &d.peak))
            .child(kv("Since boot", &d.total))
    };
    card("Network", &n.meta).child(
        div()
            .flex()
            .flex_1()
            .min_h(px(0.))
            .gap(px(24.))
            // Upload under Download, so the graph keeps most of the card's width.
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .w(px(240.))
                    .flex_shrink_0()
                    .child(dir("▼ Download", theme::DOWN, &n.down))
                    .child(dir("▲ Upload", theme::UP, &n.up)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(graph.element())
                    .child(caption("10 min", &n.scale_label, "now")),
            ),
    )
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    Application::new()
        .with_assets(icons::Assets)
        .run(|cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    // Our own bar replaces the system's: macOS keeps only its traffic lights, Windows
                    // nothing, and Linux draws the whole frame where the compositor allows it.
                    titlebar: Some(TitlebarOptions {
                        title: Some("gtop".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(13.), px(12.))),
                    }),
                    window_decorations: Some(WindowDecorations::Client),
                    window_min_size: Some(size(px(760.), px(640.))),
                    app_id: Some("gtop".into()),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        let d = Dashboard::new(cx);
                        window.focus(&d.focus);
                        d
                    })
                },
            )
            .expect("open window");
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.activate(true);
        });
}
