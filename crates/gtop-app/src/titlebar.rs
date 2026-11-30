//! The window's own title bar, drawn like the rest of the app instead of left to the system.
//!
//! macOS keeps its traffic lights over our bar. Windows gets min/max/close buttons the system hit-tests.
//! Linux asks for client-side decorations: we draw the controls, the rounded frame with its shadow and
//! the edges to resize by. Where the compositor can't do that (X11 without one), the system bar stays and
//! ours is left out, so the window never has two.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, BoxShadow, CursorStyle, Decorations, Div, HitboxBehavior, MouseButton,
    Pixels, Point, ResizeEdge, Stateful, Tiling, Window, WindowControlArea, canvas, div, hsla,
    point, prelude::*, px, size,
};
use gtop_core::ramp::Rgb;

use crate::icons::icon;
use crate::theme::{self, p, space, text};
use crate::widgets::color;

pub const HEIGHT: Pixels = px(36.);
/// Room the Linux frame leaves around the window for its shadow, which is also where it resizes from.
const SHADOW: Pixels = px(10.);
const ROUNDING: Pixels = px(10.);

/// Whether this window draws its own bar: always on macOS and Windows, on Linux when the compositor took
/// our decorations.
pub fn shown(window: &Window) -> bool {
    if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        matches!(window.window_decorations(), Decorations::Client { .. })
    } else {
        true
    }
}

pub struct Bar {
    /// Set while the left button is down on the bar, until the pointer moves and the drag begins.
    pub press: Rc<Cell<bool>>,
    pub stats: bool,
}

impl Bar {
    /// The bar; `on_stats` toggles the overlay with what gtop costs.
    pub fn element(
        self,
        window: &Window,
        on_stats: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> Stateful<Div> {
        let mac = cfg!(target_os = "macos");
        let windows = cfg!(target_os = "windows");
        let t = p();
        // Nothing but the window's controls and the stats toggle: the bar is only where the window is held.
        // On macOS it leaves room for the traffic lights.
        let lead = if mac && !window.is_fullscreen() {
            px(78.)
        } else {
            space::L
        };

        let on = if self.stats { t.fg } else { t.muted };
        let (hover, down) = (t.hover, t.pressed);
        let stats = div()
            .id("titlebar-stats")
            .flex()
            .items_center()
            .gap(px(6.))
            .h(theme::CONTROL)
            .px(space::S)
            .rounded(theme::RADIUS)
            .text_size(text::META)
            .text_color(on)
            .when(self.stats, |b| b.bg(t.selected))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.bg(down))
            .child(icon("pulse", on).size(theme::ICON_SMALL))
            .child("Stats".to_string())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(on_stats);

        let bar = div()
            .id("titlebar")
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(HEIGHT)
            .w_full()
            .pl(lead)
            .gap(space::S)
            .bg(t.bg)
            .border_b_1()
            .border_color(t.border)
            .text_size(text::UI)
            .window_control_area(WindowControlArea::Drag)
            .child(div().flex_1())
            .child(stats);

        if mac {
            return bar.pr(space::S).on_click(|ev, window, _| {
                if ev.click_count() == 2 {
                    window.titlebar_double_click();
                }
            });
        }
        if windows {
            return bar.child(windows_controls(window));
        }
        // Linux: we move the window ourselves, once the pointer leaves where it was pressed, so a double
        // click can still maximize it.
        let (down, up, moved) = (self.press.clone(), self.press.clone(), self.press);
        // The frame rounds the window's corners, but children paint square: round the bar's own top
        // corners to match, inside the frame's 1 px border.
        let tiling = match window.window_decorations() {
            Decorations::Client { tiling } => tiling,
            Decorations::Server => Tiling::tiled(),
        };
        bar.when(!(tiling.top || tiling.left), |b| {
            b.rounded_tl(ROUNDING - px(1.))
        })
        .when(!(tiling.top || tiling.right), |b| {
            b.rounded_tr(ROUNDING - px(1.))
        })
        .pr(px(6.))
        .on_mouse_down(MouseButton::Left, move |_, _, _| down.set(true))
        .on_mouse_up(MouseButton::Left, move |_, _, _| up.set(false))
        .on_mouse_move(move |ev, window, _| {
            if moved.get() && ev.dragging() {
                moved.set(false);
                window.start_window_move();
            }
        })
        .on_click(|ev, window, _| {
            if ev.click_count() == 2 {
                window.zoom_window();
            }
        })
        .on_mouse_down(MouseButton::Right, |ev, window, _| {
            window.show_window_menu(ev.position);
        })
        .child(linux_controls(window))
    }
}

fn linux_controls(window: &Window) -> Div {
    let can = window.window_controls();
    let t = p();
    let (hover, down, fg) = (t.hover, t.pressed, t.fg);
    let button = |id: &'static str, glyph: &'static str, close: bool| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .size(theme::CONTROL)
            .rounded(theme::RADIUS)
            .cursor_pointer()
            .hover(move |s| {
                if close {
                    s.bg(color(Rgb::hex(0xe5484d)))
                } else {
                    s.bg(hover)
                }
            })
            .active(move |s| if close { s.opacity(0.85) } else { s.bg(down) })
            .child(icon(glyph, fg).size(theme::ICON_SMALL))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    };
    let zoomed = window.is_maximized();
    div()
        .flex()
        .items_center()
        .gap(space::XS)
        .pl(space::XS)
        .when(can.minimize, |d| {
            d.child(
                button("titlebar-min", "minimize", false)
                    .on_click(|_, window, _| window.minimize_window()),
            )
        })
        .when(can.maximize, |d| {
            d.child(
                button(
                    "titlebar-max",
                    if zoomed { "restore" } else { "maximize" },
                    false,
                )
                .on_click(|_, window, _| window.zoom_window()),
            )
        })
        .child(
            button("titlebar-close", "close", true).on_click(|_, window, _| window.remove_window()),
        )
}

/// Windows' own shape for the controls: full-height, wide, close turning red. The system acts on them
/// through the hit test, so they need no click handlers.
fn windows_controls(window: &Window) -> Div {
    let (hover, fg) = (p().hover, p().fg);
    let button = |id: &'static str, glyph: &'static str, area, close: bool| {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h_full()
            .w(px(46.))
            .window_control_area(area)
            .hover(move |s| {
                if close {
                    s.bg(color(Rgb::hex(0xc42b1c)))
                } else {
                    s.bg(hover)
                }
            })
            .child(icon(glyph, fg).size(theme::ICON_SMALL))
    };
    let zoomed = window.is_maximized();
    div()
        .flex()
        .h_full()
        .ml(space::XS)
        .child(button(
            "titlebar-min",
            "minimize",
            WindowControlArea::Min,
            false,
        ))
        .child(button(
            "titlebar-max",
            if zoomed { "restore" } else { "maximize" },
            WindowControlArea::Max,
            false,
        ))
        .child(button(
            "titlebar-close",
            "close",
            WindowControlArea::Close,
            true,
        ))
}

/// Wraps the whole window in the Linux client-side frame: rounded corners and a border where the window
/// isn't tiled against a screen edge, a soft shadow around it, and the shadow band to resize by. With the
/// system's decorations it's the content as is.
pub fn frame(content: impl IntoElement, window: &mut Window) -> AnyElement {
    let Decorations::Client { tiling } = window.window_decorations() else {
        window.set_client_inset(px(0.));
        return content.into_any_element();
    };
    window.set_client_inset(SHADOW);
    let rounded = |d: Div, t: Tiling| {
        d.when(!(t.top || t.left), |d| d.rounded_tl(ROUNDING))
            .when(!(t.top || t.right), |d| d.rounded_tr(ROUNDING))
            .when(!(t.bottom || t.left), |d| d.rounded_bl(ROUNDING))
            .when(!(t.bottom || t.right), |d| d.rounded_br(ROUNDING))
    };
    let inner = rounded(div(), tiling)
        .size_full()
        .overflow_hidden()
        .cursor(CursorStyle::Arrow)
        .bg(p().bg)
        .border_color(p().control)
        .when(!tiling.top, |d| d.border_t_1())
        .when(!tiling.bottom, |d| d.border_b_1())
        .when(!tiling.left, |d| d.border_l_1())
        .when(!tiling.right, |d| d.border_r_1())
        .when(!tiling.is_tiled(), |d| {
            d.shadow(vec![BoxShadow {
                color: hsla(0., 0., 0., 0.45),
                offset: point(px(0.), px(1.)),
                blur_radius: SHADOW / 2.,
                spread_radius: px(0.),
            }])
        })
        // Inside the window the pointer is the content's: keep the frame's resize cursor off it.
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .child(content);
    rounded(div(), tiling)
        .id("window-frame")
        .relative()
        .size_full()
        .when(!tiling.top, |d| d.pt(SHADOW))
        .when(!tiling.bottom, |d| d.pb(SHADOW))
        .when(!tiling.left, |d| d.pl(SHADOW))
        .when(!tiling.right, |d| d.pr(SHADOW))
        // The resize cursor is set while painting; repaint as the pointer crosses the band.
        .on_mouse_move(|_, window, _| window.refresh())
        .on_mouse_down(MouseButton::Left, move |ev, window, _| {
            let size = window.window_bounds().get_bounds().size;
            if let Some(edge) = resize_edge(ev.position, size, tiling) {
                window.start_window_resize(edge);
            }
        })
        .child(inner)
        .child(
            canvas(
                |_, window, _| {
                    let size = window.window_bounds().get_bounds().size;
                    window.insert_hitbox(
                        Bounds::new(point(px(0.), px(0.)), size),
                        HitboxBehavior::Normal,
                    )
                },
                move |_, hitbox, window, _| {
                    let size = window.window_bounds().get_bounds().size;
                    let Some(edge) = resize_edge(window.mouse_position(), size, tiling) else {
                        return;
                    };
                    window.set_cursor_style(
                        match edge {
                            ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
                            ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
                            ResizeEdge::TopLeft | ResizeEdge::BottomRight => {
                                CursorStyle::ResizeUpLeftDownRight
                            }
                            ResizeEdge::TopRight | ResizeEdge::BottomLeft => {
                                CursorStyle::ResizeUpRightDownLeft
                            }
                        },
                        &hitbox,
                    );
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

/// The edge a press at `pos` would resize from, if it's in the shadow band and that edge isn't tiled.
fn resize_edge(
    pos: Point<Pixels>,
    window: gpui::Size<Pixels>,
    tiling: Tiling,
) -> Option<ResizeEdge> {
    let inside = Bounds::new(point(px(0.), px(0.)), window).inset(SHADOW * 1.5);
    if inside.contains(&pos) {
        return None;
    }
    let corner = size(SHADOW * 1.5, SHADOW * 1.5);
    let at = |x, y| Bounds::new(point(x, y), corner).contains(&pos);
    let (right, bottom) = (window.width - corner.width, window.height - corner.height);
    if !(tiling.top || tiling.left) && at(px(0.), px(0.)) {
        return Some(ResizeEdge::TopLeft);
    }
    if !(tiling.top || tiling.right) && at(right, px(0.)) {
        return Some(ResizeEdge::TopRight);
    }
    if !(tiling.bottom || tiling.left) && at(px(0.), bottom) {
        return Some(ResizeEdge::BottomLeft);
    }
    if !(tiling.bottom || tiling.right) && at(right, bottom) {
        return Some(ResizeEdge::BottomRight);
    }
    if !tiling.top && pos.y < SHADOW {
        Some(ResizeEdge::Top)
    } else if !tiling.bottom && pos.y > window.height - SHADOW {
        Some(ResizeEdge::Bottom)
    } else if !tiling.left && pos.x < SHADOW {
        Some(ResizeEdge::Left)
    } else if !tiling.right && pos.x > window.width - SHADOW {
        Some(ResizeEdge::Right)
    } else {
        None
    }
}
