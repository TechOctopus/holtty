//! Dot-matrix graphs and fills, painted as GPU quads (round dots with a soft glow on the sparks).

use std::rc::Rc;

use gpui::{Bounds, IntoElement, Pixels, Window, canvas, fill, point, prelude::*, px, size};
use gtop_core::history::WINDOW_MS;
use gtop_core::matrix::{self, Dot, Kind, Paint, Segment};
use gtop_core::ramp::Ramp;
use gtop_core::{Point, bucket};

use crate::widgets::alpha;

/// Grid pitch in pixels, as on the web dashboard.
const CELL: f32 = 9.0;

/// One time series for a graph.
#[derive(Clone)]
pub struct Series {
    pub points: Rc<[Point]>,
    pub now: u64,
    pub pick: fn(&Point) -> Option<f64>,
    pub paint: Paint,
    /// Value at the top of the graph.
    pub max: f64,
}

/// A time graph; with a `below` series it is mirrored, the first growing up from the middle and the second down.
pub struct Graph {
    above: Series,
    below: Option<Series>,
    time: f32,
}

impl Graph {
    pub fn new(above: Series, below: Option<Series>, time: f32) -> Self {
        Graph { above, below, time }
    }

    pub fn element(self) -> impl IntoElement {
        let Graph { above, below, time } = self;
        let mirrored = below.is_some();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let cols = (w / CELL).floor().max(1.0) as usize;
                let x0 = (w - cols as f32 * CELL) / 2.0;
                let span = WINDOW_MS as f64 / cols as f64;
                let columns =
                    |s: &Series| bucket(s.points.iter(), s.now, WINDOW_MS, cols, s.pick, mirrored);
                let first = ((above.now.saturating_sub(WINDOW_MS)) as f64 / span).round() as i64;
                if let Some(below) = &below {
                    let half = h / 2.0;
                    let rows = (half / CELL).floor().max(1.0) as usize;
                    let up =
                        matrix::graph(&columns(&above), rows, above.max, above.paint, first, 0);
                    let down =
                        matrix::graph(&columns(below), rows, below.max, below.paint, first, 1);
                    paint(window, bounds, &up, x0, half, -1.0, time);
                    paint(window, bounds, &down, x0, half, 1.0, time);
                } else {
                    let rows = (h / CELL).floor().max(1.0) as usize;
                    let dots =
                        matrix::graph(&columns(&above), rows, above.max, above.paint, first, 0);
                    paint(window, bounds, &dots, x0, h, -1.0, time);
                }
            },
        )
        .w_full()
        .flex_1()
        .min_h(px(if mirrored { 110. } else { 72. }))
    }
}

/// A share of the memory or disk as a block of dots.
pub struct Fill {
    pub percent: Option<f64>,
    pub segments: Vec<Segment>,
    pub fallback: Ramp,
    pub time: f32,
}

impl Fill {
    pub fn element(self) -> impl IntoElement {
        let Fill {
            percent,
            segments,
            fallback,
            time,
        } = self;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let cols = (w / CELL).floor().max(1.0) as usize;
                let rows = (h / CELL).floor().max(1.0) as usize;
                let x0 = (w - cols as f32 * CELL) / 2.0;
                let y0 = h - (h - rows as f32 * CELL) / 2.0;
                let dots = matrix::fill(
                    cols,
                    rows,
                    percent.unwrap_or(0.0) / 100.0,
                    &segments,
                    fallback,
                );
                paint(window, bounds, &dots, x0, y0, -1.0, time);
            },
        )
        .w_full()
        .flex_1()
        .min_h(px(72.))
    }
}

/// Paint dots whose rows count away from `baseline` (pixels from the top) in direction `dir` (-1 up, 1 down).
fn paint(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    dots: &[Dot],
    x0: f32,
    baseline: f32,
    dir: f32,
    time: f32,
) {
    let radius = ((CELL * 0.24 * 2.0).round() / 2.0).max(1.0);
    let origin = bounds.origin;
    let circle = |window: &mut Window, cx: f32, cy: f32, r: f32, c, a: f32| {
        if a <= 0.004 {
            return;
        }
        let b = Bounds::new(
            point(origin.x + px(cx - r), origin.y + px(cy - r)),
            size(px(2. * r), px(2. * r)),
        );
        window.paint_quad(fill(b, alpha(c, a.min(1.0))).corner_radii(px(r)));
    };
    for d in dots {
        let cx = x0 + d.col as f32 * CELL + CELL / 2.0;
        let cy = baseline + dir * (d.row as f32 * CELL + CELL / 2.0);
        let a = d.alpha(time, false);
        match d.kind {
            Kind::Empty | Kind::Idle => circle(window, cx, cy, radius * 0.8, d.tone(), a),
            Kind::Spark { edge, .. } => {
                // A glow is a few faint rings, which reads as a soft blur.
                let glow = if edge { 0.7 } else { 0.5 } * a;
                for (scale, ring) in [(3.2, 0.12), (2.3, 0.18), (1.6, 0.28)] {
                    circle(window, cx, cy, radius * scale, d.tone(), ring * glow);
                }
                circle(
                    window,
                    cx,
                    cy,
                    radius,
                    d.tone(),
                    if edge { a } else { 0.85 * a },
                );
            }
            _ => circle(window, cx, cy, radius, d.tone(), a),
        }
    }
}
