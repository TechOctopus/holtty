//! The Processes page, opened from the CPU card; built like the Memory page. Every process with its share of
//! the CPU (of all cores, like the graph) and the memory it keeps for itself, sorted by either, with a filter
//! you type into. Your own processes can be quit with two clicks and, if they do not quit within 5 seconds,
//! force quit.

use std::rc::Rc;

use gpui::{ClickEvent, Context, Div, IntoElement, div, prelude::*, px};
use holtty_core::format::bytes;
use holtty_core::procs::Process;
use holtty_core::ramp;

use super::kit::{
    self, VIOLET, armed_button, card, cell, columns, empty, fg, head, headline, icon_button, muted,
    name_cell, row, small, tag, tool_button, uptime,
};
use super::more;
use crate::Dashboard;
use crate::icons::icon;
use crate::theme::{self, p, space, text};

pub const SHOWN: usize = 60;
/// Column widths after the name: CPU, dots, memory, age, actions.
pub const COLS: [f32; 5] = [56., 84., 72., 40., 96.];

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Sort {
    #[default]
    Cpu,
    Memory,
}

pub struct ProcView {
    pub sort: Sort,
    pub mine: bool,
    pub filter: String,
    pub shown: usize,
}

impl Default for ProcView {
    fn default() -> Self {
        ProcView {
            sort: Sort::Cpu,
            mine: false,
            filter: String::new(),
            shown: SHOWN,
        }
    }
}

pub fn percent(v: f32) -> String {
    if v >= 10.0 {
        format!("{v:.0}%")
    } else {
        format!("{v:.1}%")
    }
}

impl Dashboard {
    pub(super) fn processes_page(&self, time: f32, cx: &mut Context<Self>) -> Div {
        let view = &self.pages.procs;
        let feed = self.pages.feed.as_ref();
        let list = feed.map_or(&[][..], |f| f.list.as_slice());
        let loaded = feed.is_some_and(|f| f.loaded);
        let cores = self.cores;
        let total: f32 = list.iter().map(|p| p.cpu).sum();
        let threads: u64 = list.iter().map(|p| p.threads as u64).sum();
        let q = view.filter.to_lowercase();
        let mut items: Vec<&Process> = list
            .iter()
            .filter(|p| !view.mine || p.mine)
            .filter(|p| {
                q.is_empty()
                    || p.name.to_lowercase().contains(&q)
                    || p.cmd.to_lowercase().contains(&q)
                    || p.user.to_lowercase().contains(&q)
                    || p.pid.to_string() == q
            })
            .collect();
        match view.sort {
            Sort::Cpu => items.sort_by(|a, b| {
                b.cpu
                    .total_cmp(&a.cpu)
                    .then_with(|| b.memory.cmp(&a.memory))
            }),
            Sort::Memory => items.sort_by_key(|p| std::cmp::Reverse(p.memory)),
        }
        let metric = |p: &Process| match view.sort {
            Sort::Cpu => p.cpu as f64,
            Sort::Memory => p.memory as f64,
        };
        self.pages.pick.arrange(&mut items, |p| p.pid);
        let top_value = items.iter().map(|p| metric(p)).fold(0.0, f64::max);

        let summary = card()
            .child(kit::headed(
                headline(
                    if loaded { format!("{} CPU", percent(total)) } else { "– CPU".into() },
                    vec![
                        if loaded { format!("{} processes", list.len()) } else { String::new() },
                        if threads > 0 { format!("{} threads", kit::group_digits(threads)) } else { String::new() },
                    ],
                ),
                if loaded { div() } else { kit::status("Loading", None, time) },
            ))
            .child(
                div()
                    .mt(space::S)
                    .text_size(text::META)
                    .text_color(muted())
                    .child(format!(
                        "CPU: share of all {cores:.0} cores over the last 2 seconds, so the rows add up to the CPU \
                         graph. Memory: what each process keeps for itself."
                    )),
            );

        let sort_button =
            |id: &'static str, label: &'static str, to: Sort, cx: &mut Context<Self>| {
                tool_button(id, None, label, view.sort == to).on_click(cx.listener(
                    move |d, _: &ClickEvent, _, cx| {
                        d.pages.procs.sort = to;
                        d.pages.procs.shown = SHOWN;
                        d.pages.pick = super::Pick::default();
                        d.pages.arm = None;
                        cx.notify();
                    },
                ))
            };
        let tools = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::S)
            .mb(space::M)
            .child(search(&view.filter, time, cx))
            .child(
                div()
                    .flex()
                    .gap(space::XS)
                    .child(sort_button("sort-cpu", "CPU", Sort::Cpu, cx))
                    .child(sort_button("sort-mem", "Memory", Sort::Memory, cx)),
            )
            .child(
                tool_button("mine", None, "Only mine", view.mine).on_click(cx.listener(
                    |d, _: &ClickEvent, _, cx| {
                        d.pages.procs.mine = !d.pages.procs.mine;
                        d.pages.procs.shown = SHOWN;
                        d.pages.arm = None;
                        cx.notify();
                    },
                )),
            );

        let shown = items.len().min(view.shown);
        let order: Rc<[u32]> = items.iter().take(shown).map(|p| p.pid).collect();
        let rows: Vec<_> = items
            .iter()
            .take(shown)
            .map(|p| {
                let tone = match view.sort {
                    Sort::Memory => theme::data(VIOLET),
                    Sort::Cpu => theme::ramp_color(ramp::CPU, (p.cpu * cores).min(100.0)),
                };
                let row = self.process_row(p, kit::dots_raw(metric(p), top_value, tone, 6.), cx);
                self.pickable(row, p.pid, &order, cx)
            })
            .collect();
        let mut list_card = card().child(tools);
        if !items.is_empty() {
            list_card = list_card.child(head(&[
                ("Name", 0.),
                ("CPU", COLS[0]),
                ("", COLS[1]),
                ("Memory", COLS[2]),
                ("Up", COLS[3]),
                ("", COLS[4]),
            ]));
        }
        list_card = list_card.child(
            div()
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(kit::border())
                .children(rows)
                .when(!loaded, |el| el.child(kit::placeholder_rows(8)))
                .when(loaded && items.is_empty(), |el| {
                    el.child(empty(if q.is_empty() {
                        "No processes to show."
                    } else {
                        "No process matches this filter. Esc clears it."
                    }))
                })
                .when(items.len() > shown, |el| {
                    el.child(more(
                        "more-procs",
                        items.len() - shown,
                        SHOWN,
                        |d| d.pages.procs.shown += SHOWN,
                        cx,
                    ))
                }),
        );
        div()
            .child(summary)
            .children(self.note_line())
            .child(list_card)
    }

    /// One process: name and state, CPU, a meter, memory, age and its quit button, then its command line.
    pub(super) fn process_row(
        &self,
        p: &Process,
        meter: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        let one_core = p.cpu * self.cores;
        let mut name = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap(space::S)
            .child(name_cell(
                "cpu",
                p.name.clone(),
                if p.kernel { muted() } else { fg() },
            ));
        if let Some(state) = p.state {
            name = name.child(tag(state, state == "stopped"));
        }
        let cpu_tone = if one_core >= 1.0 {
            crate::widgets::color_raw(theme::ramp_color(ramp::CPU, one_core.min(100.0)))
        } else {
            fg()
        };
        let main = columns()
            .child(name)
            .child(cell(COLS[0]).text_color(cpu_tone).child(percent(p.cpu)))
            .child(div().w(px(COLS[1])).flex_shrink_0().child(meter))
            .child(cell(COLS[2]).child(if p.kernel {
                String::new()
            } else {
                bytes(p.memory as f64)
            }))
            .child(small(COLS[3], uptime(p.age)))
            .child(
                cell(COLS[4])
                    .gap(space::XXS)
                    .child(self.quit_buttons(p, cx)),
            );
        let mut lines = vec![about(Some(p.pid), &p.cmd)];
        let meta: Vec<String> = [
            if p.mine {
                String::new()
            } else {
                format!("as {}", p.user)
            },
            if p.group_name.is_empty() || p.kernel || p.group_name == p.name {
                String::new()
            } else {
                format!("in {}", p.group_name)
            },
            if p.threads > 1 {
                format!("{} threads", p.threads)
            } else {
                String::new()
            },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect();
        if !meta.is_empty() {
            lines.push(div().child(meta.join(" · ")));
        }
        if let Some(reason) = p.blocked.as_ref().filter(|_| !p.kernel && p.mine) {
            lines.push(div().opacity(0.8).child(reason.clone()));
        }
        row(main, lines)
    }

    /// Quit (two presses), then Force quit if it does not; a dim icon when Holtty will not quit it.
    pub(super) fn quit_buttons(&self, p: &Process, cx: &mut Context<Self>) -> Div {
        let slot = div().flex().items_center().justify_end().gap(space::XXS);
        let key = format!("p:{}:{}", p.pid, p.start);
        if p.blocked.is_some() {
            return slot.child(kit::on_row_hover(icon_button(
                ("blocked", p.pid as usize),
                "power",
                false,
            )));
        }
        if self.quitting(&key) {
            return slot.child(tag("quitting", false));
        }
        let force = self.pages.stuck.contains(&key);
        let press = format!("{}:{key}", if force { "kill" } else { "quit" });
        let is_armed = self.armed(&press);
        let (pid, start, name) = (p.pid, p.start, p.name.clone());
        let on_click = cx.listener(move |d, _: &ClickEvent, _, cx| {
            // The button acts on its own: it does not pick the row it sits in.
            cx.stop_propagation();
            if d.press(&press) {
                let target = d.pages.feed.as_ref().and_then(|f| {
                    f.list
                        .iter()
                        .find(|x| x.pid == pid && x.start == start)
                        .cloned()
                });
                if let Some(t) = target {
                    d.send_quit(name.clone(), format!("p:{pid}:{start}"), vec![t], force);
                }
            }
            cx.notify();
        });
        let id = (if force { "kill" } else { "quit" }, pid as usize);
        let button = if is_armed {
            armed_button(
                id,
                None,
                format!("{} {pid}?", if force { "Force quit" } else { "Quit" }),
            )
        } else if force {
            tool_button(id, None, "Force quit", false).text_color(kit::error_fg())
        } else {
            kit::on_row_hover(icon_button(id, "power", true))
        };
        slot.child(button.on_click(on_click))
    }
}

/// "1234 node server.js": the number bold, the command cut to fit.
pub fn about(pid: Option<u32>, text: &str) -> Div {
    div()
        .flex()
        .gap(space::XS)
        .min_w(px(0.))
        .when_some(pid, |el, pid| {
            el.child(
                div()
                    .flex_shrink_0()
                    .text_color(fg())
                    .child(pid.to_string()),
            )
        })
        .child(div().min_w(px(0.)).truncate().child(text.to_string()))
}

/// The filter box. GPUI has no text field, so the page takes the keys typed while it is open.
fn search(filter: &str, time: f32, cx: &mut Context<Dashboard>) -> impl IntoElement {
    let caret_on = theme::still() || (time * 1.6).fract() < 0.6;
    let t = p();
    div()
        .flex()
        .flex_1()
        .min_w(px(240.))
        .items_center()
        .gap(space::S)
        .h(theme::FIELD)
        .px(px(10.))
        .rounded(theme::control_radius())
        .border_1()
        .border_color(if filter.is_empty() {
            t.control
        } else {
            t.accent
        })
        .bg(t.control_bg)
        .child(icon("search", p().faint))
        .child(if filter.is_empty() {
            div()
                .flex()
                .items_center()
                .flex_1()
                .text_color(p().faint)
                .child(caret(caret_on))
                .child("Type to filter by name, command, PID or user")
        } else {
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w(px(0.))
                .child(div().truncate().child(filter.to_string()))
                .child(caret(caret_on))
        })
        .when(!filter.is_empty(), |el| {
            el.child(
                icon_button("clear-filter", "close", true)
                    .size(px(22.))
                    .mr(px(-6.))
                    .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                        d.pages.procs.filter.clear();
                        cx.notify();
                    })),
            )
        })
}

fn caret(on: bool) -> Div {
    div()
        .w(px(1.))
        .h(px(15.))
        .mr(px(1.))
        .flex_shrink_0()
        .bg(if on { fg() } else { gpui::transparent_black() })
}
