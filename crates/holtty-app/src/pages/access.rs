//! Full Disk Access on a Mac: the dialog that asks for it, and the line on the Disk page that says it is off.
//!
//! The dialog comes up by itself once, on the first start without access. After that it opens only from the
//! Disk page: once the user has answered (or access was on at some point), Holtty does not ask again at
//! start, so a lost grant never greets them with the same question.

use gpui::{
    Animation, AnimationExt, BoxShadow, ClickEvent, Context, Div, FontWeight, Hsla, Stateful, div,
    ease_out_quint, img, point, prelude::*, px,
};

use super::about::ICON;
use super::kit;
use crate::Dashboard;
use crate::icons::icon;
use crate::theme::{self, p, space, text};

/// How wide the dialog is.
const WIDTH: f32 = 460.;

/// Where the dialog stands.
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Ask {
    /// Not shown.
    #[default]
    No,
    /// Shown.
    Open,
    /// Shown, and System Settings was opened from it: waiting for the switch to be turned on.
    Waiting,
}

impl Dashboard {
    /// Whether the Full Disk Access dialog is up.
    pub fn asking(&self) -> bool {
        self.ask != Ask::No && self.pages.disk.limited()
    }

    /// Open the dialog (from the Disk page).
    pub fn ask_access(&mut self) {
        self.ask = Ask::Open;
    }

    /// "Not now", Esc or a click beside it: close it, and do not bring it up at start again.
    pub fn dismiss_access(&mut self) {
        self.ask = Ask::No;
        crate::mark_welcomed();
    }

    /// "Open System Settings": the Full Disk Access list, and wait for Holtty to be turned on in it.
    pub fn open_access_settings(&mut self, cx: &mut gpui::App) {
        cx.open_url(holtty_core::access::SETTINGS_URL);
        self.ask = Ask::Waiting;
        crate::mark_welcomed();
    }

    /// Called on every tick: once access is on, the dialog has nothing left to ask.
    pub fn follow_access(&mut self) -> bool {
        if self.pages.disk.granted() && self.ask != Ask::No {
            self.ask = Ask::No;
            crate::mark_welcomed();
            return true;
        }
        false
    }

    /// The dialog over everything else, while it is up.
    pub fn access_dialog(&self, cx: &mut Context<Self>) -> Option<Div> {
        if !self.asking() {
            return None;
        }
        let t = p();
        let waiting = self.ask == Ask::Waiting;

        // Holtty's icon with a lock on its corner, like macOS's own permission prompts.
        let badge = div()
            .absolute()
            .right(px(-6.))
            .bottom(px(-4.))
            .size(px(26.))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(t.accent)
            .border_2()
            .border_color(t.raised)
            .child(icon("lock", gpui::white()).size(px(13.)));
        let mark = div()
            .relative()
            .size(px(64.))
            .child(img(ICON.clone()).size(px(64.)))
            .child(badge);

        let head = div()
            .flex()
            .flex_col()
            .items_center()
            .gap(space::S)
            .px(space::XL)
            .pt(px(28.))
            .child(mark)
            .child(
                div()
                    .mt(space::S)
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.fg)
                    .child("Let Holtty see your whole disk"),
            )
            .child(
                div()
                    .text_center()
                    .text_color(t.muted)
                    .line_height(px(19.))
                    .child(
                        "macOS keeps Desktop, Documents, Downloads, iCloud Drive and other apps' data \
                         from Holtty until you give it Full Disk Access. Until then, the Disk page \
                         leaves those folders out.",
                    ),
            );

        let toggle = div()
            .flex()
            .items_center()
            .justify_end()
            .w(px(28.))
            .h(px(16.))
            .p(px(2.))
            .rounded_full()
            .bg(t.accent)
            .child(div().size(px(12.)).rounded_full().bg(gpui::white()));
        // A small picture of the line to look for in System Settings.
        let row = div()
            .mt(space::XS)
            .flex()
            .items_center()
            .gap(space::S)
            .px(space::S)
            .py(px(6.))
            .rounded(theme::control_radius())
            .border_1()
            .border_color(t.border)
            .bg(t.raised)
            .child(img(ICON.clone()).size(px(18.)))
            .child(div().flex_1().text_color(t.fg).child("Holtty"))
            .child(toggle);
        let steps = div()
            .mx(space::XL)
            .mt(space::XL)
            .flex()
            .flex_col()
            .gap(space::M)
            .p(space::L)
            .rounded(theme::surface_radius())
            .border_1()
            .border_color(t.border)
            .bg(t.bg)
            .child(step(
                1,
                "Open System Settings",
                div().child("Privacy & Security \u{203a} Full Disk Access"),
            ))
            .child(step(
                2,
                "Turn Holtty on",
                div().flex().flex_col().gap(space::XS).child(row).child(
                    div().text_color(t.faint).child(
                        "On already? Select it, remove it with \u{2212} and add it back with +.",
                    ),
                ),
            ))
            .child(step(
                3,
                "Choose Quit & Reopen",
                div().child("Holtty opens again and measures every folder."),
            ));

        let privacy = div()
            .mx(space::XL)
            .mt(space::M)
            .flex()
            .items_center()
            .justify_center()
            .gap(space::S)
            .text_size(text::META)
            .text_color(t.muted)
            .child(icon("check", t.success_fg).size(theme::ICON_SMALL))
            .child("Holtty only adds up sizes. Nothing leaves your Mac.");

        let status = waiting.then(|| {
            div()
                .flex()
                .items_center()
                .gap(space::S)
                .text_size(text::META)
                .text_color(t.muted)
                .child(kit::spinner())
                .child("Waiting for access\u{2026}")
        });
        let later = secondary("access-later", "Not now").on_click(cx.listener(
            |d, _: &ClickEvent, _, cx| {
                d.dismiss_access();
                cx.notify();
            },
        ));
        let open = primary(
            "access-open",
            if waiting {
                "Open Again"
            } else {
                "Open System Settings"
            },
        )
        .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
            d.open_access_settings(cx);
            cx.notify();
        }));
        let foot = div()
            .mt(space::XL)
            .flex()
            .items_center()
            .gap(space::S)
            .px(space::XL)
            .py(space::L)
            .border_t_1()
            .border_color(t.border)
            .child(div().flex_1().children(status))
            .child(later)
            .child(open);

        let panel = div()
            .id("access")
            .occlude()
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(14.))
            .border_1()
            .border_color(t.control)
            .bg(t.raised)
            .shadow(vec![
                BoxShadow {
                    color: t.shadow,
                    offset: point(px(0.), px(28.)),
                    blur_radius: px(72.),
                    spread_radius: px(-16.),
                },
                BoxShadow {
                    color: t.shadow.opacity(0.4),
                    offset: point(px(0.), px(2.)),
                    blur_radius: px(6.),
                    spread_radius: px(0.),
                },
            ])
            .text_size(text::UI)
            .child(head)
            .child(steps)
            .child(privacy)
            .child(foot);
        let backdrop = div()
            .id("access-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(t.scrim)
            .occlude()
            .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                d.dismiss_access();
                cx.notify();
            }));

        let (backdrop, panel) = if theme::still() {
            (backdrop.into_any_element(), panel.into_any_element())
        } else {
            let ease = || {
                Animation::new(std::time::Duration::from_millis(220)).with_easing(ease_out_quint())
            };
            (
                backdrop
                    .with_animation("access-scrim", ease(), |el, k| el.opacity(k))
                    .into_any_element(),
                // Rises a few pixels as it fades in.
                panel
                    .with_animation("access-in", ease(), |el, k| {
                        el.opacity(k).mt(px(12. * (1. - k)))
                    })
                    .into_any_element(),
            )
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(backdrop)
                .child(panel),
        )
    }
}

/// A numbered step: its number in a ring, what to do, and below it where or how.
fn step(n: usize, title: &'static str, detail: Div) -> Div {
    let t = p();
    div()
        .flex()
        .items_start()
        .gap(space::M)
        .child(
            div()
                .flex_shrink_0()
                .size(px(22.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(t.accent.opacity(0.5))
                .bg(t.accent.opacity(0.12))
                .text_size(text::MICRO)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.accent)
                .child(n.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .pt(px(2.))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.fg)
                        .child(title),
                )
                .child(detail.text_size(text::META).text_color(t.muted)),
        )
}

/// The dialog's main button: filled with the accent.
fn primary(id: &'static str, label: &'static str) -> Stateful<Div> {
    let tone = p().accent;
    button(id, label)
        .bg(tone)
        .text_color(gpui::white())
        .hover(move |s| s.bg(shade(tone, 0.06)))
        .active(move |s| s.bg(shade(tone, 0.12)))
}

/// The dialog's other button.
fn secondary(id: &'static str, label: &'static str) -> Stateful<Div> {
    let t = p();
    let (hover, down) = (t.hover, t.pressed);
    button(id, label)
        .border_1()
        .border_color(t.control)
        .bg(t.control_bg)
        .text_color(t.fg)
        .hover(move |s| s.bg(hover))
        .active(move |s| s.bg(down))
}

fn button(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(theme::FIELD)
        .px(space::L)
        .rounded(theme::control_radius())
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .cursor_pointer()
        .child(label)
}

/// `c` a little darker.
fn shade(c: Hsla, by: f32) -> Hsla {
    Hsla {
        l: (c.l - by).max(0.),
        ..c
    }
}

/// On the Disk page while access is off: what is left out, and a button to the dialog.
pub fn banner(cx: &mut Context<Dashboard>) -> Div {
    let t = p();
    let give = kit::accent_button("disk-access", Some("lock"), "Give Full Disk Access\u{2026}")
        .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
            d.ask_access();
            cx.notify();
        }));
    div()
        .flex()
        .items_center()
        .gap(space::M)
        .p(space::M)
        .pl(space::M)
        .rounded(theme::control_radius())
        .border_1()
        .border_color(t.accent.opacity(0.3))
        .bg(t.accent.opacity(0.06))
        .child(icon("lock", t.accent).size(theme::ICON_SMALL))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_size(text::META)
                .text_color(t.muted)
                .child(
                    "Desktop, Documents, Downloads, iCloud Drive and other apps' data are left out: \
                     macOS keeps them from Holtty until it has Full Disk Access.",
                ),
        )
        .child(give)
}
