//! Card building blocks: frame, big reading, captions, key/value rows, segmented meters, chips.

use gpui::{
    Div, FontWeight, Hsla, IntoElement, Rgba, canvas, div, fill, point, prelude::*, px, size,
};
use gtop_core::ramp::{self, Ramp, Rgb, theme};
use gtop_core::view::{Chip, Meter};

pub fn color(c: Rgb) -> Hsla {
    alpha(c, 1.0)
}

pub fn alpha(c: Rgb, a: f32) -> Hsla {
    Rgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a,
    }
    .into()
}

pub fn card(title: &str, meta: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .p(px(16.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(Rgb::hex(0xffffff), 0.08))
        .bg(color(theme::CARD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .ml_auto()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(color(theme::MUTED))
                        .child(meta.to_string()),
                ),
        )
}

/// The big reading: number large, unit muted.
pub fn value(number: &str, unit: &str) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(px(4.))
        .whitespace_nowrap()
        .child(
            div()
                .text_size(px(34.))
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(36.))
                .child(number.to_string()),
        )
        .child(
            div()
                .text_size(px(15.))
                .text_color(color(theme::MUTED))
                .child(unit.to_string()),
        )
}

pub fn caption(left: &str, mid: &str, right: &str) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(px(8.))
        .text_size(px(12.))
        .text_color(color(theme::MUTED))
        .whitespace_nowrap()
        .child(left.to_string())
        .child(
            div()
                .min_w(px(0.))
                .truncate()
                .text_color(color(theme::FG))
                .font_weight(FontWeight::MEDIUM)
                .child(mid.to_string()),
        )
        .child(right.to_string())
}

pub fn kv(label: &str, value: &str) -> Div {
    div()
        .flex()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .child(label.to_string()),
        )
        .child(
            div()
                .min_w(px(0.))
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(value.to_string()),
        )
}

/// A segmented meter: 3 px segments with 1 px gaps, the ramp across the whole width, the rest track.
pub fn meter(percent: Option<f64>, stops: Ramp, height: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let n = (w / 4.0).floor().max(1.0) as usize;
            let lit = percent.map_or(0, |p| {
                ((p.clamp(0.0, 100.0) / 100.0) * n as f64).round() as usize
            });
            let top = stops[stops.len() - 1].0;
            for i in 0..n {
                let c = if i < lit {
                    ramp::at(stops, ((i as f32 + 0.5) / n as f32) * top)
                } else {
                    theme::TRACK
                };
                let origin = point(bounds.origin.x + px(i as f32 * 4.0), bounds.origin.y);
                window.paint_quad(
                    fill(
                        gpui::Bounds::new(origin, size(px(3.), px(height))),
                        color(c),
                    )
                    .corner_radii(px(0.5)),
                );
            }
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
        .gap(px(8.))
        .child(
            div()
                .w(px(72.))
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .child(m.label.clone()),
        )
        .child(meter(m.percent, m.ramp, 8.))
        .child(
            div()
                .min_w(px(72.))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_weight(FontWeight::MEDIUM)
                .child(m.value.clone()),
        )
}

pub fn core_row(m: &Meter) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .child(
            div()
                .w(px(22.))
                .flex_shrink_0()
                .text_color(color(theme::MUTED))
                .child(m.label.clone()),
        )
        .child(meter(m.percent, m.ramp, 6.))
        .child(
            div()
                .w(px(36.))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .font_weight(FontWeight::MEDIUM)
                .child(m.value.clone()),
        )
}

pub fn chips(chips: &[Chip], columns: usize) -> Div {
    div()
        .grid()
        .grid_cols(columns as u16)
        .gap(px(6.))
        .children(chips.iter().map(|c| {
            div()
                .flex()
                .justify_between()
                .items_baseline()
                .gap(px(4.))
                .px(px(8.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(alpha(theme::FG, 0.06))
                .text_size(px(12.))
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(color(theme::MUTED))
                        .child(c.label.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(color(
                            c.celsius.map_or(theme::FG, |t| ramp::at(ramp::TEMP, t)),
                        ))
                        .child(c.value.clone()),
                )
        }))
}
