//! The Settings page, opened from the title bar or with Ctrl+, (⌘, on a Mac): the appearance (as the system,
//! light or dark) and the color theme, with what is needed to make one's own: the themes folder, a new theme
//! from the chosen one, and a prompt to hand an agent.

use gpui::{
    Bounds, BoxShadow, ClickEvent, ClipboardItem, Context, Div, FontWeight, Stateful, canvas, div,
    fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use holtty_core::ramp;

use super::kit::{self, card, muted};
use crate::Dashboard;
use crate::icons::icon;
use crate::theme::{self, Appearance, CardStyle, DotShape, MeterStyle, Palette, p, space, text};
use crate::themes::{self, Entry, Source};

/// A theme's tile: its mini-dashboard preview and its name.
const TILE: f32 = 164.;

impl Dashboard {
    pub(super) fn settings_page(&self, cx: &mut Context<Self>) -> Div {
        div()
            .child(self.appearance_card(cx))
            .child(self.themes_card(cx))
            .child(self.custom_card(cx))
    }

    fn appearance_card(&self, cx: &mut Context<Self>) -> Div {
        let now = self.themes.appearance;
        let buttons = Appearance::ALL.map(|a| {
            kit::tool_button(("appearance", a as usize), None, a.label(), a == now).on_click(
                cx.listener(move |d, _: &ClickEvent, _, cx| {
                    d.themes.set_appearance(a);
                    cx.notify();
                }),
            )
        });
        let single = self
            .themes
            .current()
            .is_some_and(|t| t.dark.is_none() || t.light.is_none());
        card()
            .flex()
            .flex_col()
            .gap(space::M)
            .child(heading("Appearance"))
            .child(div().flex().flex_wrap().gap(space::S).children(buttons))
            .when(single, |c| {
                c.child(kit::aside(
                    "info",
                    "The chosen theme has one palette only, and shows it in either appearance.",
                ))
            })
    }

    fn themes_card(&self, cx: &mut Context<Self>) -> Div {
        let t = &self.themes;
        let (built_in, custom): (Vec<&Entry>, Vec<&Entry>) =
            t.entries.iter().partition(|e| !e.custom());
        let tiles = |list: Vec<&Entry>, cx: &mut Context<Self>| {
            div().flex().flex_wrap().gap(space::M).children(
                list.into_iter()
                    .filter(|e| e.theme.is_ok())
                    .map(|e| tile(e, e.id == t.chosen, cx)),
            )
        };
        let broken: Vec<Div> = custom
            .iter()
            .filter_map(|e| {
                let err = e.theme.as_ref().err()?;
                let file = match &e.source {
                    Source::File(path) => path.file_name()?.to_string_lossy().into_owned(),
                    _ => e.id.clone(),
                };
                Some(kit::note(&format!("{file}: {err}"), true))
            })
            .collect();
        let have_custom = custom.iter().any(|e| e.theme.is_ok());
        card()
            .flex()
            .flex_col()
            .gap(space::M)
            .child(heading("Theme"))
            .children(t.problem().map(|e| kit::note(&e, true)))
            .child(tiles(built_in, cx))
            .child(kit::subhead("Your themes").mx(px(0.)))
            .when(have_custom, |c| c.child(tiles(custom.clone(), cx)))
            .when(!have_custom && broken.is_empty(), |c| {
                c.child(
                    div()
                        .text_size(text::META)
                        .text_color(muted())
                        .child("None yet. Make one below, or ask an agent to."),
                )
            })
            .children(broken)
    }

    fn custom_card(&self, cx: &mut Context<Self>) -> Div {
        let dir = themes::themes_dir();
        let where_ = dir.as_ref().map_or_else(
            || "Holtty cannot tell where your home folder is, so it cannot keep themes.".into(),
            |d| {
                format!(
                    "Themes are JSON files in {}. Holtty shows a theme as soon as its file is saved; README.md \
                     there describes the format.",
                    d.display()
                )
            },
        );
        let open = dir.clone().map(|dir| {
            kit::tool_button("open-themes", Some("folder"), "Open themes folder", false).on_click(
                cx.listener(move |_, _: &ClickEvent, _, cx| {
                    let _ = std::fs::create_dir_all(&dir);
                    cx.open_with_system(&dir);
                }),
            )
        });
        let new = kit::tool_button("new-theme", Some("plus"), "New theme", false)
            .tooltip(kit::tip(
                "Copy the chosen theme into a new file, with every color and style written out",
            ))
            .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                d.themes.new_from_current();
                cx.notify();
            }));
        let prompt = kit::accent_button("agent-prompt", Some("copy"), "Copy prompt for an agent")
            .tooltip(kit::tip(
                "A prompt for Claude Code, Codex or another agent: add what the theme should look like",
            ))
            .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(themes::agent_prompt()));
                d.themes.note = Some((
                    "Copied. Paste it to your agent and say what the theme should look like; it shows up here \
                     as soon as the agent saves it."
                        .into(),
                    false,
                ));
                cx.notify();
            }));
        card()
            .flex()
            .flex_col()
            .gap(space::M)
            .child(heading("Make your own"))
            .child(
                div()
                    .text_size(text::META)
                    .text_color(muted())
                    .child(where_),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(space::S)
                    .child(prompt)
                    .child(new)
                    .children(open),
            )
            .children(
                self.themes
                    .note
                    .as_ref()
                    .map(|(n, error)| kit::note(n, *error)),
            )
    }
}

fn heading(title: &'static str) -> Div {
    div().font_weight(FontWeight::MEDIUM).child(title)
}

/// A theme as a little dashboard window: its canvas gradient, card geometry/material, a mini dot-matrix
/// painted in its actual `dotShape` and data palette, and a mini meter in its `meterStyle`.
fn tile(e: &Entry, chosen: bool, cx: &mut Context<Dashboard>) -> Stateful<Div> {
    let theme = e.theme.as_ref().ok().copied();
    let (pal, pal_dark): (Palette, bool) = theme.map_or((*p(), theme::dark()), |t| {
        let (pal, dark) = t.palette_with_mode(theme::wanted_dark());
        (*pal, dark)
    });
    let card_r = px((pal.style.card_radius * 0.55).clamp(1.0, 10.0));
    let mini_graph = canvas(
        |_, _, _| {},
        move |bounds: Bounds<gpui::Pixels>, _, window, _| {
            const COLS: usize = 12;
            const ROWS: usize = 4;
            const HEIGHTS: [usize; COLS] = [1, 2, 1, 3, 4, 3, 2, 3, 4, 2, 3, 2];
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let pitch_x = w / COLS as f32;
            let pitch_y = h / ROWS as f32;
            let r = (pitch_x.min(pitch_y) * 0.28 * pal.style.dot_scale).clamp(1.3, 3.0);
            let unlit = theme::rgb_to_hsla(pal.dot, (0.14 * pal.dot_gain).min(0.45));
            let shape = pal.style.dot_shape;
            let corner = match shape {
                DotShape::Square => px(0.),
                DotShape::Rounded => px(r * 0.45),
                DotShape::Circle | DotShape::Diamond => px(r),
            };
            let ramp_at = |share: f32| {
                if let Some(custom) = pal.data.cpu {
                    ramp::at(custom, share * 100.0)
                } else {
                    theme::transform_data(ramp::at(ramp::CPU, share * 100.0), &pal, pal_dark)
                }
            };
            for (col, &lit) in HEIGHTS.iter().enumerate() {
                let cx = bounds.origin.x + px((col as f32 + 0.5) * pitch_x);
                for row in 0..ROWS {
                    let cy = bounds.origin.y + px(h - (row as f32 + 0.5) * pitch_y);
                    let col_color = if row < lit {
                        let base = ramp_at((row as f32 + 1.0) / ROWS as f32);
                        let is_spark = (col == 4 && row == 3) || (col == 8 && row == 3);
                        let c = if is_spark {
                            pal.data.spark.map_or_else(
                                || {
                                    if pal_dark {
                                        base.mix_srgb(theme::hsla_to_rgb(pal.fg), 0.7)
                                    } else {
                                        base
                                    }
                                },
                                |sp| base.mix_srgb(sp, 0.65),
                            )
                        } else {
                            base
                        };
                        if is_spark && pal.style.glow > 0.2 {
                            let gr = r * 2.1;
                            let gb = Bounds::new(
                                point(cx - px(gr), cy - px(gr)),
                                size(px(2. * gr), px(2. * gr)),
                            );
                            window.paint_quad(
                                fill(gb, theme::rgb_to_hsla(c, (0.28 * pal.style.glow).min(0.65)))
                                    .corner_radii(px(gr)),
                            );
                        }
                        theme::rgb_to_hsla(c, if row + 1 == lit { 1.0 } else { 0.85 })
                    } else {
                        unlit
                    };
                    if shape == DotShape::Diamond {
                        let arm = r * 1.1;
                        let thick = (r * 0.7).max(1.2);
                        let hb = Bounds::new(
                            point(cx - px(arm), cy - px(thick * 0.5)),
                            size(px(2. * arm), px(thick)),
                        );
                        let vb = Bounds::new(
                            point(cx - px(thick * 0.5), cy - px(arm)),
                            size(px(thick), px(2. * arm)),
                        );
                        window.paint_quad(fill(hb, col_color));
                        window.paint_quad(fill(vb, col_color));
                    } else {
                        let b = Bounds::new(
                            point(cx - px(r), cy - px(r)),
                            size(px(2. * r), px(2. * r)),
                        );
                        window.paint_quad(fill(b, col_color).corner_radii(corner));
                    }
                }
            }
        },
    )
    .w_full()
    .h(px(34.));

    let mini_meter = canvas(
        |_, _, _| {},
        move |bounds: Bounds<gpui::Pixels>, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            match pal.style.meter_style {
                MeterStyle::Bars => {
                    let n = (w / 4.0).floor().max(1.0) as usize;
                    let lit = (n as f32 * 0.62).round() as usize;
                    for i in 0..n {
                        let c = if i < lit { pal.accent } else { pal.track };
                        let b = Bounds::new(
                            point(bounds.origin.x + px(i as f32 * 4.0), bounds.origin.y),
                            size(px(2.8), px(h)),
                        );
                        window.paint_quad(fill(b, c).corner_radii(px(0.5)));
                    }
                }
                MeterStyle::Dots => {
                    let d = h.min(4.5);
                    let pitch = d + 2.0;
                    let n = (w / pitch).floor().max(1.0) as usize;
                    let lit = (n as f32 * 0.62).round() as usize;
                    let r = match pal.style.dot_shape {
                        DotShape::Square => px(0.),
                        DotShape::Rounded => px(1.2),
                        _ => px(d * 0.5),
                    };
                    for i in 0..n {
                        let c = if i < lit { pal.accent } else { pal.track };
                        let b = Bounds::new(
                            point(bounds.origin.x + px(i as f32 * pitch), bounds.origin.y),
                            size(px(d), px(d)),
                        );
                        window.paint_quad(fill(b, c).corner_radii(r));
                    }
                }
                MeterStyle::Solid => {
                    let full = Bounds::new(bounds.origin, size(px(w), px(h)));
                    window.paint_quad(fill(full, pal.track).corner_radii(px(h * 0.5)));
                    let lit = Bounds::new(bounds.origin, size(px(w * 0.62), px(h)));
                    window.paint_quad(fill(lit, pal.accent).corner_radii(px(h * 0.5)));
                }
            }
        },
    )
    .w_full()
    .h(px(4.5));

    let mut mini_card = div()
        .flex_1()
        .flex()
        .flex_col()
        .justify_between()
        .p(px(7.))
        .rounded(card_r)
        .bg(pal.surface)
        .border_1()
        .border_color(if pal.style.card_style == CardStyle::Brutal {
            pal.control
        } else {
            pal.border
        })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().h(px(4.)).w(px(36.)).rounded(px(2.)).bg(pal.fg))
                .child(div().h(px(3.5)).w(px(22.)).rounded(px(2.)).bg(pal.muted)),
        )
        .child(mini_graph)
        .child(mini_meter);

    if pal.style.card_style == CardStyle::Brutal {
        mini_card = mini_card.shadow(vec![BoxShadow {
            color: pal.shadow,
            offset: point(px(2.), px(2.)),
            blur_radius: px(0.),
            spread_radius: px(0.),
        }]);
    } else if pal.style.card_style == CardStyle::Glow {
        mini_card = mini_card.shadow(vec![BoxShadow {
            color: pal.accent.opacity(0.24),
            offset: point(px(0.), px(0.)),
            blur_radius: px(8.),
            spread_radius: px(0.),
        }]);
    }

    let bg = match pal.style.canvas_gradient {
        Some(bot) => linear_gradient(
            180.0,
            linear_color_stop(pal.bg, 0.0),
            linear_color_stop(bot, 1.0),
        ),
        None => pal.bg.into(),
    };

    let accent = theme::live_accent();
    let preview = div()
        .h(px(92.))
        .w_full()
        .p(px(9.))
        .flex()
        .rounded(theme::control_radius())
        .bg(bg)
        .border_2()
        .border_color(if chosen { accent } else { p().border })
        .child(mini_card);
    let hover = p().control;
    let id = e.id.clone();
    let path = match &e.source {
        Source::File(path) => Some(path.display().to_string()),
        _ => None,
    };
    div()
        .id(gpui::ElementId::Name(format!("theme-{}", e.id).into()))
        .w(px(TILE))
        .flex()
        .flex_col()
        .gap(space::S)
        .cursor_pointer()
        .when(!chosen, |el| {
            el.hover(move |s| s.opacity(0.92)).group("tile")
        })
        .when_some(path, |el, path| el.tooltip(kit::tip(path)))
        .child(preview.when(!chosen, |el| {
            el.group_hover("tile", move |s| s.border_color(hover))
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(space::XS)
                .text_size(text::META)
                .text_color(if chosen { p().fg } else { muted() })
                .when(chosen, |el| {
                    el.font_weight(FontWeight::MEDIUM)
                        .child(icon("check", accent).size(theme::ICON_SMALL))
                })
                .child(div().truncate().child(e.name.clone())),
        )
        .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
            d.themes.choose(&id);
            cx.notify();
        }))
}
