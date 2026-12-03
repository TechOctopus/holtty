//! The About page, opened from the title bar: which version this is, and its updates: whether a newer one is
//! out, installing it, restarting into it, and whether updates install themselves.

use std::sync::{Arc, LazyLock};

use gpui::{ClickEvent, Context, Div, FontWeight, Image, ImageFormat, div, img, prelude::*, px};

use super::kit::{self, card, muted};
use crate::Dashboard;
use crate::theme::{space, text};
use crate::update::{REPO, Status, VERSION};

static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../../assets/icon/png/128.png").to_vec(),
    ))
});

impl Dashboard {
    pub(super) fn about_page(&self, cx: &mut Context<Self>) -> Div {
        let name =
            div()
                .flex()
                .flex_col()
                .gap(space::XS)
                .flex_1()
                .min_w(px(0.))
                .child(
                    div()
                        .text_size(text::DISPLAY_COMPACT)
                        .line_height(text::DISPLAY_COMPACT_LINE)
                        .child("Holtty"),
                )
                .child(
                    div()
                        .text_color(muted())
                        .child(format!("Version {VERSION}")),
                )
                .child(div().text_size(text::META).text_color(muted()).child(
                    "CPU, memory, GPU, temperature, storage and network as dot-matrix graphs.",
                ));
        let head = card()
            .flex()
            .items_center()
            .gap(space::L)
            .child(img(ICON.clone()).size(px(64.)).flex_shrink_0())
            .child(name);
        let links = div()
            .flex()
            .flex_wrap()
            .gap(space::S)
            .child(link("source", "Source on GitHub", REPO.to_string(), cx))
            .child(link(
                "releases",
                "All releases",
                format!("{REPO}/releases"),
                cx,
            ));
        div().child(head).child(self.updates(cx)).child(links)
    }

    /// The Updates card: where things stand, the one thing to do next, and the automatic switch.
    fn updates(&self, cx: &mut Context<Self>) -> Div {
        let u = &self.updater;
        let state = match &u.status {
            Status::Off => kit::aside(
                "info",
                "This copy was built from source, so it does not update itself. Releases from GitHub do.",
            ),
            Status::Idle => kit::aside(
                "info",
                "Holtty looks for a new version once it has started, then every six hours.",
            ),
            Status::Checking => busy("Looking for a new version…"),
            Status::Current => {
                kit::note(&format!("Holtty {VERSION} is the newest version."), false)
            }
            Status::Available(v) => kit::aside("download", &format!("Holtty {v} is out.")),
            Status::Installing(v, k) => busy(&format!("Downloading Holtty {v}… {:.0}%", k * 100.)),
            Status::Ready(v) => kit::note(
                &format!(
                    "Holtty {v} is installed. It starts the next time Holtty opens, or restart now."
                ),
                false,
            ),
            Status::Failed(e) => kit::note(e, true),
        };
        let action = match &u.status {
            Status::Idle | Status::Current | Status::Failed(_) => Some(
                kit::tool_button("check-updates", Some("refresh"), "Check for updates", false)
                    .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                        d.updater.check();
                        cx.notify();
                    })),
            ),
            Status::Available(v) => Some(
                kit::accent(kit::tool_button(
                    "install-update",
                    Some("download"),
                    format!("Install {v}"),
                    false,
                ))
                .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                    d.updater.install();
                    cx.notify();
                })),
            ),
            Status::Ready(_) => Some(
                kit::accent(kit::tool_button(
                    "restart",
                    Some("refresh"),
                    "Restart to update",
                    false,
                ))
                .on_click(cx.listener(|d, _: &ClickEvent, _, cx| d.restart(cx))),
            ),
            Status::Off | Status::Checking | Status::Installing(..) => None,
        };
        let notes = match &u.status {
            Status::Available(v) | Status::Ready(v) => Some(link(
                "notes",
                "What's new",
                format!("{REPO}/releases/tag/v{v}"),
                cx,
            )),
            _ => None,
        };
        let auto = (u.status != Status::Off).then(|| {
            let on = u.auto;
            div()
                .flex()
                .flex_col()
                .gap(space::XS)
                .pt(space::M)
                .border_t_1()
                .border_color(kit::border())
                .child(
                    div().flex().child(
                        kit::tool_button(
                            "auto-update",
                            on.then_some("check"),
                            "Install updates automatically",
                            on,
                        )
                        .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
                            d.updater.set_auto(!on);
                            cx.notify();
                        })),
                    ),
                )
                .child(div().text_size(text::META).text_color(muted()).child(if on {
                    "New versions download in the background and start the next time Holtty opens."
                } else {
                    "Holtty says when a new version is out and installs it when you ask."
                }))
        });
        card()
            .flex()
            .flex_col()
            .gap(space::M)
            .child(div().font_weight(FontWeight::MEDIUM).child("Updates"))
            .child(state)
            .when(action.is_some() || notes.is_some(), |c| {
                c.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(space::S)
                        .children(action)
                        .children(notes),
                )
            })
            .children(auto)
    }
}

/// Something under way: a spinner and what it is.
fn busy(what: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(space::S)
        .text_size(text::META)
        .child(kit::spinner())
        .child(div().flex_1().min_w(px(0.)).child(what.to_string()))
}

/// A button that opens a page of the project in the browser.
fn link(
    id: &'static str,
    label: &'static str,
    url: String,
    cx: &mut Context<Dashboard>,
) -> gpui::Stateful<Div> {
    kit::tool_button(id, None, label, false).on_click(cx.listener(
        move |_, _: &ClickEvent, _, cx| {
            cx.open_url(&url);
        },
    ))
}
