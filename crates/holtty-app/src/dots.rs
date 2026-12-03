//! Dot-matrix graphs and fills, painted as GPU quads (round dots with a soft glow on the sparks).

use std::rc::Rc;

use gpui::{
    Bounds, Canvas, IntoElement, Pixels, Window, canvas, fill, point, prelude::*, px, size,
};
use holtty_core::history::WINDOW_MS;
use holtty_core::matrix::{self, Dot, Kind, Paint, Segment};
use holtty_core::ramp::Ramp;
use holtty_core::ramp::Rgb;
use holtty_core::{Point, bucket};

use crate::theme::{self as ui, p};
use crate::widgets::alpha;

/// Grid pitch in pixels.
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

    pub fn element(self) -> Canvas<()> {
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
    pub fn element(self) -> Canvas<()> {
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
            Kind::Empty | Kind::Idle => {
                circle(window, cx, cy, radius * 0.8, p().dot, a * p().dot_gain)
            }
            Kind::Spark { edge, .. } => {
                // A glow is a few faint rings, which reads as a soft blur.
                let glow = if edge { 0.7 } else { 0.5 } * a;
                let tone = spark(d.color);
                for (scale, ring) in [(3.2, 0.12), (2.3, 0.18), (1.6, 0.28)] {
                    circle(
                        window,
                        cx,
                        cy,
                        radius * scale,
                        tone,
                        ring * glow * glow_gain(),
                    );
                }
                circle(
                    window,
                    cx,
                    cy,
                    radius,
                    tone,
                    if edge { a } else { 0.85 * a },
                );
            }
            _ => circle(window, cx, cy, radius, d.color, a),
        }
    }
}

/// A spark's color: on dark mostly the foreground tinted by the dot's color, a glint; on light the dot's
/// own color, since a near-white glint would vanish into the canvas.
pub fn spark(c: Rgb) -> Rgb {
    if ui::dark() {
        holtty_core::ramp::spark(c)
    } else {
        c
    }
}

/// Glows read as light on dark; on light they only muddy, so they are kept faint.
fn glow_gain() -> f32 {
    if ui::dark() { 1.0 } else { 0.5 }
}

/// A segment of a [`Bar`]: an id to report under the pointer, its color and size.
#[derive(Clone)]
pub struct Piece {
    pub id: usize,
    pub color: holtty_core::ramp::Rgb,
    pub size: f64,
}

/// Where a bar was last painted, so the pointer can be matched to its segments.
pub type Probe = Rc<std::cell::Cell<Option<Bounds<Pixels>>>>;

/// The Disk and Memory pages' bar: the whole disk or RAM laid out left to right, each segment as wide as its
/// share and filled with dots in its color over a faint wash, the space nobody uses as faint dots. While one
/// segment is pointed at, it brightens and the others dim. `lead` makes the columns at the growing edge of a
/// scan burn white.
pub struct Bar {
    pub pieces: Vec<Piece>,
    pub total: f64,
    pub rows: usize,
    pub hover: Option<usize>,
    pub lead: bool,
    pub seed: i64,
    pub time: f32,
    pub probe: Probe,
}

impl Bar {
    /// Each segment's span in pixels across a bar `width` wide.
    pub fn spans(pieces: &[Piece], total: f64, width: f32) -> Vec<(usize, f32, f32)> {
        let mut x = 0.0;
        let mut out = Vec::new();
        for p in pieces {
            let w = (p.size.max(0.0) / total.max(1.0)) as f32 * width;
            if w >= 0.5 {
                out.push((p.id, x, x + w));
            }
            x += w;
        }
        out
    }

    /// The segment under a window position, if any.
    pub fn at(
        probe: &Probe,
        pieces: &[Piece],
        total: f64,
        position: gpui::Point<Pixels>,
    ) -> Option<usize> {
        let b = probe.get()?;
        if !b.contains(&position) {
            return None;
        }
        let x = f32::from(position.x - b.origin.x);
        Self::spans(pieces, total, f32::from(b.size.width))
            .into_iter()
            .find(|(_, x0, x1)| x >= *x0 && x < *x1)
            .map(|(id, ..)| id)
    }

    pub fn element(self) -> impl IntoElement {
        let Bar {
            pieces,
            total,
            rows,
            hover,
            lead,
            seed,
            time,
            probe,
        } = self;
        let height = rows as f32 * CELL + if rows > 3 { 9. } else { 7. };
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                probe.set(Some(bounds));
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let cell = if w < 500. { 7. } else { CELL };
                let spans = Self::spans(&pieces, total, w);
                let filled = spans.last().map_or(0.0, |s| s.2);
                let top = ((h - rows as f32 * cell) / 2.0).round();
                let radius = (cell * 0.24).max(1.0);
                let origin = bounds.origin;
                let level = |id: usize| match hover {
                    None => 1.0,
                    Some(h) if h == id => 1.15,
                    Some(_) => 0.4,
                };
                let tone = |id: usize| {
                    pieces
                        .iter()
                        .find(|p| p.id == id)
                        .map_or(p().dot, |p| p.color)
                };
                // A faint wash behind each segment's dots.
                for &(id, x0, x1) in &spans {
                    let b = Bounds::new(
                        point(origin.x + px(x0), origin.y + px(top)),
                        size(px((x1 - x0).max(1.0)), px(rows as f32 * cell)),
                    );
                    window.paint_quad(
                        fill(b, alpha(tone(id), 0.08 * level(id)))
                            .corner_radii(px((cell * 0.45).min((x1 - x0) / 2.0))),
                    );
                }
                let dot = |window: &mut Window, cx: f32, cy: f32, r: f32, c, a: f32| {
                    if a <= 0.004 {
                        return;
                    }
                    let b = Bounds::new(
                        point(origin.x + px(cx - r), origin.y + px(cy - r)),
                        size(px(2. * r), px(2. * r)),
                    );
                    window.paint_quad(fill(b, alpha(c, a.min(1.0))).corner_radii(px(r)));
                };
                let cols = (w / cell).floor() as usize;
                let offset = (w - cols as f32 * cell) / 2.0;
                let inset = cell * 0.3;
                let mut index = 0;
                for col in 0..cols {
                    let cx = offset + col as f32 * cell + cell / 2.0;
                    while index < spans.len() && cx >= spans[index].2 {
                        index += 1;
                    }
                    let seg = spans.get(index);
                    let within = seg.is_some_and(|s| cx >= s.1 + inset && cx <= s.2 - inset);
                    let edge = if lead && cx <= filled {
                        (1.0 - (filled - cx) / (cell * 3.0)).max(0.0)
                    } else {
                        0.0
                    };
                    for row in 0..rows {
                        let cy = top + row as f32 * cell + cell / 2.0;
                        let Some(&(id, x0, x1)) = seg.filter(|_| within) else {
                            if seg.is_none_or(|s| cx > s.2 || cx < s.1) {
                                dot(window, cx, cy, radius * 0.8, p().dot, 0.07 * p().dot_gain);
                            }
                            continue;
                        };
                        let _ = (x0, x1);
                        let l = level(id);
                        let kind = matrix::hash(col as i64 + seed, row as i64);
                        let phase = matrix::hash(row as i64 + 101, col as i64 + 17);
                        let tw = 0.72 + 0.28 * (time * (0.8 + phase * 2.6) + phase * 40.0).sin();
                        let c = tone(id);
                        let spark = spark(c);
                        if edge > 0.0 && kind < 0.35 + edge * 0.65 {
                            dot(window, cx, cy, radius, spark, 0.6 + edge * 0.4);
                        } else if kind < 0.5 {
                            dot(window, cx, cy, radius, c, 0.45 * tw * l);
                        } else if kind < 0.86 {
                            dot(window, cx, cy, radius, c, 0.95 * tw * l);
                        } else {
                            for (scale, ring) in [(3.2, 0.12), (2.3, 0.18), (1.6, 0.28)] {
                                dot(
                                    window,
                                    cx,
                                    cy,
                                    radius * scale,
                                    spark,
                                    ring * 0.4 * tw * l * glow_gain(),
                                );
                            }
                            dot(window, cx, cy, radius, spark, 0.95 * tw * l.min(1.0));
                        }
                    }
                }
            },
        )
        .w_full()
        .h(px(height))
    }
}
