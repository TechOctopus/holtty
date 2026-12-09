//! Holtty desktop app: the dashboard as a native GPU-drawn window (GPUI), on macOS, Linux and Windows.
// A window app on Windows: started from Explorer, a release build opens no console beside it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod dots;
mod icons;
mod pages;
mod stats;
mod theme;
mod themes;
mod titlebar;
mod update;
mod widgets;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, AnyView, App, Application, Bounds, ClickEvent, Context, Entity, FocusHandle,
    IntoElement, KeyBinding, KeyDownEvent, Menu, MenuItem, MouseButton, OsAction, Render,
    ScrollHandle, Stateful, StyleRefinement, Subscription, SystemMenuType, Timer, TitlebarOptions,
    WeakEntity, Window, WindowBounds, WindowDecorations, WindowOptions, actions, canvas, div,
    point, prelude::*, px, size,
};
use holtty_core::matrix::Paint;
use holtty_core::ramp;
use holtty_core::view::{self, Cards};
use holtty_core::{History, Point, Sampler, Snapshot};

use crate::dots::{Fill, Graph, Series, Sparks};
use crate::pages::{Page, Pages, kit};
use crate::stats::Stats;
use crate::theme::{p, space, text};
use crate::themes::Themes;
use crate::update::{Status, Updater};
use crate::widgets::{CARD, caption, caption_hint, card, chips, kv, meter_row, reading, value};

actions!(
    holtty,
    [
        Quit,
        About,
        CheckForUpdates,
        Settings,
        // The rest are the macOS menu bar's: the app, the window, and the pages.
        Hide,
        HideOthers,
        ShowAll,
        CloseWindow,
        Minimize,
        Zoom,
        ToggleFullScreen,
        Paste,
        FindProcess,
        ShowProcesses,
        ShowMemory,
        ShowGpu,
        ShowTemperature,
        ShowDisk,
        ShowNetwork,
        OpenWebsite,
        ReportIssue,
    ]
);

/// Time between twinkle frames (8 a second; the slowest spark takes seconds to fade, so more frames would
/// only redraw the window more often). The readings themselves come once a second.
const FRAME: Duration = Duration::from_millis(125);
/// Poll interval while the window is unfocused or showing a static page (nothing to animate).
const IDLE_POLL: Duration = Duration::from_millis(250);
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
    /// The color themes, the chosen one and the appearance.
    pub themes: Themes,
    /// The Full Disk Access dialog: up by itself on a Mac's first start without access, later only when the
    /// Disk page asks.
    ask: pages::Ask,
    /// Whether a window shows the dashboard. On a Mac, closing the window keeps Holtty recording in the
    /// Dock; clicking the icon opens the window again on the same history.
    shown: bool,
    /// When the history was last saved.
    saved: Instant,
    /// The cards, drawn again only when the dashboard changes (a reading, a page, the window's size). In
    /// between, the frames that only twinkle the sparks reuse their layout and paint.
    cards: Entity<CardsView>,
    /// The title bar as a cached view (except on Windows), so twinkle frames do not rebuild its SVG buttons
    /// and tooltips.
    titlebar: Entity<TitlebarView>,
    /// Bumped when a modal closes so cards get fresh interactive state (works around GPUI's fast-click
    /// `.active()` state staying stuck when an occluding modal opens before the MouseUp paint).
    cards_epoch: usize,
    /// What twinkles the cards' sparks on every frame.
    sparkle: Entity<Sparkle>,
    sparks: Sparks,
    _cards_follow: Subscription,
}

/// The dashboard's cards as a view of their own, so they can be cached between readings.
struct CardsView {
    dashboard: WeakEntity<Dashboard>,
}

impl Render for CardsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cards = self.dashboard.update(cx, |d, cx| d.cards(window, cx)).ok();
        div().size_full().flex().flex_col().children(cards)
    }
}

/// The custom title bar as a cached view so 8 fps twinkle frames skip rebuilding its icons and controls.
struct TitlebarView {
    dashboard: WeakEntity<Dashboard>,
}

impl Render for TitlebarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = self
            .dashboard
            .update(cx, |d, cx| {
                titlebar::Bar {
                    press: d.press.clone(),
                    tools: d.bar_tools(cx),
                }
                .element(window)
            })
            .ok();
        div().w_full().children(bar)
    }
}

/// Paints the cards' sparks over them at the current time. Notifying it draws a frame that twinkles the
/// sparks while the cards themselves are reused. Under a page that does not move, nothing notifies it and the
/// sparks hold still, still visible through the page's scrim.
struct Sparkle {
    sparks: Sparks,
    started: Instant,
}

impl Render for Sparkle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (sparks, time) = (self.sparks.clone(), self.started.elapsed().as_secs_f32());
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| dots::paint_sparks(window, bounds, &sparks, time),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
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
                    let mut fresh = d.poll_pages()
                        | d.stats.poll()
                        | d.updater.poll()
                        | (d.shown && d.themes.poll());
                    fresh |= d.follow_access();
                    while let Ok(snap) = d.readings.try_recv() {
                        theme::set_vitals(snap.cpu.usage, snap.temperature.cpu);
                        d.history.push(Point::from(&snap));
                        d.pages.temps.record(&snap.temperature);
                        d.last = Some(snap);
                        fresh = true;
                    }
                    if d.saved.elapsed() >= SAVE_EVERY {
                        d.save_history();
                    }
                    // Reduced motion: nothing twinkles, blinks or pulses, so nothing needs drawing between readings.
                    let animating = d.active && !theme::still() && d.pages.animating();
                    if d.shown && fresh {
                        cx.notify();
                    } else if d.shown && animating {
                        // Only the sparks (or an animated page) move: draw without building the cards again.
                        d.sparkle.update(cx, |_, cx| cx.notify());
                    }
                    // Active and animating: 8 fps. Unfocused or static page: gentle 4 Hz poll.
                    // With the window closed only the readings go on: one look a second is enough.
                    if !d.shown {
                        SAMPLE
                    } else if animating {
                        FRAME
                    } else {
                        IDLE_POLL
                    }
                });
                match alive {
                    Ok(next) => wait = next,
                    Err(_) => break,
                }
            }
        })
        .detach();

        theme::check_motion();
        let mut history = History::default();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        history.restore(load_history(), now_ms);

        let started = Instant::now();
        let sparks = Sparks::default();
        let dashboard = cx.weak_entity();
        let cards = cx.new(|_| CardsView {
            dashboard: dashboard.clone(),
        });
        let titlebar = cx.new(|_| TitlebarView { dashboard });
        let sparkle = cx.new(|_| Sparkle {
            sparks: sparks.clone(),
            started,
        });
        // Whatever changes the dashboard may change its cards or title bar (updater pill, etc.).
        let follow = cx.observe_self(|d, cx| {
            d.cards.update(cx, |_, cx| cx.notify());
            d.titlebar.update(cx, |_, cx| cx.notify());
        });

        Dashboard {
            cards,
            titlebar,
            cards_epoch: 0,
            sparkle,
            sparks,
            _cards_follow: follow,
            history,
            shown: true,
            saved: Instant::now(),
            last: None,
            readings: rx,
            started,
            active: true,
            pages: Pages::default(),
            focus: cx.focus_handle(),
            cores: thread::available_parallelism().map_or(1, |n| n.get()) as f32,
            stats: Stats::new(),
            press: Rc::default(),
            scroll: ScrollHandle::new(),
            fit: Rc::default(),
            updater: Updater::new(),
            themes: Themes::load(),
            ask: if welcomed() {
                pages::Ask::No
            } else {
                pages::Ask::Open
            },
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

/// Marks that the Full Disk Access dialog was answered, or that access was on: it is not put up at start again.
fn welcome_file() -> Option<std::path::PathBuf> {
    if cfg!(target_os = "macos") {
        Some(std::env::home_dir()?.join("Library/Application Support/Holtty/welcomed"))
    } else {
        Some(pages::saved_dir()?.join("welcomed"))
    }
}

/// Whether Holtty has asked for Full Disk Access before (or had it).
fn welcomed() -> bool {
    welcome_file().is_none_or(|f| f.exists())
}

/// Do not put the Full Disk Access dialog up at start again.
pub fn mark_welcomed() {
    if welcomed() {
        return;
    }
    if let Some(f) = welcome_file() {
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(f, b"");
    }
}

impl Render for Dashboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = window.is_window_active();
        if active && !self.active {
            // Brought forward: a reduced-motion setting changed meanwhile is picked up now.
            theme::check_motion();
        }
        self.active = active;
        theme::follow(window.appearance());
        let building = Instant::now();
        self.stats.begin();
        let body = self.body(window, cx);
        let stats = self.stats.element((1000 / FRAME.as_millis()) as u32);
        let bar = titlebar::shown(window).then(|| {
            let view = AnyView::from(self.titlebar.clone());
            // Windows asks gpui what is under the pointer (drag, minimize, maximize, close) from the window
            // control areas of the last frame, and a cached view's frames carry its hitboxes but not those
            // areas: between full draws the bar's buttons answered "nothing" and took a second click. There
            // the bar is built on every frame.
            if cfg!(target_os = "windows") {
                return view;
            }
            view.cached(
                StyleRefinement::default()
                    .w_full()
                    .h(titlebar::HEIGHT)
                    .flex_shrink_0(),
            )
        });
        // Focus is kept under the title bar: a press where focus is taken counts as handled, and on Windows
        // a handled press on the bar never reaches the system, which moves the window and runs its buttons.
        let body = body.track_focus(&self.focus);
        let shell = theme::with_font(theme::tabular(div()));
        let shell = window_actions(shell, cx)
            .on_key_down(cx.listener(|d, ev: &KeyDownEvent, _, cx| {
                let k = &ev.keystroke;
                // The Full Disk Access dialog takes the keys while it is up: Esc for "Not now", Return to
                // open System Settings.
                if d.asking() {
                    match k.key.as_str() {
                        "escape" => d.dismiss_access(),
                        "enter" => d.open_access_settings(cx),
                        _ => return,
                    }
                    cx.notify();
                    return;
                }
                // F12 is for developers: the overlay is hidden until it is pressed.
                if k.key == "f12" {
                    d.stats.shown = !d.stats.shown;
                    cx.notify();
                    return;
                }
                let m = k.modifiers;
                // GPUI has no text field: the Processes filter takes a paste here.
                if d.pages.page == Some(Page::Processes)
                    && (m.control || m.platform)
                    && k.key == "v"
                {
                    if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                        d.type_filter(text.trim());
                        cx.notify();
                    }
                    return;
                }
                if d.on_key(&k.key, k.key_char.as_deref(), m) {
                    cx.notify();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::canvas_bg())
            .text_color(p().fg)
            .text_size(text::UI)
            .children(bar)
            .child(body.children(stats));
        self.stats.frame(building.elapsed());
        titlebar::frame(shell, window)
    }
}

impl Dashboard {
    /// What the title bar holds besides the window's controls: the update, once there is one to act on, the
    /// button to Settings, and the one to the About page, where updates are looked for and turned on or off.
    fn bar_tools(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut tools = Vec::new();
        if let Some(pill) = self.update_pill(cx) {
            tools.push(pill.into_any_element());
        }
        tools.push(
            kit::icon_button("settings", "settings", true)
                .tooltip(kit::tip(format!(
                    "Settings: theme and appearance ({},)",
                    kit::SHORTCUT
                )))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                    d.open(Page::Settings);
                    cx.notify();
                }))
                .into_any_element(),
        );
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
            Status::Available(v) => {
                kit::accent_button("update", Some("download"), format!("Update to {v}"))
                    .tooltip(kit::tip(format!("Download and install Holtty {v}")))
                    .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                        d.updater.install();
                        cx.notify();
                    }))
            }
            Status::Installing(_, k) => {
                kit::tool_button("update", None, format!("Updating… {:.0}%", k * 100.), false)
                    .cursor_default()
            }
            Status::Ready(v) => kit::accent_button("update", Some("refresh"), "Restart to update")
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

    /// Everything under the title bar: the cards, their sparks, and over them an open page.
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
        let time = self.started.elapsed().as_secs_f32();
        let overlay = self
            .last
            .as_ref()
            .and_then(|snap| self.page_overlay(snap, time, window.viewport_size(), cx));
        let backdrop = canvas(
            |_, _, _| {},
            |bounds, _, window, _| dots::paint_backdrop(window, bounds),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let scanlines = canvas(
            |_, _, _| {},
            |bounds, _, window, _| dots::paint_overlay(window, bounds),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let cards = AnyView::from(self.cards.clone())
            .cached(StyleRefinement::default().flex_1().min_h(px(0.)).w_full());
        frame
            .child(backdrop)
            .child(cards)
            .child(self.sparkle.clone())
            .child(scanlines)
            .children(overlay)
            .children(self.access_dialog(cx))
    }

    /// The cards, laid out for the window; [`CardsView`] draws them.
    fn cards(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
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
        // After layout, see whether the cards fit; if that changes how they should be shown,
        // draw again at once rather than at the next reading. Kept inside CardsView so it runs
        // only when the cards actually re-layout, not on every twinkle frame.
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
        let sparks = self.sparks.clone();
        let split_key = self
            .last
            .as_ref()
            .and_then(|s| s.disk.as_ref())
            .and_then(|d| self.pages.disk.summary_of(&d.mount))
            .map_or(0u64, |s| {
                s.total ^ (s.segments().len() as u64).rotate_left(17)
            });
        // Everything the graphs' dots are drawn from. A graph's cached sprite is reused while this key and its
        // size stay the same, so anything new that changes how dots look (a setting, a palette) must go in here,
        // or the graphs keep showing the old picture.
        let data_key = self.last.as_ref().map_or(1u64, |s| s.at_ms.wrapping_add(2))
            ^ (u64::from(theme::dark()) << 63)
            ^ theme::revision().rotate_left(29)
            ^ (u64::from(full) << 62)
            ^ split_key.rotate_left(7);
        // Painted before the graphs: reuses cached sprites on hover/scroll, or retires them on a new reading.
        let reset = {
            let sparks = sparks.clone();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| sparks.begin(window, data_key),
            )
            .absolute()
            .size_0()
        };
        let frame = div()
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .flex()
            .flex_col()
            .child(reset);
        let Some(snap) = &self.last else {
            return frame
                .child(scroll(skeleton(root, wide, &sparks)))
                .child(check);
        };
        let cards = view::cards(snap, &self.history);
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
                sparks.clone(),
            ),
        );
        let memory = memory_card(&cards, full, &sparks);
        let gpu = gpu_card(
            &cards,
            full,
            Graph::new(
                series(|p| p.gpu.map(f64::from), Paint::Rows(ramp::GPU), 100.0),
                None,
                sparks.clone(),
            ),
        );
        let temp = temp_card(
            &cards,
            full,
            Graph::new(
                series(|p| p.temp.map(f64::from), Paint::Rows(ramp::TEMP), 100.0),
                None,
                sparks.clone(),
            ),
        );
        let split = snap
            .disk
            .as_ref()
            .and_then(|d| self.pages.disk.summary_of(&d.mount))
            .map(|s| s.segments())
            .unwrap_or_default();
        let storage = storage_card(&cards, full, split, &sparks);
        let scale = cards.network.scale;
        let net_graph = Graph::new(
            series(|p| Some(p.rx), Paint::Rows(ramp::DOWN), scale),
            Some(series(|p| Some(p.tx), Paint::Rows(ramp::UP), scale)),
            sparks.clone(),
        );
        let network = network_card(&cards, full, net_graph);
        // CPU opens the processes, Memory what holds it, GPU and Network who uses them, Temperature every
        // sensor, Storage what fills the drive.
        let epoch = self.cards_epoch;
        let cpu = openable(cpu, "cpu-card", epoch, Page::Processes, cx);
        let memory = openable(memory, "memory-card", epoch, Page::Memory, cx);
        let gpu = openable(gpu, "gpu-card", epoch, Page::Gpu, cx);
        let temp = openable(temp, "temp-card", epoch, Page::Temperature, cx);
        let storage = openable(storage, "storage-card", epoch, Page::Disk, cx);
        let network = openable(network, "network-card", epoch, Page::Network, cx);

        let top = [
            cpu.into_any_element(),
            memory.into_any_element(),
            gpu.into_any_element(),
            temp.into_any_element(),
        ];
        frame
            .child(scroll(grid(root, wide, top, storage, network)))
            .child(check)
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
fn skeleton(root: gpui::Div, wide: bool, sparks: &Sparks) -> gpui::Div {
    let blank = |title: &str| {
        card(title, "").child(value("–", "")).child(
            Fill {
                percent: None,
                segments: Vec::new(),
                fallback: ramp::CPU,
                sparks: sparks.clone(),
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
    epoch: usize,
    page: Page,
    cx: &mut Context<Dashboard>,
) -> Stateful<gpui::Div> {
    let t = p();
    let (edge, pressed) = (t.fg.opacity(0.22), t.pressed);
    card.id((id, epoch))
        .group(CARD)
        .cursor_pointer()
        .hover(move |s| s.border_color(edge))
        .active(move |s| s.bg(pressed))
        // Resting on a card reads its page's processes ahead of the click (see `Dashboard::intent`).
        .on_hover(cx.listener(move |d, over: &bool, _, _| {
            d.intent(over.then_some(page));
        }))
        .on_click(cx.listener(move |d, _: &ClickEvent, window, cx| {
            d.open(page);
            window.focus(&d.focus);
            cx.notify();
        }))
}

/// The number key that opens a card's page, shown in the card's hint.
fn key(page: Page) -> usize {
    page.key().unwrap_or_default()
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
        .child(caption(
            "10 min",
            "Show processes",
            "now",
            key(Page::Processes),
        ))
        .when(full, |c| c.child(details))
}

fn memory_card(cards: &Cards, full: bool, sparks: &Sparks) -> gpui::Div {
    let m = &cards.memory;
    card("Memory", &m.meta)
        .child(reading(&m.value, &m.unit, full))
        .child(sized(
            Fill {
                percent: Some(m.percent),
                segments: m.segments.clone(),
                fallback: ramp::MEM,
                sparks: sparks.clone(),
            }
            .element(),
            full,
            false,
        ))
        .child(caption(
            "0%",
            "Show what uses memory",
            "100%",
            key(Page::Memory),
        ))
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
        .child(caption("10 min", "Show processes", "now", key(Page::Gpu)))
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
            key(Page::Temperature),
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
    sparks: &Sparks,
) -> gpui::Div {
    let s = &cards.storage;
    card("Storage", &s.meta)
        .child(reading(&s.value, &s.unit, full))
        .child(sized(
            Fill {
                percent: s.percent,
                segments: split,
                fallback: ramp::DISK,
                sparks: sparks.clone(),
            }
            .element(),
            full,
            false,
        ))
        .child(caption(
            "0%",
            "Show what fills the disk",
            "100%",
            key(Page::Disk),
        ))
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
                    .child(widgets::mark_raw(tint))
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
                    .child(dir("Download", theme::network_mark(false), &n.down))
                    .child(dir("Upload", theme::network_mark(true), &n.up)),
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
                        key(Page::Network),
                        "now",
                    )),
            ),
    )
}

/// What the window answers from the menu bar and its shortcuts: closing, minimizing and zooming it, pasting
/// into the Processes filter, and the cards' pages.
fn window_actions(shell: gpui::Div, cx: &mut Context<Dashboard>) -> gpui::Div {
    let page = |page: Page| {
        move |d: &mut Dashboard, cx: &mut Context<Dashboard>| {
            d.open(page);
            cx.notify();
        }
    };
    let (processes, memory, gpu, temperature, disk, network) = (
        page(Page::Processes),
        page(Page::Memory),
        page(Page::Gpu),
        page(Page::Temperature),
        page(Page::Disk),
        page(Page::Network),
    );
    shell
        .on_action(|_: &CloseWindow, window, _| window.remove_window())
        .on_action(|_: &Minimize, window, _| window.minimize_window())
        .on_action(|_: &Zoom, window, _| window.zoom_window())
        .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
        .on_action(cx.listener(|d, _: &Paste, _, cx| {
            if d.pages.page == Some(Page::Processes)
                && let Some(text) = cx.read_from_clipboard().and_then(|c| c.text())
            {
                d.type_filter(text.trim());
                cx.notify();
            }
        }))
        .on_action(cx.listener(move |d, _: &FindProcess, _, cx| processes(d, cx)))
        .on_action(cx.listener(move |d, _: &ShowProcesses, _, cx| processes(d, cx)))
        .on_action(cx.listener(move |d, _: &ShowMemory, _, cx| memory(d, cx)))
        .on_action(cx.listener(move |d, _: &ShowGpu, _, cx| gpu(d, cx)))
        .on_action(cx.listener(move |d, _: &ShowTemperature, _, cx| temperature(d, cx)))
        .on_action(cx.listener(move |d, _: &ShowDisk, _, cx| disk(d, cx)))
        .on_action(cx.listener(move |d, _: &ShowNetwork, _, cx| network(d, cx)))
}

/// Show `page` from the menu bar, opening the window first if it was closed (a Mac app lives on in the Dock).
fn show_page(cx: &mut App, page: Page, check_updates: bool) {
    if cx.windows().is_empty() {
        open_main(cx);
    }
    if let Some(d) = cx.try_global::<Kept>().map(|k| k.0.clone()) {
        d.update(cx, |d, cx| {
            if check_updates {
                d.updater.check();
            }
            d.open(page);
            cx.notify();
        });
    }
    cx.activate(true);
}

/// The app's actions, their shortcuts, and on a Mac the menu bar, laid out as Mac apps lay it out.
fn app_menus(cx: &mut App) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &About, cx| show_page(cx, Page::About, false));
    cx.on_action(|_: &CheckForUpdates, cx| show_page(cx, Page::About, true));
    cx.on_action(|_: &Settings, cx| show_page(cx, Page::Settings, false));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &OpenWebsite, cx| cx.open_url(update::REPO));
    cx.on_action(|_: &ReportIssue, cx| cx.open_url(&format!("{}/issues/new", update::REPO)));
    // ⌘, on a Mac, Ctrl+, elsewhere.
    cx.bind_keys([KeyBinding::new("secondary-,", Settings, None)]);
    if !cfg!(target_os = "macos") {
        return;
    }
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
        KeyBinding::new("cmd-v", Paste, None),
        KeyBinding::new("cmd-f", FindProcess, None),
        KeyBinding::new("cmd-1", ShowProcesses, None),
        KeyBinding::new("cmd-2", ShowMemory, None),
        KeyBinding::new("cmd-3", ShowGpu, None),
        KeyBinding::new("cmd-4", ShowTemperature, None),
        KeyBinding::new("cmd-5", ShowDisk, None),
        KeyBinding::new("cmd-6", ShowNetwork, None),
    ]);
    cx.set_menus(vec![
        Menu {
            name: "Holtty".into(),
            items: vec![
                MenuItem::action("About Holtty", About),
                MenuItem::action("Check for Updates…", CheckForUpdates),
                MenuItem::separator(),
                MenuItem::action("Settings…", Settings),
                MenuItem::separator(),
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action("Hide Holtty", Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action("Quit Holtty", Quit),
            ],
        },
        Menu {
            name: "File".into(),
            items: vec![MenuItem::action("Close Window", CloseWindow)],
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::separator(),
                MenuItem::action("Find Process…", FindProcess),
            ],
        },
        Menu {
            name: "View".into(),
            items: vec![
                MenuItem::action("Processes", ShowProcesses),
                MenuItem::action("Memory", ShowMemory),
                MenuItem::action("GPU", ShowGpu),
                MenuItem::action("Temperature", ShowTemperature),
                MenuItem::action("Disk", ShowDisk),
                MenuItem::action("Network", ShowNetwork),
            ],
        },
        // Named "Window", macOS fills it in with the open window and its own entries (Enter Full Screen,
        // Bring All to Front, tiling).
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
            ],
        },
        Menu {
            name: "Help".into(),
            items: vec![
                MenuItem::action("Holtty on GitHub", OpenWebsite),
                MenuItem::action("Report an Issue…", ReportIssue),
            ],
        },
    ]);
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
        app_menus(cx);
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
