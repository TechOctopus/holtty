//! Card building blocks: frame, big reading, captions, key/value rows, themed meters, the per-core grid.

use gpui::{
    Div, FontWeight, Hsla, IntoElement, Rgba, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, size,
};
use holtty_core::ramp::{self, Ramp, Rgb};
use holtty_core::view::{Chip, Meter};

use crate::theme::{self, DotShape, MeterStyle, p, space, text};

/// The group an openable card puts its children in, so they can react to the pointer over the whole card.
pub const CARD: &str = "card";

/// A data color (ramp, category, status) for the current theme and canvas.
pub fn color(c: Rgb) -> Hsla {
    alpha(c, 1.0)
}

/// An already-themed `Rgb` color as opaque `Hsla` (no further `theme::data` transform).
pub fn color_raw(c: Rgb) -> Hsla {
    theme::rgb_to_hsla(c, 1.0)
}

/// A data color at an opacity, transformed for the current theme and canvas like [`color`].
pub fn alpha(c: Rgb, a: f32) -> Hsla {
    let c = theme::data(c);
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a,
    }
    .into()
}

/// A card: styled by the active theme's geometry, border, fill and material, with its title and muted line.
pub fn card(title: &str, meta: &str) -> Div {
    theme::style_card(
        div()
            .flex()
            .flex_col()
            .gap(space::M)
            .flex_1()
            .min_w(px(0.))
            .p(space::L),
    )
    .child(
        div()
            .flex()
            .items_baseline()
            .gap(space::S)
            .child(
                div()
                    .flex_shrink_0()
                    .font_weight(FontWeight::MEDIUM)
                    .child(title.to_string()),
            )
            .child(meta_line(meta)),
    )
}

/// A card's muted line, right-aligned beside its title. Its parts ("Apple M2 Pro · 10 cores · 3.5 GHz") sit on
/// one line that hides whatever wraps past it, so a narrow card drops whole parts from the end instead of
/// cutting a word; only a first part too long on its own is cut, with an ellipsis.
fn meta_line(meta: &str) -> Div {
    let t = p();
    let line = px(16.);
    let mut parts = meta.split(" · ").filter(|s| !s.is_empty());
    let first = parts.next().unwrap_or_default();
    div()
        .flex_1()
        .min_w(px(0.))
        .h(line)
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .justify_end()
        .text_size(text::META)
        .line_height(line)
        .text_color(t.muted)
        .child(div().min_w(px(0.)).truncate().child(first.to_string()))
        .children(parts.map(|part| {
            div()
                .flex_shrink_0()
                .whitespace_nowrap()
                .child(format!("\u{a0}· {part}"))
        }))
}

/// The big reading: the number at the display size, its unit muted.
pub fn value(number: &str, unit: &str) -> Div {
    reading(number, unit, true)
}

/// A reading at the display size, or with `full` off at the compact one that cards use in a short window.
pub fn reading(number: &str, unit: &str, full: bool) -> Div {
    let (size, line) = if full {
        (text::DISPLAY, text::DISPLAY_LINE)
    } else {
        (text::DISPLAY_COMPACT, text::DISPLAY_COMPACT_LINE)
    };
    let weight = p().style.display_weight;
    div()
        .flex()
        .items_baseline()
        .gap(space::XS)
        .whitespace_nowrap()
        .child(
            div()
                .text_size(size)
                .line_height(line)
                .font_weight(weight)
                .child(number.to_string()),
        )
        .child(
            div()
                .text_size(text::UNIT)
                .text_color(p().muted)
                .child(unit.to_string()),
        )
}

/// What a click on a card does, and the number key that does the same: "Show processes [1]".
fn hint(text: &str, key: usize) -> Div {
    let t = p();
    div()
        .flex()
        .items_center()
        .gap(space::XS + px(2.))
        .min_w(px(0.))
        .child(div().min_w(px(0.)).truncate().child(text.to_string()))
        .child(keycap(key))
        .text_color(t.muted)
}

/// A key to press, as a small outlined cap.
pub fn keycap(key: impl ToString) -> Div {
    let t = p();
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .min_w(px(15.))
        .h(px(15.))
        .px(px(3.))
        .rounded(theme::tag_radius())
        .border_1()
        .border_color(t.control)
        .text_size(px(10.))
        .line_height(px(13.))
        .text_color(t.muted)
        .child(key.to_string())
}

/// The line under a graph: its time span or range at the ends, and in the middle what clicking the card does
/// and the key that does it, shown while the pointer is over the card.
pub fn caption(left: &str, mid: &str, right: &str, key: usize) -> Div {
    let t = p();
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(space::S)
        .text_size(text::MICRO)
        .text_color(t.faint)
        .whitespace_nowrap()
        .child(left.to_string())
        .child(
            hint(mid, key)
                .opacity(0.)
                .group_hover(CARD, |s| s.opacity(1.)),
        )
        .child(right.to_string())
}

/// A caption whose middle reads `mid`, and `hint` with its `key` while the card is pointed at.
pub fn caption_hint(left: &str, mid: &str, hint_text: &str, key: usize, right: &str) -> Div {
    let t = p();
    let swap = div()
        .relative()
        .flex()
        .justify_center()
        .min_w(px(0.))
        .text_color(t.muted)
        .child(
            div()
                .truncate()
                .group_hover(CARD, |s| s.opacity(0.))
                .child(mid.to_string()),
        )
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(-80.))
                .right(px(-80.))
                .flex()
                .items_center()
                .justify_center()
                .opacity(0.)
                .group_hover(CARD, |s| s.opacity(1.))
                .child(hint(hint_text, key)),
        );
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(space::S)
        .text_size(text::MICRO)
        .text_color(t.faint)
        .whitespace_nowrap()
        .child(left.to_string())
        .child(swap)
        .child(right.to_string())
}

pub fn kv(label: &str, value: &str) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(space::M)
        .child(
            div()
                .flex_shrink_0()
                .text_color(p().muted)
                .child(label.to_string()),
        )
        .child(div().min_w(px(0.)).truncate().child(value.to_string()))
}

/// A themed meter: vertical ticks (`Bars`), a row of LED cells (`Dots`), or a smooth bar (`Solid`).
pub fn meter(percent: Option<f64>, stops: Ramp, height: f32) -> impl IntoElement {
    let t = p();
    let track = t.track;
    let meter_style = t.style.meter_style;
    let dot_shape = t.style.dot_shape;
    let bar_radius = (t.style.tag_radius * 0.6).min(height * 0.5);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            window.paint_layer(bounds, |window| {
                let w = f32::from(bounds.size.width);
                if w <= 1.0 {
                    return;
                }
                let share = percent.map_or(0.0, |p| (p.clamp(0.0, 100.0) / 100.0) as f32);
                let top = stops[stops.len() - 1].0;
                match meter_style {
                    MeterStyle::Bars => {
                        let n = (w / 4.0).floor().max(1.0) as usize;
                        let lit = (share * n as f32).round() as usize;
                        for i in 0..n {
                            let c = if i < lit {
                                color_raw(theme::ramp_color(
                                    stops,
                                    ((i as f32 + 0.5) / n as f32) * top,
                                ))
                            } else {
                                track
                            };
                            let origin =
                                point(bounds.origin.x + px(i as f32 * 4.0), bounds.origin.y);
                            window.paint_quad(
                                fill(gpui::Bounds::new(origin, size(px(3.), px(height))), c)
                                    .corner_radii(px(0.5)),
                            );
                        }
                    }
                    MeterStyle::Dots => {
                        let d = (height - 1.0).clamp(4.0, 6.5);
                        let pitch = d + 2.5;
                        let n = (w / pitch).floor().max(1.0) as usize;
                        let lit = (share * n as f32).round() as usize;
                        let y = bounds.origin.y + px((height - d) * 0.5);
                        let corner = match dot_shape {
                            DotShape::Square => px(0.),
                            DotShape::Rounded => px(d * 0.3),
                            DotShape::Circle | DotShape::Diamond => px(d * 0.5),
                        };
                        for i in 0..n {
                            let c = if i < lit {
                                color_raw(theme::ramp_color(
                                    stops,
                                    ((i as f32 + 0.5) / n as f32) * top,
                                ))
                            } else {
                                track
                            };
                            let origin = point(bounds.origin.x + px(i as f32 * pitch), y);
                            window.paint_quad(
                                fill(gpui::Bounds::new(origin, size(px(d), px(d))), c)
                                    .corner_radii(corner),
                            );
                        }
                    }
                    MeterStyle::Solid => {
                        let h = (height * 0.78).max(4.0);
                        let y = bounds.origin.y + px((height - h) * 0.5);
                        let r = px(bar_radius.max(h * 0.5));
                        let full = gpui::Bounds::new(point(bounds.origin.x, y), size(px(w), px(h)));
                        window.paint_quad(fill(full, track).corner_radii(r));
                        let fw = (w * share).max(if share > 0.0 { h } else { 0.0 }).min(w);
                        if fw > 0.5 {
                            let c0 = color_raw(theme::ramp_color(stops, 0.0));
                            let c1 = color_raw(theme::ramp_color(stops, share * top));
                            let fg =
                                gpui::Bounds::new(point(bounds.origin.x, y), size(px(fw), px(h)));
                            let grad = linear_gradient(
                                90.0,
                                linear_color_stop(c0, 0.0),
                                linear_color_stop(c1, 1.0),
                            );
                            window.paint_quad(fill(fg, grad).corner_radii(r));
                        }
                    }
                }
            });
        },
    )
    .h(px(height))
    .flex_1()
    .min_w(px(0.))
}

pub fn meter_row(m: &Meter) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::S)
        .child(
            div()
                .w(px(72.))
                .flex_shrink_0()
                .text_color(p().muted)
                .child(m.label.clone()),
        )
        .child(meter(m.percent, m.ramp, 8.))
        .child(
            div()
                .min_w(px(72.))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(m.value.clone()),
        )
}

pub fn core_row(m: &Meter) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::S)
        .text_size(text::META)
        .child(
            div()
                .w(px(22.))
                .flex_shrink_0()
                .text_color(p().muted)
                .child(m.label.clone()),
        )
        .child(meter(m.percent, m.ramp, 6.))
        .child(
            div()
                .w(px(36.))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .child(m.value.clone()),
        )
}

/// Per-core temperatures as a plain grid, like the CPU card's cores: the label muted, the reading in its
/// temperature's color.
pub fn chips(chips: &[Chip], columns: usize) -> Div {
    let t = p();
    div()
        .grid()
        .grid_cols(columns as u16)
        .gap_x(space::L)
        .gap_y(space::XS)
        .text_size(text::META)
        .children(chips.iter().map(|c| {
            div()
                .flex()
                .justify_between()
                .items_baseline()
                .gap(space::XS)
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(t.muted)
                        .child(c.label.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_color(
                            c.celsius
                                .map_or(t.fg, |v| color_raw(theme::ramp_color(ramp::TEMP, v))),
                        )
                        .child(c.value.clone()),
                )
        }))
}

/// A small mark in an already-themed color, shaped to echo the dot matrix.
pub fn mark_raw(c: Rgb) -> Div {
    let corner = match p().style.dot_shape {
        DotShape::Square => px(0.),
        DotShape::Rounded => px(1.5),
        DotShape::Circle | DotShape::Diamond => px(3.),
    };
    div()
        .size(px(6.))
        .flex_shrink_0()
        .rounded(corner)
        .bg(color_raw(c))
}
