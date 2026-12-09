//! A small overlay in the corner of the window with what Holtty itself costs: frames drawn per second, how
//! long building a frame takes, and the app's own CPU, memory and threads. F12 shows or hides it.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    Bounds, Div, FontWeight, Pixels, Window, canvas, div, fill, point, prelude::*, px, size,
};
use holtty_core::format::bytes;
use holtty_core::procs::{Own, OwnUsage};
use holtty_core::ramp;

use crate::theme::{self, p, space, text};

/// Seconds of frame rate kept for the little graph.
const SECONDS: usize = 30;

pub struct Stats {
    pub shown: bool,
    /// When each frame of the last second was built.
    frames: VecDeque<Instant>,
    /// How long building a frame takes, smoothed, in milliseconds.
    build_ms: f32,
    /// When the frame being drawn started, and how long frames take up to the end of painting (smoothed, ms):
    /// building, layout and painting, everything but the GPU's own work.
    begun: Rc<Cell<Option<Instant>>>,
    total_ms: Rc<Cell<f32>>,
    own: Option<OwnUsage>,
    last: Option<Own>,
    read_at: Instant,
    /// Frames per second, one per second, oldest first.
    history: VecDeque<u32>,
}

impl Stats {
    pub fn new() -> Self {
        Stats {
            shown: false,
            frames: VecDeque::new(),
            build_ms: 0.0,
            begun: Rc::default(),
            total_ms: Rc::default(),
            own: OwnUsage::new(),
            last: None,
            read_at: Instant::now(),
            history: VecDeque::new(),
        }
    }

    /// A frame starts being built.
    pub fn begin(&self) {
        self.begun.set(Some(Instant::now()));
    }

    /// A frame was built, taking `took`.
    pub fn frame(&mut self, took: Duration) {
        let now = Instant::now();
        self.frames.push_back(now);
        while self
            .frames
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(1))
        {
            self.frames.pop_front();
        }
        let ms = took.as_secs_f32() * 1000.0;
        self.build_ms = if self.build_ms == 0.0 {
            ms
        } else {
            self.build_ms * 0.9 + ms * 0.1
        };
    }

    /// Frames drawn in the last second.
    fn fps(&self) -> u32 {
        let now = Instant::now();
        self.frames
            .iter()
            .filter(|t| now.duration_since(**t) <= Duration::from_secs(1))
            .count() as u32
    }

    /// Read the app's own usage once a second. True when there is something new to show.
    pub fn poll(&mut self) -> bool {
        if !self.shown || self.read_at.elapsed() < Duration::from_secs(1) {
            return false;
        }
        self.read_at = Instant::now();
        self.last = self.own.as_mut().and_then(OwnUsage::read);
        self.history.push_back(self.fps());
        if self.history.len() > SECONDS {
            self.history.pop_front();
        }
        true
    }

    /// The overlay, `target` being the frame rate the app aims for.
    pub fn element(&self, target: u32) -> Option<Div> {
        if !self.shown {
            return None;
        }
        let fps = self.fps();
        let tone = theme::ramp_color(
            ramp::CPU,
            100.0 - 100.0 * (fps as f32 / target as f32).min(1.0),
        );
        let row = |label: &str, value: String| {
            div()
                .flex()
                .justify_between()
                .gap(px(12.))
                .child(div().text_color(p().muted).child(label.to_string()))
                .child(div().child(value))
        };
        let own = self.last;
        let mut panel = div()
            .absolute()
            .bottom(space::M)
            .right(space::M)
            .w(px(220.))
            .p(space::M)
            .flex()
            .flex_col()
            .gap(space::XS)
            .rounded(theme::control_radius() + px(2.))
            .border_1()
            .border_color(p().control)
            .bg(p().raised.opacity(0.92))
            .text_size(text::MICRO)
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(div().font_weight(FontWeight::MEDIUM).child("holtty-app"))
                    .child(div().text_color(p().faint).child("F12 hides")),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .text_color(crate::widgets::color_raw(tone))
                            .child(fps.to_string()),
                    )
                    .child(
                        div()
                            .text_color(p().muted)
                            .child(format!("fps of {target}")),
                    ),
            )
            .child(history(&self.history, target))
            .child(row(
                "Frame",
                format!(
                    "build {:.1} ms · all {:.1} ms",
                    self.build_ms,
                    self.total_ms.get()
                ),
            ));
        panel = match own {
            Some(o) => panel
                .child(row(
                    "CPU",
                    format!("{:.1}% of a core · {:.1}% of all", o.cpu, o.machine),
                ))
                .child(row("Memory", bytes(o.memory as f64)))
                .when(o.threads > 0, |el| {
                    el.child(row("Threads", o.threads.to_string()))
                }),
            None => panel.child(row("CPU", "measuring…".into())),
        };
        // Painted last, so the time since the frame began covers building, layout and painting.
        let (begun, total) = (self.begun.clone(), self.total_ms.clone());
        let timer = canvas(
            |_, _, _| {},
            move |_, _, _, _| {
                if let Some(t) = begun.get() {
                    let ms = t.elapsed().as_secs_f32() * 1000.0;
                    let old = total.get();
                    total.set(if old == 0.0 { ms } else { old * 0.9 + ms * 0.1 });
                }
            },
        )
        .size_0();
        Some(panel.child(timer))
    }
}

/// The frame rate of the last 30 seconds as columns of dots, newest on the right.
fn history(values: &VecDeque<u32>, target: u32) -> impl IntoElement {
    const ROWS: usize = 4;
    let values: Vec<u32> = values.iter().copied().collect();
    let (unlit, gain) = (p().dot, p().dot_gain);
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
            // One draw order for all of it: see `dots::paint`.
            window.paint_layer(bounds, |window| {
                let pitch = f32::from(bounds.size.width) / SECONDS as f32;
                let r = (pitch * 0.24).clamp(1.0, 2.0);
                let skip = SECONDS - values.len();
                for col in 0..SECONDS {
                    let v = col.checked_sub(skip).map(|i| values[i]);
                    let lit = v.map_or(0, |v| {
                        ((v as f32 / target as f32).min(1.0) * ROWS as f32).ceil() as usize
                    });
                    for row in 0..ROWS {
                        let (c, a) = if row < lit {
                            (theme::ramp_color(ramp::DOWN, row as f32 / ROWS as f32), 0.9)
                        } else {
                            (unlit, 0.08 * gain)
                        };
                        let cx = col as f32 * pitch + pitch / 2.0;
                        let cy = f32::from(bounds.size.height) - (row as f32 + 0.5) * pitch;
                        let o = point(bounds.origin.x + px(cx - r), bounds.origin.y + px(cy - r));
                        window.paint_quad(
                            fill(
                                Bounds::new(o, size(px(2. * r), px(2. * r))),
                                theme::rgb_to_hsla(c, a.min(1.0)),
                            )
                            .corner_radii(px(r)),
                        );
                    }
                }
            });
        },
    )
    .w_full()
    .h(px(ROWS as f32 * 200.0 / SECONDS as f32))
}
