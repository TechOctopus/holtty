//! Dot-matrix graphs, fills, and cached theme textures: static dots rasterized once per reading into cached
//! GPU sprites (`RenderImage`), with twinkling sparks painted over them as lightweight GPU quads.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    Bounds, Canvas, ContentMask, Corners, IntoElement, Pixels, RenderImage, Window, canvas, fill,
    point, prelude::*, px, size,
};
use holtty_core::history::WINDOW_MS;
use holtty_core::matrix::{self, Dot, Kind, Paint, Segment};
use holtty_core::ramp::{Ramp, Rgb};
use holtty_core::{Point, bucket};
use image::{Frame, ImageBuffer, Rgba};
use smallvec::SmallVec;

use crate::theme::{self as ui, DotShape, Texture, p};

/// Grid pitch in pixels.
const CELL: f32 = 9.0;
/// Maximum sprite tile edge in physical pixels, matching GPUI's default 1024 px atlas page.
const MAX_TILE: u32 = 1024;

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
    sparks: Sparks,
}

impl Graph {
    pub fn new(above: Series, below: Option<Series>, sparks: Sparks) -> Self {
        Graph {
            above,
            below,
            sparks,
        }
    }

    pub fn element(self) -> Canvas<()> {
        let Graph {
            above,
            below,
            sparks,
        } = self;
        let mirrored = below.is_some();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                if sparks.try_reuse(window, bounds) {
                    return;
                }
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let cols = (w / CELL).floor().max(1.0) as usize;
                let x0 = (w - cols as f32 * CELL) / 2.0;
                let span = WINDOW_MS as f64 / cols as f64;
                let columns =
                    |s: &Series| bucket(s.points.iter(), s.now, WINDOW_MS, cols, s.pick, mirrored);
                let first = ((above.now.saturating_sub(WINDOW_MS)) as f64 / span).round() as i64;
                let resolve_paint = |paint: Paint| -> (Paint, bool) {
                    let Paint::Rows(stops) = paint;
                    let (resolved, custom) = ui::resolve_ramp(stops);
                    (Paint::Rows(resolved), custom)
                };
                if let Some(below) = &below {
                    let half = h / 2.0;
                    let rows = (half / CELL).floor().max(1.0) as usize;
                    let (up_paint, up_custom) = resolve_paint(above.paint);
                    let (dn_paint, dn_custom) = resolve_paint(below.paint);
                    let up = matrix::graph(&columns(&above), rows, above.max, up_paint, first, 0);
                    let down = matrix::graph(&columns(below), rows, below.max, dn_paint, first, 1);
                    paint_layers(
                        window,
                        bounds,
                        &[
                            (&up, x0, half, -1.0, up_custom),
                            (&down, x0, half, 1.0, dn_custom),
                        ],
                        &sparks,
                    );
                } else {
                    let rows = (h / CELL).floor().max(1.0) as usize;
                    let (paint, custom) = resolve_paint(above.paint);
                    let dots = matrix::graph(&columns(&above), rows, above.max, paint, first, 0);
                    paint_layers(window, bounds, &[(&dots, x0, h, -1.0, custom)], &sparks);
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
    pub sparks: Sparks,
}

impl Fill {
    pub fn element(self) -> Canvas<()> {
        let Fill {
            percent,
            segments,
            fallback,
            sparks,
        } = self;
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                if sparks.try_reuse(window, bounds) {
                    return;
                }
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let cols = (w / CELL).floor().max(1.0) as usize;
                let rows = (h / CELL).floor().max(1.0) as usize;
                let x0 = (w - cols as f32 * CELL) / 2.0;
                let y0 = h - (h - rows as f32 * CELL) / 2.0;
                let has_segments = !segments.is_empty();
                let themed_segments: Vec<Segment> = segments
                    .iter()
                    .map(|s| Segment {
                        color: ui::data(s.color),
                        ..s.clone()
                    })
                    .collect();
                let (fb_ramp, fb_custom) = ui::resolve_ramp(fallback);
                let dots = matrix::fill(
                    cols,
                    rows,
                    percent.unwrap_or(0.0) / 100.0,
                    &themed_segments,
                    fb_ramp,
                );
                let already_themed = has_segments || fb_custom;
                paint_layers(
                    window,
                    bounds,
                    &[(&dots, x0, y0, -1.0, already_themed)],
                    &sparks,
                );
            },
        )
        .w_full()
        .flex_1()
        .min_h(px(72.))
    }
}

/// A spark a graph painted: where it is and how it twinkles. The cards are drawn again only when a reading
/// arrives, while the sparks twinkle on every frame; see [`paint_sparks`].
#[derive(Clone)]
struct Spark {
    x: Pixels,
    y: Pixels,
    radius: f32,
    color: Rgb,
    phase: f32,
    edge: bool,
    /// The clip the graph was painted under (the cards' scroll area).
    mask: ContentMask<Pixels>,
}

/// A spark relative to its graph's origin, cached alongside the graph's sprite so hover/scroll repaints
/// reuse the sprite without recomputing or re-uploading it.
#[derive(Clone, Copy)]
struct RelSpark {
    cx: f32,
    cy: f32,
    radius: f32,
    color: Rgb,
    phase: f32,
    edge: bool,
}

struct CachedGraph {
    pw: u32,
    ph: u32,
    scale_bits: u32,
    /// `(tx, ty, tw, th, image)` in physical pixels; a single entry when `pw <= MAX_TILE && ph <= MAX_TILE`.
    tiles: Vec<(u32, u32, u32, u32, Arc<RenderImage>)>,
    rel_sparks: Vec<RelSpark>,
}

#[derive(Default)]
struct SparksInner {
    sparks: Vec<Spark>,
    /// Key of the dashboard data currently rasterized into `slots`; unchanged across hover/scroll repaints.
    data_key: u64,
    /// Next graph slot index during a `CardsView` paint pass.
    cursor: usize,
    /// Cached sprites per graph for the current `data_key`.
    slots: Vec<CachedGraph>,
    /// Sprites from the previous `data_key`, dropped on the next frame once that frame's GPU work is done.
    retire: Vec<Arc<RenderImage>>,
    /// False during the frame that retired `retire`, flipped true once that frame finishes painting so
    /// the following frame can safely drop them after the GPU has moved on.
    retire_ready: bool,
}

/// The sparks and cached dot sprites of the graphs last painted, shared between the cards and the overlay
/// that twinkles the sparks.
#[derive(Clone, Default)]
pub struct Sparks(Rc<RefCell<SparksInner>>);

impl Sparks {
    /// Start a `CardsView` paint pass for `data_key`. When `data_key` matches the last paint (hover, scroll,
    /// focus), cached graph sprites are kept and reused; when it changes (new reading, theme, layout),
    /// previous sprites are queued for deferred atlas retirement.
    pub fn begin(&self, window: &mut Window, data_key: u64) {
        let mut inner = self.0.borrow_mut();
        inner.sparks.clear();
        inner.cursor = 0;
        if inner.data_key != data_key {
            for img in inner.retire.drain(..) {
                let _ = window.drop_image(img);
            }
            let old_slots = std::mem::take(&mut inner.slots);
            for slot in old_slots {
                inner.retire.extend(slot.tiles.into_iter().map(|t| t.4));
            }
            inner.data_key = data_key;
            inner.retire_ready = false;
        }
    }

    /// If the next graph slot already has a sprite for these exact physical dimensions, paint it directly
    /// and emit its sparks at the current (possibly scrolled) `bounds.origin`.
    fn try_reuse(&self, window: &mut Window, bounds: Bounds<Pixels>) -> bool {
        let scale = window.scale_factor();
        let pw = (f32::from(bounds.size.width) * scale).ceil() as u32;
        let ph = (f32::from(bounds.size.height) * scale).ceil() as u32;
        if pw == 0 || ph == 0 {
            return true;
        }
        let scale_bits = scale.to_bits();
        let mut inner = self.0.borrow_mut();
        let idx = inner.cursor;
        let Some(slot) = inner.slots.get(idx) else {
            return false;
        };
        if slot.pw != pw || slot.ph != ph || slot.scale_bits != scale_bits {
            return false;
        }
        let ox = (f32::from(bounds.origin.x) * scale).floor();
        let oy = (f32::from(bounds.origin.y) * scale).floor();
        let full_single = slot.tiles.len() == 1 && slot.tiles[0].0 == 0 && slot.tiles[0].1 == 0;
        for &(tx, ty, tw, th, ref img) in &slot.tiles {
            let dst = if full_single {
                bounds
            } else {
                Bounds::new(
                    point(px((ox + tx as f32) / scale), px((oy + ty as f32) / scale)),
                    size(px(tw as f32 / scale), px(th as f32 / scale)),
                )
            };
            let _ = window.paint_image(dst, Corners::default(), img.clone(), 0, false);
        }
        let mask = window.content_mask();
        let origin = bounds.origin;
        let rel = slot.rel_sparks.clone();
        for s in rel {
            inner.sparks.push(Spark {
                x: origin.x + px(s.cx),
                y: origin.y + px(s.cy),
                radius: s.radius,
                color: s.color,
                phase: s.phase,
                edge: s.edge,
                mask: mask.clone(),
            });
        }
        inner.cursor = idx + 1;
        true
    }

    /// Drop retired sprites once a frame that no longer references them has been submitted to the GPU.
    pub fn flush_retired(&self, window: &mut Window) {
        let mut inner = self.0.borrow_mut();
        if inner.retire.is_empty() {
            return;
        }
        if !inner.retire_ready {
            inner.retire_ready = true;
            return;
        }
        for img in inner.retire.drain(..) {
            let _ = window.drop_image(img);
        }
    }
}

/// Paint one or more dot layers into a single cached GPU sprite for `bounds`, collecting sparks for
/// [`paint_sparks`]. Replacing ~5,000 per-dot quads with 6 sprites avoids re-sorting and re-rasterizing
/// every static dot on every twinkle frame.
fn paint_layers(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    layers: &[(&[Dot], f32, f32, f32, bool)],
    sparks: &Sparks,
) {
    let scale = window.scale_factor();
    let ox = (f32::from(bounds.origin.x) * scale).floor();
    let oy = (f32::from(bounds.origin.y) * scale).floor();
    let pw = (f32::from(bounds.size.width) * scale).ceil() as u32;
    let ph = (f32::from(bounds.size.height) * scale).ceil() as u32;
    if pw == 0 || ph == 0 {
        return;
    }

    let t = p();
    let shape = t.style.dot_shape;
    let glow = t.style.glow;
    let radius = (((CELL * 0.24 * t.style.dot_scale) * 2.0).round() / 2.0).clamp(1.0, CELL * 0.42);
    let origin = bounds.origin;
    let (unlit, gain) = (t.dot, t.dot_gain);
    let unlit_bgra = rgb_to_bgra(unlit);
    let mask = window.content_mask();

    let mut buf = vec![0u8; (pw as usize) * (ph as usize) * 4];
    let mut inner = sparks.0.borrow_mut();
    let mut rel_sparks = Vec::new();

    let int_scale = scale.fract() == 0.0;
    let empty_alpha = (0.03 * gain).min(1.0);
    let idle_alpha = (0.06 * gain).min(1.0);
    // Vivid glow themes bake a subtle bloom halo behind bright lit dots right into the cached sprite.
    let dot_bloom = if glow > 1.15 && ui::dark() {
        ((glow - 1.15) * 0.22).min(0.28)
    } else {
        0.0
    };

    for &(dots, x0, baseline, dir, already_themed) in layers {
        let fast_stamps = int_scale.then(|| {
            let base_x = (f32::from(origin.x) + x0 + CELL / 2.0) * scale - ox;
            let base_y = (f32::from(origin.y) + baseline + dir * (CELL / 2.0)) * scale - oy;
            let (fx, fy) = (base_x.rem_euclid(1.0), base_y.rem_euclid(1.0));
            let unlit_r = radius * 0.8 * scale;
            (
                DotStamp::new(fx, fy, unlit_r, empty_alpha, shape),
                DotStamp::new(fx, fy, unlit_r, idle_alpha, shape),
                DotStamp::new(fx, fy, radius * scale, 1.0, shape),
                (dot_bloom > 0.0)
                    .then(|| DotStamp::soft_halo(fx, fy, radius * 2.15 * scale, dot_bloom)),
            )
        });
        for d in dots {
            let cx = x0 + d.col as f32 * CELL + CELL / 2.0;
            let cy = baseline + dir * (d.row as f32 * CELL + CELL / 2.0);
            match d.kind {
                Kind::Empty | Kind::Idle => {
                    let pcx = (f32::from(origin.x) + cx) * scale - ox;
                    let pcy = (f32::from(origin.y) + cy) * scale - oy;
                    if let Some((ref empty_s, ref idle_s, _, _)) = fast_stamps {
                        let stamp = if matches!(d.kind, Kind::Empty) {
                            empty_s
                        } else {
                            idle_s
                        };
                        stamp.blit_premultiplied_alpha(&mut buf, pw, ph, pcx, pcy, unlit_bgra);
                    } else {
                        stamp_dot(
                            &mut buf,
                            pw,
                            ph,
                            pcx,
                            pcy,
                            radius * 0.8 * scale,
                            unlit_bgra,
                            d.alpha(0.0, false) * gain,
                            shape,
                        );
                    }
                }
                Kind::Spark { phase, edge } => {
                    let color = if already_themed {
                        d.color
                    } else {
                        ui::data(d.color)
                    };
                    rel_sparks.push(RelSpark {
                        cx,
                        cy,
                        radius,
                        color,
                        phase,
                        edge,
                    });
                    inner.sparks.push(Spark {
                        x: origin.x + px(cx),
                        y: origin.y + px(cy),
                        radius,
                        color,
                        phase,
                        edge,
                        mask: mask.clone(),
                    });
                }
                _ => {
                    let pcx = (f32::from(origin.x) + cx) * scale - ox;
                    let pcy = (f32::from(origin.y) + cy) * scale - oy;
                    let a = d.alpha(0.0, false);
                    let color = if already_themed {
                        d.color
                    } else {
                        ui::data(d.color)
                    };
                    let bgra = rgb_to_bgra(color);
                    if let Some((_, _, ref lit_s, ref halo_s)) = fast_stamps {
                        if matches!(d.kind, Kind::Bright)
                            && let Some(halo) = halo_s
                        {
                            halo.blit_over(&mut buf, pw, ph, pcx, pcy, bgra);
                        }
                        lit_s.blit_scaled(&mut buf, pw, ph, pcx, pcy, bgra, a);
                    } else {
                        stamp_dot(&mut buf, pw, ph, pcx, pcy, radius * scale, bgra, a, shape);
                    }
                }
            }
        }
    }

    let mut tiles = Vec::new();
    if pw <= MAX_TILE && ph <= MAX_TILE {
        if let Some(img) = make_image(pw, ph, buf)
            && window
                .paint_image(bounds, Corners::default(), img.clone(), 0, false)
                .is_ok()
        {
            tiles.push((0, 0, pw, ph, img));
        }
    } else {
        // Oversized graph (e.g. maximized 4K HiDPI window): slice into atlas-sized tiles.
        let mut ty = 0;
        while ty < ph {
            let th = (ph - ty).min(MAX_TILE);
            let mut tx = 0;
            while tx < pw {
                let tw = (pw - tx).min(MAX_TILE);
                let mut tile = Vec::with_capacity((tw as usize) * (th as usize) * 4);
                for row in 0..th {
                    let start = (((ty + row) * pw + tx) * 4) as usize;
                    tile.extend_from_slice(&buf[start..start + (tw as usize) * 4]);
                }
                if let Some(img) = make_image(tw, th, tile) {
                    let tile_bounds = Bounds::new(
                        point(px((ox + tx as f32) / scale), px((oy + ty as f32) / scale)),
                        size(px(tw as f32 / scale), px(th as f32 / scale)),
                    );
                    if window
                        .paint_image(tile_bounds, Corners::default(), img.clone(), 0, false)
                        .is_ok()
                    {
                        tiles.push((tx, ty, tw, th, img));
                    }
                }
                tx += MAX_TILE;
            }
            ty += MAX_TILE;
        }
    }

    let idx = inner.cursor;
    inner.cursor = idx + 1;
    let cached = CachedGraph {
        pw,
        ph,
        scale_bits: scale.to_bits(),
        tiles,
        rel_sparks,
    };
    if idx < inner.slots.len() {
        let old = std::mem::replace(&mut inner.slots[idx], cached);
        inner.retire.extend(old.tiles.into_iter().map(|t| t.4));
        inner.retire_ready = false;
    } else {
        inner.slots.push(cached);
    }
}

fn make_image(w: u32, h: u32, bgra: Vec<u8>) -> Option<Arc<RenderImage>> {
    let buffer: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_raw(w, h, bgra)?;
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(
        Frame::new(buffer),
        1,
    ))))
}

#[inline]
fn rgb_to_bgra(c: Rgb) -> [u8; 3] {
    [
        (c.b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (c.g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (c.r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
    ]
}

/// Signed distance to a dot of `shape` and radius `r` centred at `(0, 0)`. Negative inside, positive outside.
#[inline]
fn shape_sdf(dx: f32, dy: f32, r: f32, shape: DotShape) -> f32 {
    match shape {
        DotShape::Circle => (dx * dx + dy * dy).sqrt() - r,
        DotShape::Square => {
            let hs = r * 0.90;
            dx.abs().max(dy.abs()) - hs
        }
        DotShape::Rounded => {
            let hs = r * 0.96;
            let cr = hs * 0.42;
            let qx = dx.abs() - (hs - cr);
            let qy = dy.abs() - (hs - cr);
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - cr
        }
        DotShape::Diamond => (dx.abs() + dy.abs()) * 0.707_106_77 - r * 0.96,
    }
}

/// Precomputed alpha mask for every dot sharing a subpixel phase `(fx, fy)` on an integer-scale grid.
struct DotStamp {
    rx: i32,
    size: usize,
    alpha: Vec<u8>,
}

impl DotStamp {
    fn new(fx: f32, fy: f32, pr: f32, opacity: f32, shape: DotShape) -> Self {
        let a = opacity.min(1.0);
        if a <= 0.004 {
            return DotStamp {
                rx: 0,
                size: 0,
                alpha: Vec::new(),
            };
        }
        let reach = match shape {
            DotShape::Diamond => pr * 1.38 + 0.5,
            _ => pr + 0.5,
        };
        let rx = reach.ceil() as i32;
        let size = (rx * 2 + 2) as usize;
        let cx = rx as f32 + fx;
        let cy = rx as f32 + fy;
        let a255 = a * 255.0;
        let mut alpha = vec![0u8; size * size];
        for sy in 0..size {
            let dy = sy as f32 + 0.5 - cy;
            for sx in 0..size {
                let dx = sx as f32 + 0.5 - cx;
                let d = shape_sdf(dx, dy, pr, shape);
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    alpha[sy * size + sx] = (a255 * cov + 0.5) as u8;
                }
            }
        }
        DotStamp { rx, size, alpha }
    }

    /// Soft radial Gaussian-like halo for subtle LED/CRT bloom on bright dots.
    fn soft_halo(fx: f32, fy: f32, pr: f32, peak_opacity: f32) -> Self {
        let a = peak_opacity.min(1.0);
        if a <= 0.004 {
            return DotStamp {
                rx: 0,
                size: 0,
                alpha: Vec::new(),
            };
        }
        let rx = pr.ceil() as i32;
        let size = (rx * 2 + 2) as usize;
        let cx = rx as f32 + fx;
        let cy = rx as f32 + fy;
        let a255 = a * 255.0;
        let mut alpha = vec![0u8; size * size];
        for sy in 0..size {
            let dy = sy as f32 + 0.5 - cy;
            for sx in 0..size {
                let dx = sx as f32 + 0.5 - cx;
                let t = ((dx * dx + dy * dy).sqrt() / pr).clamp(0.0, 1.0);
                if t < 1.0 {
                    let falloff = (1.0 - t) * (1.0 - t);
                    alpha[sy * size + sx] = (a255 * falloff + 0.5) as u8;
                }
            }
        }
        DotStamp { rx, size, alpha }
    }

    #[inline]
    fn blit_premultiplied_alpha(
        &self,
        buf: &mut [u8],
        pw: u32,
        ph: u32,
        pcx: f32,
        pcy: f32,
        bgra: [u8; 3],
    ) {
        if self.size == 0 {
            return;
        }
        let ox = pcx.floor() as i32 - self.rx;
        let oy = pcy.floor() as i32 - self.rx;
        let y0 = (-oy).max(0) as usize;
        let y1 = ((ph as i32) - oy).clamp(0, self.size as i32) as usize;
        let x0 = (-ox).max(0) as usize;
        let x1 = ((pw as i32) - ox).clamp(0, self.size as i32) as usize;
        for sy in y0..y1 {
            let row_off = ((oy + sy as i32) as u32 * pw) as usize;
            let srow = sy * self.size;
            for sx in x0..x1 {
                let ea = self.alpha[srow + sx];
                if ea == 0 {
                    continue;
                }
                let off = (row_off + (ox + sx as i32) as usize) * 4;
                if buf[off + 3] < ea {
                    buf[off] = bgra[0];
                    buf[off + 1] = bgra[1];
                    buf[off + 2] = bgra[2];
                    buf[off + 3] = ea;
                }
            }
        }
    }

    /// Alpha-composite a halo over existing pixels so neighbouring dots blend smoothly.
    #[inline]
    fn blit_over(&self, buf: &mut [u8], pw: u32, ph: u32, pcx: f32, pcy: f32, bgra: [u8; 3]) {
        if self.size == 0 {
            return;
        }
        let ox = pcx.floor() as i32 - self.rx;
        let oy = pcy.floor() as i32 - self.rx;
        let y0 = (-oy).max(0) as usize;
        let y1 = ((ph as i32) - oy).clamp(0, self.size as i32) as usize;
        let x0 = (-ox).max(0) as usize;
        let x1 = ((pw as i32) - ox).clamp(0, self.size as i32) as usize;
        for sy in y0..y1 {
            let row_off = ((oy + sy as i32) as u32 * pw) as usize;
            let srow = sy * self.size;
            for sx in x0..x1 {
                let sa = self.alpha[srow + sx] as u16;
                if sa == 0 {
                    continue;
                }
                let off = (row_off + (ox + sx as i32) as usize) * 4;
                let da = buf[off + 3] as u16;
                if da == 0 {
                    buf[off] = bgra[0];
                    buf[off + 1] = bgra[1];
                    buf[off + 2] = bgra[2];
                    buf[off + 3] = sa as u8;
                } else {
                    let out_a = sa + (da * (255 - sa) + 127) / 255;
                    if out_a > 0 {
                        let inv = 255 - sa;
                        for c in 0..3 {
                            let num = bgra[c] as u32 * sa as u32
                                + ((buf[off + c] as u32 * da as u32 * inv as u32 + 127) / 255);
                            buf[off + c] = ((num + out_a as u32 / 2) / out_a as u32).min(255) as u8;
                        }
                        buf[off + 3] = out_a.min(255) as u8;
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn blit_scaled(
        &self,
        buf: &mut [u8],
        pw: u32,
        ph: u32,
        pcx: f32,
        pcy: f32,
        bgra: [u8; 3],
        opacity: f32,
    ) {
        let a = opacity.min(1.0);
        if self.size == 0 || a <= 0.004 {
            return;
        }
        let scale_a = (a * 255.0 + 0.5) as u16;
        let ox = pcx.floor() as i32 - self.rx;
        let oy = pcy.floor() as i32 - self.rx;
        let y0 = (-oy).max(0) as usize;
        let y1 = ((ph as i32) - oy).clamp(0, self.size as i32) as usize;
        let x0 = (-ox).max(0) as usize;
        let x1 = ((pw as i32) - ox).clamp(0, self.size as i32) as usize;
        for sy in y0..y1 {
            let row_off = ((oy + sy as i32) as u32 * pw) as usize;
            let srow = sy * self.size;
            for sx in x0..x1 {
                let cov = self.alpha[srow + sx] as u16;
                if cov == 0 {
                    continue;
                }
                let ea = ((cov * scale_a + 127) / 255) as u8;
                if ea == 0 {
                    continue;
                }
                let off = (row_off + (ox + sx as i32) as usize) * 4;
                buf[off] = bgra[0];
                buf[off + 1] = bgra[1];
                buf[off + 2] = bgra[2];
                buf[off + 3] = ea;
            }
        }
    }
}

/// Rasterize an anti-aliased shaped dot at physical `(pcx, pcy)` into a straight-BGRA buffer.
#[allow(clippy::too_many_arguments)]
#[inline]
fn stamp_dot(
    buf: &mut [u8],
    pw: u32,
    ph: u32,
    pcx: f32,
    pcy: f32,
    pr: f32,
    bgra: [u8; 3],
    alpha: f32,
    shape: DotShape,
) {
    let a = alpha.min(1.0);
    if a <= 0.004 {
        return;
    }
    let outer = match shape {
        DotShape::Diamond => pr * 1.38 + 0.5,
        _ => pr + 0.5,
    };
    let x0 = ((pcx - outer).floor() as i32).max(0) as u32;
    let x1 = ((pcx + outer).ceil() as i32).min(pw as i32) as u32;
    let y0 = ((pcy - outer).floor() as i32).max(0) as u32;
    let y1 = ((pcy + outer).ceil() as i32).min(ph as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let a255 = a * 255.0;
    for py in y0..y1 {
        let dy = py as f32 + 0.5 - pcy;
        let row_off = (py * pw) as usize;
        for px_i in x0..x1 {
            let dx = px_i as f32 + 0.5 - pcx;
            let cov = (0.5 - shape_sdf(dx, dy, pr, shape)).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let ea = (a255 * cov + 0.5) as u8;
            if ea == 0 {
                continue;
            }
            let off = (row_off + px_i as usize) * 4;
            buf[off] = bgra[0];
            buf[off + 1] = bgra[1];
            buf[off + 2] = bgra[2];
            buf[off + 3] = ea;
        }
    }
}

/// The sparks of the last painted graphs at `time`, with their glow, over everything in `bounds`. Also frees
/// the sprites the cards stopped using, once the GPU is done with them.
pub fn paint_sparks(window: &mut Window, bounds: Bounds<Pixels>, sparks: &Sparks, time: f32) {
    sparks.flush_retired(window);
    let inner = sparks.0.borrow();
    if inner.sparks.is_empty() {
        return;
    }
    let t = p();
    let gain = t.style.glow;
    let shape = t.style.dot_shape;
    window.paint_layer(bounds, |window| {
        // Group consecutive sparks that share the same clip mask (normally all of them).
        let mut i = 0;
        let list = &inner.sparks;
        while i < list.len() {
            let mask = &list[i].mask;
            let mut end = i + 1;
            while end < list.len() && list[end].mask == *mask {
                end += 1;
            }
            let clip = mask.bounds;
            window.with_content_mask(Some(mask.clone()), |window| {
                for s in &list[i..end] {
                    let reach = px(s.radius * if gain > 0.01 { 3.4 } else { 1.4 });
                    let glow_bounds = Bounds::new(
                        point(s.x - reach, s.y - reach),
                        size(reach * 2.0, reach * 2.0),
                    );
                    if !glow_bounds.intersects(&clip) {
                        continue;
                    }
                    let a = matrix::twinkle(time, s.phase, s.edge, ui::still());
                    let tone = ui::spark_color(s.color);
                    if gain > 0.01 {
                        let glow = if s.edge { 0.7 } else { 0.5 } * a * gain;
                        for (scale, ring) in [(3.2, 0.11), (2.3, 0.17), (1.6, 0.26)] {
                            circle_raw(window, s.x, s.y, s.radius * scale, tone, ring * glow);
                        }
                    }
                    let core = if s.edge { a } else { 0.85 * a };
                    shaped_core_raw(window, s.x, s.y, s.radius, tone, core, shape);
                }
            });
            i = end;
        }
    });
}

/// A round dot centred on `x`, `y` using an already-themed color.
fn circle_raw(window: &mut Window, x: Pixels, y: Pixels, r: f32, c: Rgb, a: f32) {
    if a <= 0.004 {
        return;
    }
    let b = Bounds::new(point(x - px(r), y - px(r)), size(px(2. * r), px(2. * r)));
    window.paint_quad(fill(b, ui::rgb_to_hsla(c, a.min(1.0))).corner_radii(px(r)));
}

/// A dot core matching the theme's `DotShape`, using an already-themed color.
fn shaped_core_raw(
    window: &mut Window,
    x: Pixels,
    y: Pixels,
    r: f32,
    c: Rgb,
    a: f32,
    shape: DotShape,
) {
    if a <= 0.004 {
        return;
    }
    let hsla = ui::rgb_to_hsla(c, a.min(1.0));
    match shape {
        DotShape::Circle => {
            let b = Bounds::new(point(x - px(r), y - px(r)), size(px(2. * r), px(2. * r)));
            window.paint_quad(fill(b, hsla).corner_radii(px(r)));
        }
        DotShape::Square => {
            let hs = r * 0.90;
            let b = Bounds::new(
                point(x - px(hs), y - px(hs)),
                size(px(2. * hs), px(2. * hs)),
            );
            window.paint_quad(fill(b, hsla));
        }
        DotShape::Rounded => {
            let hs = r * 0.96;
            let b = Bounds::new(
                point(x - px(hs), y - px(hs)),
                size(px(2. * hs), px(2. * hs)),
            );
            window.paint_quad(fill(b, hsla).corner_radii(px(hs * 0.42)));
        }
        DotShape::Diamond => {
            // Crisp star/diamond glint built from two thin crossing bars + core.
            let arm = r * 1.15;
            let t = (r * 0.55).max(1.0);
            let h = Bounds::new(
                point(x - px(arm), y - px(t * 0.5)),
                size(px(2. * arm), px(t)),
            );
            let v = Bounds::new(
                point(x - px(t * 0.5), y - px(arm)),
                size(px(t), px(2. * arm)),
            );
            window.paint_quad(fill(h, hsla).corner_radii(px(t * 0.3)));
            window.paint_quad(fill(v, hsla).corner_radii(px(t * 0.3)));
        }
    }
}

/// Paint the theme's canvas backdrop texture (`grid`, `dots`, `grain`) behind the cards.
pub fn paint_backdrop(window: &mut Window, bounds: Bounds<Pixels>) {
    let t = p();
    let tex = t.style.texture;
    let op = t.style.texture_opacity;
    if op <= 0.002 || matches!(tex, Texture::None | Texture::Scanlines) {
        return;
    }
    match tex {
        Texture::Grid => {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let minor = t.fg.opacity(op * 0.55);
            let major = t.fg.opacity(op * 1.25);
            let step = 24.0;
            let mut x = 0.0;
            let mut idx = 0usize;
            while x < w {
                let c = if idx.is_multiple_of(4) { major } else { minor };
                let b = Bounds::new(
                    point(bounds.origin.x + px(x), bounds.origin.y),
                    size(px(1.0), bounds.size.height),
                );
                window.paint_quad(fill(b, c));
                x += step;
                idx += 1;
            }
            let mut y = 0.0;
            let mut idy = 0usize;
            while y < h {
                let c = if idy.is_multiple_of(4) { major } else { minor };
                let b = Bounds::new(
                    point(bounds.origin.x, bounds.origin.y + px(y)),
                    size(bounds.size.width, px(1.0)),
                );
                window.paint_quad(fill(b, c));
                y += step;
                idy += 1;
            }
        }
        Texture::Dots | Texture::Grain => {
            if let Some((tile_w, tile_h, img)) = cached_texture_tile(tex, t.fg, op) {
                paint_tiled(window, bounds, tile_w, tile_h, &img);
            }
        }
        Texture::None | Texture::Scanlines => {}
    }
}

/// Paint the theme's foreground overlay texture (`scanlines`) subtly over the whole dashboard.
pub fn paint_overlay(window: &mut Window, bounds: Bounds<Pixels>) {
    let t = p();
    if t.style.texture != Texture::Scanlines || t.style.texture_opacity <= 0.002 {
        return;
    }
    if let Some((tile_w, tile_h, img)) =
        cached_texture_tile(Texture::Scanlines, t.bg, t.style.texture_opacity)
    {
        paint_tiled(window, bounds, tile_w, tile_h, &img);
    }
}

fn paint_tiled(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    tile_w: f32,
    tile_h: f32,
    img: &Arc<RenderImage>,
) {
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let mut y = 0.0;
    while y < h {
        let mut x = 0.0;
        while x < w {
            let dst = Bounds::new(
                point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
                size(px(tile_w), px(tile_h)),
            );
            let _ = window.paint_image(dst, Corners::default(), img.clone(), 0, false);
            x += tile_w;
        }
        y += tile_h;
    }
}

fn cached_texture_tile(
    tex: Texture,
    tint: gpui::Hsla,
    opacity: f32,
) -> Option<(f32, f32, Arc<RenderImage>)> {
    type Entry = (u64, f32, f32, Arc<RenderImage>);
    thread_local! {
        static TILE: RefCell<Option<Entry>> = const { RefCell::new(None) };
    }
    let rgb = ui::hsla_to_rgb(tint);
    let bgra = rgb_to_bgra(rgb);
    let key = (tex as u64)
        ^ ((bgra[0] as u64) << 8)
        ^ ((bgra[1] as u64) << 16)
        ^ ((bgra[2] as u64) << 24)
        ^ ((opacity.to_bits() as u64) << 32);

    TILE.with_borrow_mut(|slot| {
        if let Some((k, w, h, img)) = slot.as_ref()
            && *k == key
        {
            return Some((*w, *h, img.clone()));
        }
        let (tw, th, buf) = match tex {
            Texture::Scanlines => {
                let (w, h) = (32u32, 240u32);
                let mut buf = vec![0u8; (w * h * 4) as usize];
                let a = (opacity.clamp(0.0, 0.5) * 255.0).round() as u8;
                for y in 0..h {
                    if y % 3 == 0 {
                        for x in 0..w {
                            let off = ((y * w + x) * 4) as usize;
                            buf[off] = 0;
                            buf[off + 1] = 0;
                            buf[off + 2] = 0;
                            buf[off + 3] = a;
                        }
                    }
                }
                (w, h, buf)
            }
            Texture::Dots => {
                let (w, h) = (160u32, 160u32);
                let mut buf = vec![0u8; (w * h * 4) as usize];
                let a = (opacity.clamp(0.0, 0.5) * 255.0).round() as u8;
                let step = 20u32;
                for gy in (10..h).step_by(step as usize) {
                    for gx in (10..w).step_by(step as usize) {
                        for dy in 0..2u32 {
                            for dx in 0..2u32 {
                                let off = (((gy + dy) * w + (gx + dx)) * 4) as usize;
                                buf[off] = bgra[0];
                                buf[off + 1] = bgra[1];
                                buf[off + 2] = bgra[2];
                                buf[off + 3] = a;
                            }
                        }
                    }
                }
                (w, h, buf)
            }
            Texture::Grain => {
                let (w, h) = (256u32, 256u32);
                let mut buf = vec![0u8; (w * h * 4) as usize];
                let max_a = (opacity.clamp(0.0, 0.5) * 255.0).round();
                for y in 0..h {
                    for x in 0..w {
                        let n = matrix::hash(x as i64 * 13 + 7, y as i64 * 31 + 19);
                        // Sparse organic speckles so the texture breathes like archival cotton paper.
                        if n > 0.62 {
                            let strength = ((n - 0.62) / 0.38) * max_a;
                            let off = ((y * w + x) * 4) as usize;
                            let dark_speck = matrix::hash(x as i64 + 99, y as i64 + 41) > 0.35;
                            let (b, g, r) = if dark_speck {
                                (bgra[0], bgra[1], bgra[2])
                            } else {
                                (255, 255, 255)
                            };
                            buf[off] = b;
                            buf[off + 1] = g;
                            buf[off + 2] = r;
                            buf[off + 3] = strength.round().min(255.0) as u8;
                        }
                    }
                }
                (w, h, buf)
            }
            Texture::None | Texture::Grid => return None,
        };
        let img = make_image(tw, th, buf)?;
        *slot = Some((key, tw as f32, th as f32, img.clone()));
        Some((tw as f32, th as f32, img))
    })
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
                // One draw order for all of it: see `dots::paint_layers`.
                window.paint_layer(bounds.dilate(px(8.)), |window| {
                    probe.set(Some(bounds));
                    let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                    let cell = if w < 500. { 7. } else { CELL };
                    let raw_spans = Self::spans(&pieces, total, w);
                    let filled = raw_spans.last().map_or(0.0, |s| s.2);
                    let top = ((h - rows as f32 * cell) / 2.0).round();
                    let t = p();
                    let shape = t.style.dot_shape;
                    let radius = (cell * 0.24 * t.style.dot_scale).clamp(1.0, cell * 0.42);
                    let origin = bounds.origin;
                    let (unlit_dot, unlit_alpha) = (t.dot, 0.07 * t.dot_gain);
                    let glow_g = t.style.glow;
                    let spans: Vec<(f32, f32, Rgb, Rgb, f32)> = raw_spans
                        .iter()
                        .map(|&(id, x0, x1)| {
                            let c = pieces
                                .iter()
                                .find(|p| p.id == id)
                                .map_or(unlit_dot, |p| ui::data(p.color));
                            let l = match hover {
                                None => 1.0,
                                Some(h) if h == id => 1.15,
                                Some(_) => 0.4,
                            };
                            (x0, x1, c, ui::spark_color(c), l)
                        })
                        .collect();
                    // A faint wash behind each segment's dots.
                    for &(x0, x1, c, _, l) in &spans {
                        let b = Bounds::new(
                            point(origin.x + px(x0), origin.y + px(top)),
                            size(px((x1 - x0).max(1.0)), px(rows as f32 * cell)),
                        );
                        window.paint_quad(
                            fill(b, ui::rgb_to_hsla(c, (0.08 * l).min(1.0)))
                                .corner_radii(px((cell * 0.45).min((x1 - x0) / 2.0))),
                        );
                    }
                    let cols = (w / cell).floor() as usize;
                    let offset = (w - cols as f32 * cell) / 2.0;
                    let inset = cell * 0.3;
                    let mut index = 0;
                    for col in 0..cols {
                        let cx = offset + col as f32 * cell + cell / 2.0;
                        while index < spans.len() && cx >= spans[index].1 {
                            index += 1;
                        }
                        let seg = spans.get(index);
                        let within = seg.is_some_and(|s| cx >= s.0 + inset && cx <= s.1 - inset);
                        let edge = if lead && cx <= filled {
                            (1.0 - (filled - cx) / (cell * 3.0)).max(0.0)
                        } else {
                            0.0
                        };
                        for row in 0..rows {
                            let cy = top + row as f32 * cell + cell / 2.0;
                            let Some(&(_, _, c, spark_c, l)) = seg.filter(|_| within) else {
                                if seg.is_none_or(|s| cx > s.1 || cx < s.0) {
                                    shaped_core_raw(
                                        window,
                                        origin.x + px(cx),
                                        origin.y + px(cy),
                                        radius * 0.8,
                                        unlit_dot,
                                        unlit_alpha,
                                        shape,
                                    );
                                }
                                continue;
                            };
                            let kind = matrix::hash(col as i64 + seed, row as i64);
                            let phase = matrix::hash(row as i64 + 101, col as i64 + 17);
                            let tw = if ui::still() {
                                0.9
                            } else {
                                0.72 + 0.28 * (time * (0.8 + phase * 2.6) + phase * 40.0).sin()
                            };
                            let px_x = origin.x + px(cx);
                            let px_y = origin.y + px(cy);
                            if edge > 0.0 && kind < 0.35 + edge * 0.65 {
                                shaped_core_raw(
                                    window,
                                    px_x,
                                    px_y,
                                    radius,
                                    spark_c,
                                    0.6 + edge * 0.4,
                                    shape,
                                );
                            } else if kind < 0.5 {
                                shaped_core_raw(
                                    window,
                                    px_x,
                                    px_y,
                                    radius,
                                    c,
                                    0.45 * tw * l,
                                    shape,
                                );
                            } else if kind < 0.86 {
                                shaped_core_raw(
                                    window,
                                    px_x,
                                    px_y,
                                    radius,
                                    c,
                                    0.95 * tw * l,
                                    shape,
                                );
                            } else {
                                if glow_g > 0.01 {
                                    for (scale, ring) in [(3.2, 0.12), (2.3, 0.18), (1.6, 0.28)] {
                                        circle_raw(
                                            window,
                                            px_x,
                                            px_y,
                                            radius * scale,
                                            spark_c,
                                            ring * 0.4 * tw * l * glow_g,
                                        );
                                    }
                                }
                                shaped_core_raw(
                                    window,
                                    px_x,
                                    px_y,
                                    radius,
                                    spark_c,
                                    0.95 * tw * l.min(1.0),
                                    shape,
                                );
                            }
                        }
                    }
                });
            },
        )
        .w_full()
        .h(px(height))
    }
}
