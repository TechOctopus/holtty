//! The pieces the pages are built from, after the Brainhome dashboard's page styles (dark theme): cards,
//! the headline, tool and icon buttons, tags, round-dot meters, list rows and their extra lines.

use gpui::{
    Bounds, Div, ElementId, FontWeight, Hsla, IntoElement, Pixels, SharedString, Stateful, Window,
    canvas, div, fill, point, prelude::*, px, size,
};
use gtop_core::ramp::{self, Rgb, theme};

use crate::icons::icon;
use crate::widgets::{alpha, color};

pub const WHITE: Rgb = Rgb::hex(0xffffff);
pub const WARNING: Rgb = Rgb::hex(0xfe9a00);
pub const WARNING_FG: Rgb = Rgb::hex(0xffb900);
pub const SUCCESS: Rgb = Rgb::hex(0x00bc7d);
pub const ERROR: Rgb = Rgb::hex(0xfb414a);
pub const ERROR_FG: Rgb = Rgb::hex(0xff6467);
pub const VIOLET: Rgb = Rgb::hex(0x8c7bd2);
/// How much of a tone a tinted surface takes.
pub const SURFACE: f32 = 0.14;

pub fn border() -> Hsla {
    alpha(WHITE, 0.08)
}
pub fn muted() -> Hsla {
    color(theme::MUTED)
}
pub fn fg() -> Hsla {
    color(theme::FG)
}
fn hover() -> Hsla {
    alpha(theme::FG, 0.06)
}
pub fn selected() -> Hsla {
    alpha(theme::FG, 0.10)
}

/// A bordered card.
pub fn card() -> Div {
    div()
        .min_w(px(0.))
        .p(px(16.))
        .border_1()
        .border_color(border())
        .rounded(px(12.))
        .bg(color(theme::CARD))
}

/// The status at the top right of a page: a pulsing dot while it is live.
pub fn status(text: impl Into<SharedString>, live: Option<Rgb>, time: f32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w(px(0.))
        .text_size(px(12.))
        .text_color(muted())
        .when_some(live, |el, tone| {
            // Long holds with stepped ramps, like the dashboard's status pulse.
            let phase = (time / 2.0).fract();
            let a = if phase < 0.4 || phase >= 0.95 {
                1.0
            } else if (0.5..0.9).contains(&phase) {
                0.5
            } else {
                0.75
            };
            el.child(
                div()
                    .size(px(6.))
                    .flex_shrink_0()
                    .rounded(px(3.))
                    .bg(alpha(tone, a)),
            )
        })
        .child(div().truncate().child(text.into()))
}

/// The page's top line: what it measures on the left (drive buttons and the like), status and tools on the right.
pub fn top() -> Div {
    div().flex().items_center().gap(px(12.)).min_h(px(28.))
}

/// "318.3 GiB used · of 456.3 GiB · 114.8 GiB free · 70% full".
pub fn headline(main: impl Into<SharedString>, rest: Vec<String>) -> Div {
    let mut h = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(px(12.))
        .gap_y(px(4.))
        .mt(px(14.))
        .text_size(px(13.))
        .text_color(muted())
        .child(
            div()
                .text_size(px(28.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg())
                .child(main.into()),
        );
    for (i, part) in rest.into_iter().filter(|p| !p.is_empty()).enumerate() {
        if i > 0 {
            h = h.child("·");
        }
        h = h.child(part);
    }
    h
}

/// A small bordered button, optionally with an icon; `pressed` for toggles that are on.
pub fn tool_button(
    id: impl Into<ElementId>,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
    pressed: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .flex_shrink_0()
        .h(px(28.))
        .px(px(9.))
        .rounded(px(8.))
        .border_1()
        .border_color(alpha(WHITE, 0.11))
        .bg(if pressed {
            selected()
        } else {
            alpha(WHITE, 0.035)
        })
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg())
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(hover()))
        .when_some(glyph, |el, g| {
            el.child(icon(g, if pressed { fg() } else { muted() }))
        })
        .child(label.into())
}

/// The second press of a dangerous button: red, so it is clear what it does.
pub fn armed(b: Stateful<Div>) -> Stateful<Div> {
    b.border_color(alpha(ERROR, 0.45))
        .bg(alpha(ERROR, SURFACE))
        .text_color(color(ERROR_FG))
        .hover(|s| s.bg(alpha(ERROR, 0.22)))
}

/// A borderless square button with an icon.
pub fn icon_button(id: impl Into<ElementId>, glyph: &'static str, enabled: bool) -> Stateful<Div> {
    let b = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(28.))
        .rounded(px(8.))
        .child(icon(glyph, muted()));
    if enabled {
        b.cursor_pointer().hover(|s| s.bg(hover()))
    } else {
        b.opacity(0.64)
    }
}

pub fn subhead(text: impl Into<SharedString>) -> Div {
    div()
        .mx(px(8.))
        .mb(px(4.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(muted())
        .child(text.into())
}

pub fn swatch(tone: Rgb) -> Div {
    div()
        .size(px(10.))
        .flex_shrink_0()
        .rounded(px(3.))
        .bg(color(tone))
}

/// A label on a row: junk and unused in amber, the rest grey.
pub fn tag(text: impl Into<SharedString>, warn: bool) -> Div {
    div()
        .flex_shrink_0()
        .h(px(20.))
        .px(px(6.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .bg(if warn {
            alpha(WARNING, SURFACE)
        } else {
            selected()
        })
        .text_color(if warn { color(WARNING_FG) } else { muted() })
        .child(text.into())
}

/// A round-dot meter: 14 dots lit up to `part` of `whole`, the last lit one brightest.
pub fn dots(part: f64, whole: f64, tone: Rgb, pitch: f32) -> impl IntoElement {
    const N: usize = 14;
    let lit = if whole > 0.0 && part > 0.0 {
        ((N as f64 * part / whole).round() as usize).clamp(1, N)
    } else {
        0
    };
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
            let cy = f32::from(bounds.size.height) / 2.0;
            for i in 0..N {
                let (c, r, a) = if i + 1 == lit {
                    (ramp::spark(tone), 1.9, 1.0)
                } else if i < lit {
                    (tone, 1.8, 1.0)
                } else {
                    (theme::FG, 1.1, 0.14)
                };
                let cx = (i as f32 + 0.5) * pitch;
                let o = point(bounds.origin.x + px(cx - r), bounds.origin.y + px(cy - r));
                window.paint_quad(
                    fill(Bounds::new(o, size(px(2. * r), px(2. * r))), alpha(c, a))
                        .corner_radii(px(r)),
                );
            }
        },
    )
    .w(px(N as f32 * pitch))
    .h(px(pitch))
    .flex_shrink_0()
}

/// A list row: its columns, then optional extra lines under the name.
pub fn row(main: Div, lines: Vec<Div>) -> Div {
    div()
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(border())
        .child(main.min_h(px(40.)).py(px(4.)).pl(px(6.)))
        .when(!lines.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .pl(px(30.))
                    .pb(px(6.))
                    .text_size(px(12.))
                    .text_color(muted())
                    .children(lines),
            )
        })
}

/// The columns of a row: the name takes what is left.
pub fn columns() -> Div {
    div().flex().items_center().gap(px(12.)).text_size(px(13.))
}

/// The name column: an icon, the name and its tags.
pub fn name_cell(glyph: &'static str, name: impl Into<SharedString>, tint: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .min_w(px(0.))
        .child(icon(glyph, muted()))
        .child(div().truncate().text_color(tint).child(name.into()))
}

/// A right-aligned column.
pub fn cell(width: f32) -> Div {
    div()
        .w(px(width))
        .flex_shrink_0()
        .flex()
        .justify_end()
        .whitespace_nowrap()
}

/// A right-aligned grey column.
pub fn small(width: f32, text: impl Into<SharedString>) -> Div {
    cell(width)
        .text_size(px(12.))
        .text_color(muted())
        .child(text.into())
}

/// Column labels over a list.
pub fn head(labels: &[(&str, f32)]) -> Div {
    let mut h = div()
        .flex()
        .gap(px(12.))
        .pb(px(6.))
        .pl(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(muted());
    for (i, (label, width)) in labels.iter().enumerate() {
        h = h.child(if i == 0 {
            div().flex_1().min_w(px(0.)).child(label.to_string())
        } else {
            cell(*width).child(label.to_string())
        });
    }
    h
}

/// A line of text with a few bold words: `[("in ", false), ("src/", true)]`.
pub fn rich(parts: Vec<(String, bool)>) -> Div {
    div().flex().flex_wrap().gap_x(px(4.)).children(
        parts
            .into_iter()
            .filter(|(t, _)| !t.is_empty())
            .map(|(t, bold)| {
                if bold {
                    div()
                        .text_color(fg())
                        .font_weight(FontWeight::MEDIUM)
                        .child(t)
                } else {
                    div().child(t)
                }
            }),
    )
}

/// A grey note in a list ("Nothing here.", "Measuring this folder…").
pub fn empty(text: impl Into<SharedString>) -> Div {
    div()
        .py(px(12.))
        .px(px(6.))
        .text_size(px(12.))
        .text_color(muted())
        .child(text.into())
}

/// The outcome of the last action, green or red.
pub fn note(text: &str, error: bool) -> Div {
    let tone = if error { ERROR } else { SUCCESS };
    div()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .border_1()
        .border_color(alpha(tone, 0.32))
        .bg(alpha(tone, SURFACE))
        .text_size(px(12.))
        .text_color(color(if error { ERROR_FG } else { Rgb::hex(0x00d492) }))
        .child(text.to_string())
}

/// A small dark label shown while the pointer rests on a button: why it is disabled, what it does.
pub struct Tip(SharedString);

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(360.))
            .px(px(8.))
            .py(px(5.))
            .rounded(px(6.))
            .border_1()
            .border_color(alpha(WHITE, 0.12))
            .bg(color(Rgb::hex(0x1c1c1c)))
            .text_size(px(12.))
            .text_color(fg())
            .child(self.0.clone())
    }
}

/// A tooltip builder for `.tooltip(…)`.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// A byte count the way the dashboard's lists show it.
pub fn share(part: f64, whole: f64) -> String {
    if whole > 0.0 {
        format!("{}%", (100.0 * part / whole).round())
    } else {
        "0%".into()
    }
}

/// 3834981 → "3,834,981".
pub fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Age of a process: "12m", "3h", "4d", "2mo", "1y".
pub fn uptime(secs: u64) -> String {
    let m = secs / 60;
    match m {
        0..60 => format!("{m}m"),
        60..1440 => format!("{}h", m / 60),
        _ => {
            let d = m / 1440;
            if d < 30 {
                format!("{d}d")
            } else if d < 365 {
                format!("{}mo", ((d as f64 / 30.4) as u64).max(1))
            } else {
                format!("{}y", d / 365)
            }
        }
    }
}

/// "just now", "12 min ago", "3 h ago", "2 d ago".
pub fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_counts_and_ages() {
        assert_eq!(group_digits(3_834_981), "3,834,981");
        assert_eq!(group_digits(12), "12");
        assert_eq!(uptime(59), "0m");
        assert_eq!(uptime(3 * 3600), "3h");
        assert_eq!(uptime(3 * 86400), "3d");
        assert_eq!(ago(3 * 86400 + 5), "3 d ago");
        assert_eq!(share(18.0, 100.0), "18%");
    }
}
