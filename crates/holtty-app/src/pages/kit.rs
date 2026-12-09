//! The pieces the pages are built from: cards, the headline, tool and icon buttons, tags, round-dot meters,
//! list rows and their extra lines. Colors and sizes all come from [`crate::theme`].

use std::ops::Range;

use gpui::{
    AnimationExt, Bounds, BoxShadow, Div, ElementId, FontWeight, HighlightStyle, Hsla, IntoElement,
    Pixels, SharedString, Stateful, StyledText, Window, canvas, div, fill, point, prelude::*, px,
    size,
};
use holtty_core::ramp::Rgb;

use crate::icons::icon;
use crate::theme::{self, p, space, text};
use crate::widgets::{alpha, color};

/// Status tones, as data colors (deepened on light by [`color`]).
pub const WARNING: Rgb = Rgb::hex(0xffb200);
pub const SUCCESS: Rgb = Rgb::hex(0x00ab3e);
pub const ERROR: Rgb = Rgb::hex(0xf13242);
/// Swap, on the Memory and Processes pages.
pub const VIOLET: Rgb = Rgb::hex(0x8c7bd2);
/// How much of a tone a tinted surface takes.
pub const SURFACE: f32 = 0.14;
/// The modifier of the app's shortcuts as written before a key: ⌘ on a Mac, Ctrl elsewhere.
pub const SHORTCUT: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl+"
};
/// The group every list row puts its children in, so a row's actions can show while it is pointed at.
pub const ROW: &str = "row";

pub fn border() -> Hsla {
    p().border
}
pub fn muted() -> Hsla {
    p().muted
}
pub fn fg() -> Hsla {
    p().fg
}
pub fn selected() -> Hsla {
    p().selected
}
pub fn warning_fg() -> Hsla {
    p().warning_fg
}
pub fn error_fg() -> Hsla {
    p().error_fg
}

/// A card on a page: the same surface and material as the dashboard's cards.
pub fn card() -> Div {
    theme::style_card(div().min_w(px(0.)).p(space::L))
}

/// The status at the top right of a page: a pulsing dot while it is live.
pub fn status(text: impl Into<SharedString>, live: Option<Rgb>, time: f32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::S)
        .min_w(px(0.))
        .text_size(text::META)
        .text_color(muted())
        .when_some(live, |el, tone| {
            // Long holds with stepped ramps rather than a smooth loop; steady with reduced motion.
            let phase = (time / 2.0).fract();
            let a = if theme::still() || phase < 0.4 || phase >= 0.95 {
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
                    .rounded_full()
                    .bg(alpha(tone, a)),
            )
        })
        .child(div().truncate().child(text.into()))
}

/// The page's top line: what it measures on the left (drive buttons and the like), status and tools on the right.
pub fn top() -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::M)
        .min_h(theme::CONTROL)
}

/// "318.3 GiB used · of 456.3 GiB · 114.8 GiB free · 70% full": the reading at the display size, the rest muted.
pub fn headline(main: impl Into<SharedString>, rest: Vec<String>) -> Div {
    let mut h = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(space::M)
        .gap_y(space::XS)
        .mt(space::M)
        .text_color(muted())
        .child(
            div()
                .text_size(text::DISPLAY)
                .line_height(text::DISPLAY_LINE)
                .font_weight(p().style.display_weight)
                .text_color(fg())
                .child(main.into()),
        );
    for (i, part) in rest.into_iter().filter(|p| !p.is_empty()).enumerate() {
        if i > 0 {
            h = h.child(div().text_color(p().faint).child("·"));
        }
        h = h.child(part);
    }
    h
}

/// A page's first line: the headline, and the status at the right of its first line.
pub fn headed(headline: Div, status: Div) -> Div {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(space::M)
        .child(headline.mt(px(0.)).flex_1().min_w(px(0.)))
        .child(status.flex_shrink_0().mt(space::S))
}

/// A spinning icon for something under way; a still one with reduced motion, the words beside it say enough.
pub fn spinner() -> gpui::AnyElement {
    let glyph = icon("refresh", muted()).size(theme::ICON_SMALL);
    if theme::still() {
        return glyph.into_any_element();
    }
    glyph
        .with_animation(
            "spinner",
            gpui::Animation::new(std::time::Duration::from_millis(900)).repeat(),
            |svg, k| svg.with_transformation(gpui::Transformation::rotate(gpui::percentage(k))),
        )
        .into_any_element()
}

/// What a [`tool_button`] is for, which sets its colors. They are chosen when the button is built: GPUI takes
/// one hover style per element (a second one panics in debug builds).
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain {
        pressed: bool,
    },
    /// The one thing to do next.
    Accent,
    /// The second press of a dangerous button.
    Armed,
}

/// A small outlined button, optionally with an icon; `pressed` for toggles that are on.
pub fn tool_button(
    id: impl Into<ElementId>,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
    pressed: bool,
) -> Stateful<Div> {
    toned_button(id, glyph, label, Tone::Plain { pressed })
}

/// The second press of a dangerous button: red, so it is clear what it does.
pub fn armed_button(
    id: impl Into<ElementId>,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    toned_button(id, glyph, label, Tone::Armed)
}

/// A button for the one thing to do next (install the update, restart into it): in the accent color.
pub fn accent_button(
    id: impl Into<ElementId>,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
) -> Stateful<Div> {
    toned_button(id, glyph, label, Tone::Accent)
}

fn toned_button(
    id: impl Into<ElementId>,
    glyph: Option<&'static str>,
    label: impl Into<SharedString>,
    tone: Tone,
) -> Stateful<Div> {
    let t = p();
    // Edge, fill, text, and the fills under the pointer and while held down.
    let (edge, bg, fg, hover, hover_fg, down) = match tone {
        Tone::Plain { pressed } => (
            t.control,
            if pressed { t.selected } else { t.control_bg },
            if pressed { t.fg } else { t.muted },
            t.hover,
            t.fg,
            t.pressed,
        ),
        Tone::Accent => {
            let a = theme::live_accent();
            (
                a.opacity(0.5),
                a.opacity(0.14),
                a,
                a.opacity(0.22),
                a,
                a.opacity(0.3),
            )
        }
        Tone::Armed => (
            alpha(ERROR, 0.45),
            alpha(ERROR, SURFACE),
            t.error_fg,
            alpha(ERROR, 0.22),
            t.error_fg,
            alpha(ERROR, 0.3),
        ),
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(space::S - px(2.))
        .flex_shrink_0()
        .h(theme::CONTROL)
        .px(px(10.))
        .rounded(theme::control_radius())
        .border_1()
        .border_color(edge)
        .bg(bg)
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |s| s.bg(hover).text_color(hover_fg))
        .active(move |s| s.bg(down))
        .when_some(glyph, |el, g| el.child(icon(g, fg).size(theme::ICON_SMALL)))
        .child(label.into())
}

/// A borderless square button with an icon.
pub fn icon_button(id: impl Into<ElementId>, glyph: &'static str, enabled: bool) -> Stateful<Div> {
    let t = p();
    let (hover, down) = (t.hover, t.pressed);
    let b = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(theme::CONTROL)
        .rounded(theme::control_radius())
        .child(icon(glyph, t.muted));
    if enabled {
        b.cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(down))
    } else {
        b.opacity(0.64)
    }
}

/// Hidden until the pointer is over its row: a row's secondary actions.
pub fn on_row_hover<E: InteractiveElement + Styled>(el: E) -> E {
    el.opacity(0.).group_hover(ROW, |s| s.opacity(1.))
}

pub fn subhead(text: impl Into<SharedString>) -> Div {
    div()
        .mx(space::S)
        .mb(space::XS)
        .text_size(text::MICRO)
        .font_weight(FontWeight::MEDIUM)
        .text_color(muted())
        .child(text.into())
}

pub fn swatch(tone: Rgb) -> Div {
    div()
        .size(px(8.))
        .flex_shrink_0()
        .rounded(px(2.))
        .bg(color(tone))
}

/// A label on a row: junk and unused in amber, the rest grey.
pub fn tag(text: impl Into<SharedString>, warn: bool) -> Div {
    div()
        .flex_shrink_0()
        .h(theme::TAG)
        .px(px(6.))
        .rounded(theme::tag_radius())
        .flex()
        .items_center()
        .text_size(text::MICRO)
        .font_weight(FontWeight::MEDIUM)
        .bg(if warn {
            alpha(WARNING, SURFACE)
        } else {
            selected()
        })
        .text_color(if warn { warning_fg() } else { muted() })
        .child(text.into())
}

/// A themed dot meter: 14 dots lit up to `part` of `whole`, the last lit one brightest.
pub fn dots(part: f64, whole: f64, tone: Rgb, pitch: f32) -> impl IntoElement {
    dots_raw(part, whole, theme::data(tone), pitch)
}

/// Same as [`dots`], taking an already-themed color.
pub fn dots_raw(part: f64, whole: f64, tone: Rgb, pitch: f32) -> impl IntoElement {
    const N: usize = 14;
    let lit = if whole > 0.0 && part > 0.0 {
        ((N as f64 * part / whole).round() as usize).clamp(1, N)
    } else {
        0
    };
    let t = p();
    let (unlit, gain, shape) = (t.dot, t.dot_gain, t.style.dot_shape);
    let spark_tone = theme::spark_color(tone);
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window: &mut Window, _| {
            window.paint_layer(bounds, |window| {
                let cy = f32::from(bounds.size.height) / 2.0;
                for i in 0..N {
                    let (c, r, a) = if i + 1 == lit {
                        (spark_tone, 1.9, 1.0)
                    } else if i < lit {
                        (tone, 1.8, 1.0)
                    } else {
                        (unlit, 1.1, (0.14 * gain).min(1.0))
                    };
                    let cx = (i as f32 + 0.5) * pitch;
                    let o = point(bounds.origin.x + px(cx - r), bounds.origin.y + px(cy - r));
                    let corner = match shape {
                        theme::DotShape::Square => px(0.),
                        theme::DotShape::Rounded => px(r * 0.45),
                        theme::DotShape::Circle | theme::DotShape::Diamond => px(r),
                    };
                    window.paint_quad(
                        fill(
                            Bounds::new(o, size(px(2. * r), px(2. * r))),
                            theme::rgb_to_hsla(c, a),
                        )
                        .corner_radii(corner),
                    );
                }
            });
        },
    )
    .w(px(N as f32 * pitch))
    .h(px(pitch))
    .flex_shrink_0()
}

/// A list row: its columns, then optional extra lines under the name. Pointed at, it lights up a little and
/// shows its actions (see [`on_row_hover`]).
pub fn row(main: Div, lines: Vec<Div>) -> Div {
    let hover = p().hover;
    div()
        .group(ROW)
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(border())
        .hover(move |s| s.bg(hover))
        .child(main.min_h(px(40.)).py(space::XS).px(px(6.)))
        .when(!lines.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::XXS)
                    .min_w(px(0.))
                    .pl(px(30.))
                    .pr(px(6.))
                    .pb(px(6.))
                    .text_size(text::META)
                    .text_color(muted())
                    .children(lines),
            )
        })
}

/// Rows in the shape of the list that is still loading, so it fills in without moving.
pub fn placeholder_rows(n: usize) -> Div {
    let track = p().track;
    div().flex().flex_col().children((0..n).map(move |i| {
        div()
            .h(px(40.))
            .flex()
            .items_center()
            .gap(space::S)
            .pl(px(6.))
            .border_b_1()
            .border_color(border())
            .child(
                div()
                    .size(theme::ICON)
                    .rounded(theme::tag_radius())
                    .bg(track),
            )
            .child(
                div()
                    .h(px(8.))
                    .w(px(96. + ((i * 53) % 120) as f32))
                    .rounded_full()
                    .bg(track),
            )
            .child(div().flex_1())
            .child(
                div()
                    .h(px(8.))
                    .w(px(48.))
                    .mr(px(120.))
                    .rounded_full()
                    .bg(track),
            )
    }))
}

/// The columns of a row: the name takes what is left.
pub fn columns() -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::M)
        .text_size(text::UI)
}

/// The name column: an icon, the name and its tags.
pub fn name_cell(glyph: &'static str, name: impl Into<SharedString>, tint: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::S)
        .min_w(px(0.))
        .child(icon(glyph, p().faint))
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
        .text_size(text::META)
        .text_color(muted())
        .child(text.into())
}

/// Column labels over a list.
pub fn head(labels: &[(&str, f32)]) -> Div {
    let mut h = div()
        .flex()
        .gap(space::M)
        .pb(px(6.))
        .pl(px(6.))
        .text_size(text::MICRO)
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

/// A line of text with a few bold words: `[("in", false), ("src/", true)]`. One paragraph, so a long path
/// wraps (at its slashes) inside the line rather than running past it.
pub fn rich(parts: Vec<(String, bool)>) -> Div {
    let (text, runs) = rich_text(parts);
    div()
        .min_w(px(0.))
        .child(StyledText::new(text).with_highlights(runs))
}

/// The text of [`rich`] and its bold runs, for a paragraph that adds more (a link) before it is drawn.
pub fn rich_text(parts: Vec<(String, bool)>) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let mut text = String::new();
    let mut runs = Vec::new();
    for (t, strong) in parts.into_iter().filter(|(t, _)| !t.is_empty()) {
        if !text.is_empty() {
            text.push(' ');
        }
        if strong {
            let style = HighlightStyle {
                color: Some(fg()),
                font_weight: Some(FontWeight::MEDIUM),
                ..Default::default()
            };
            runs.push((text.len()..text.len() + t.len(), style));
        }
        text.push_str(&t);
    }
    (text, runs)
}

/// A grey note in a list ("Nothing here.", "Measuring this folder…").
pub fn empty(text: impl Into<SharedString>) -> Div {
    div()
        .py(space::M)
        .px(px(6.))
        .text_size(text::META)
        .text_color(muted())
        .child(text.into())
}

/// The outcome of the last action, green or red.
pub fn note(text: &str, error: bool) -> Div {
    let t = p();
    let mark = if error {
        icon("alert", t.error_fg)
    } else {
        icon("check", t.success_fg)
    };
    line(mark, text, t.fg)
}

/// A standing fact about what the page shows (a drive that is read-only): a muted icon and muted text, no box.
pub fn aside(icon_name: &'static str, text: &str) -> Div {
    let t = p();
    line(icon(icon_name, t.faint), text, t.muted)
}

/// An icon and a line of text, sharing the cards' left edge.
fn line(mark: gpui::Svg, text: &str, tint: Hsla) -> Div {
    div()
        .flex()
        .items_start()
        .gap(space::S)
        .text_size(text::META)
        .text_color(tint)
        .child(div().pt(px(1.)).child(mark.size(theme::ICON_SMALL)))
        .child(div().flex_1().min_w(px(0.)).child(text.to_string()))
}

/// A small dark label shown while the pointer rests on a button: why it is disabled, what it does.
pub struct Tip(SharedString);

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = p();
        theme::with_font(theme::tabular(div()))
            .max_w(px(360.))
            .px(space::S)
            .py(space::XS)
            .rounded(theme::control_radius())
            .border_1()
            .border_color(t.control)
            .bg(t.raised)
            .shadow(vec![BoxShadow {
                color: t.shadow.opacity(0.5),
                offset: point(px(0.), px(4.)),
                blur_radius: px(12.),
                spread_radius: px(-4.),
            }])
            .text_size(text::META)
            .text_color(t.fg)
            .child(self.0.clone())
    }
}

/// A tooltip builder for `.tooltip(…)`.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut gpui::App) -> gpui::AnyView {
    let text: SharedString = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

/// A share as a whole percentage: "18%".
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
