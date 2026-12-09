//! The Network page, opened from the Network card: which processes use the network. Each process's download
//! and upload now (over the last 2 seconds) and in all since the page opened, sorted by either. Processes
//! stay on the list once they moved anything, so bursty traffic does not flicker in and out.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{ClickEvent, Context, Div, div, prelude::*, px};
use holtty_core::Snapshot;
use holtty_core::format::{bytes, rate};
use holtty_core::procs::Process;
use holtty_core::usage::{NET_ABOUT, NetUse};

use super::kit::{
    self, card, cell, columns, empty, fg, head, headline, muted, name_cell, row, tool_button,
};
use super::more;
use super::processes::about;
use crate::Dashboard;
use crate::theme::{self, space, text};

const SHOWN: usize = 40;
/// Column widths after the name: download, upload, dots, since opened, actions.
const COLS: [f32; 5] = [80., 80., 84., 88., 96.];

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Sort {
    #[default]
    Now,
    Total,
}

pub struct NetView {
    sort: Sort,
    shown: usize,
}

impl Default for NetView {
    fn default() -> Self {
        NetView {
            sort: Sort::Now,
            shown: SHOWN,
        }
    }
}

impl Dashboard {
    pub(super) fn network_page(&self, snap: &Snapshot, time: f32, cx: &mut Context<Self>) -> Div {
        let view = &self.pages.net;
        let feed = self.pages.feed.as_ref();
        let reading = feed.and_then(|f| f.net.as_ref());
        let by_pid: HashMap<u32, &Process> = feed
            .map(|f| f.list.iter().map(|p| (p.pid, p)).collect())
            .unwrap_or_default();
        // Processes that have quit since they moved something drop off: there is nothing left to name.
        let mut items: Vec<(&NetUse, &Process)> = reading
            .and_then(|r| r.as_ref())
            .map(|list| {
                list.iter()
                    .filter_map(|u| Some((u, *by_pid.get(&u.pid)?)))
                    .collect()
            })
            .unwrap_or_default();
        let total = |u: &NetUse| (u.rx_total + u.tx_total) as f64;
        let now = |u: &NetUse| u.rx + u.tx;
        if view.sort == Sort::Total {
            items.sort_by(|(a, _), (b, _)| total(b).total_cmp(&total(a)));
        }
        let metric = |u: &NetUse| match view.sort {
            Sort::Now => now(u),
            Sort::Total => total(u),
        };
        self.pages.pick.arrange(&mut items, |(u, _)| u.pid);
        let top = items.iter().map(|(u, _)| metric(u)).fold(0.0, f64::max);

        let n = &snap.network;
        let summary = card()
            .child(kit::headed(
                headline(
                    format!("{} down", rate(n.rx_rate)),
                    vec![
                        format!("{} up", rate(n.tx_rate)),
                        n.interface.clone().unwrap_or_default(),
                        format!("{} down and {} up since boot", bytes(n.rx_total as f64), bytes(n.tx_total as f64)),
                    ],
                ),
                if reading.is_some() { div() } else { kit::status("Loading", None, time) },
            ))
            .child(
                div()
                    .mt(space::S)
                    .text_size(text::META)
                    .text_color(muted())
                    .child(format!(
                        "{NET_ABOUT} Now: the last 2 seconds. Since opened: everything since this page opened, \
                         so a process stays listed after it goes quiet."
                    )),
            );

        let sort_button =
            |id: &'static str, label: &'static str, to: Sort, cx: &mut Context<Self>| {
                tool_button(id, None, label, view.sort == to).on_click(cx.listener(
                    move |d, _: &ClickEvent, _, cx| {
                        d.pages.net.sort = to;
                        d.pages.net.shown = SHOWN;
                        d.pages.pick = super::Pick::default();
                        d.pages.arm = None;
                        cx.notify();
                    },
                ))
            };
        let tools = div()
            .flex()
            .items_center()
            .gap(space::XS)
            .mb(space::M)
            .child(sort_button("net-sort-now", "Now", Sort::Now, cx))
            .child(sort_button(
                "net-sort-total",
                "Since opened",
                Sort::Total,
                cx,
            ));

        let shown = items.len().min(view.shown);
        let order: Rc<[u32]> = items.iter().take(shown).map(|(u, _)| u.pid).collect();
        let rows: Vec<_> = items
            .iter()
            .take(shown)
            .map(|(u, p)| {
                let tone = if u.tx > u.rx || (view.sort == Sort::Total && u.tx_total > u.rx_total) {
                    theme::network_mark(true)
                } else {
                    theme::network_mark(false)
                };
                let row = self.traffic_row(u, p, kit::dots_raw(metric(u), top, tone, 6.), cx);
                self.pickable(row, p.pid, &order, cx)
            })
            .collect();
        let mut list = card().child(tools);
        if !items.is_empty() {
            list = list.child(head(&[
                ("Process", 0.),
                ("Down", COLS[0]),
                ("Up", COLS[1]),
                ("", COLS[2]),
                ("Since opened", COLS[3]),
                ("", COLS[4]),
            ]));
        }
        list = list.child(
            div()
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(kit::border())
                .children(rows)
                .when(reading.is_none(), |el| el.child(kit::placeholder_rows(6)))
                .when_some(reading, |el, r| {
                    if r.is_none() {
                        el.child(empty(NET_ABOUT))
                    } else if items.is_empty() {
                        el.child(empty(
                            "No process has used the network since this page opened.",
                        ))
                    } else {
                        el
                    }
                })
                .when(items.len() > shown, |el| {
                    el.child(more(
                        "more-net",
                        items.len() - shown,
                        SHOWN,
                        |d| d.pages.net.shown += SHOWN,
                        cx,
                    ))
                }),
        );
        div().child(summary).children(self.note_line()).child(list)
    }

    /// One process: name, download and upload now, a meter, what it moved since the page opened, its quit
    /// button, then its command line.
    fn traffic_row(
        &self,
        u: &NetUse,
        p: &Process,
        meter: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let speed = |v: f64| if v >= 1.0 { rate(v) } else { "–".into() };
        let quiet = |v: f64| if v >= 1.0 { fg() } else { muted() };
        let main = columns()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(name_cell("cpu", p.name.clone(), fg())),
            )
            .child(cell(COLS[0]).text_color(quiet(u.rx)).child(speed(u.rx)))
            .child(cell(COLS[1]).text_color(quiet(u.tx)).child(speed(u.tx)))
            .child(div().w(px(COLS[2])).flex_shrink_0().child(meter))
            .child(
                cell(COLS[3])
                    .text_size(text::META)
                    .text_color(muted())
                    .child(bytes((u.rx_total + u.tx_total) as f64)),
            )
            .child(cell(COLS[4]).child(self.quit_buttons(p, cx)));
        // What it moved is in the columns; the line under the name says what the process is.
        let mut lines = vec![about(Some(p.pid), &p.cmd)];
        if !p.mine {
            lines.push(div().child(format!("as {}", p.user)));
        }
        row(main, lines)
    }
}
