//! The GPU page, opened from the GPU card: which processes use the GPU, with each one's share of it and the
//! video memory it holds, sorted by either.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{ClickEvent, Context, Div, div, prelude::*, px};
use holtty_core::Snapshot;
use holtty_core::format::bytes;
use holtty_core::procs::Process;
use holtty_core::ramp;
use holtty_core::sampler::Gpu;
use holtty_core::usage::{GPU_ABOUT, GpuUse};

use super::kit::{
    self, VIOLET, card, cell, columns, empty, fg, head, headline, muted, name_cell, row, small,
    tool_button,
};
use super::more;
use super::processes::{about, percent};
use crate::Dashboard;
use crate::theme::{self, space, text};

const SHOWN: usize = 40;
/// Column widths after the name: usage, dots, video memory, GPU, actions.
const COLS: [f32; 5] = [56., 84., 80., 72., 96.];

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Sort {
    #[default]
    Usage,
    Memory,
}

pub struct GpuView {
    sort: Sort,
    shown: usize,
}

impl Default for GpuView {
    fn default() -> Self {
        GpuView {
            sort: Sort::Usage,
            shown: SHOWN,
        }
    }
}

impl Dashboard {
    pub(super) fn gpu_page(&self, snap: &Snapshot, time: f32, cx: &mut Context<Self>) -> Div {
        let view = &self.pages.gpu;
        let feed = self.pages.feed.as_ref();
        let reading = feed.and_then(|f| f.gpu.as_ref());
        let by_pid: HashMap<u32, &Process> = feed
            .map(|f| f.list.iter().map(|p| (p.pid, p)).collect())
            .unwrap_or_default();
        let mut items: Vec<(&GpuUse, &Process)> = reading
            .and_then(|r| r.as_ref())
            .map(|list| {
                list.iter()
                    .filter_map(|u| Some((u, *by_pid.get(&u.pid)?)))
                    .collect()
            })
            .unwrap_or_default();
        if view.sort == Sort::Memory {
            items.sort_by_key(|(u, _)| std::cmp::Reverse(u.memory.unwrap_or(0)));
        }
        let metric = |u: &GpuUse| match view.sort {
            Sort::Usage => u.usage.unwrap_or(0.0) as f64,
            Sort::Memory => u.memory.unwrap_or(0) as f64,
        };
        self.pages.pick.arrange(&mut items, |(u, _)| u.pid);
        let top = items.iter().map(|(u, _)| metric(u)).fold(0.0, f64::max);
        let several = items.iter().any(|(u, _)| !u.device.is_empty());
        let has_memory = items.iter().any(|(u, _)| u.memory.is_some());

        let (main, rest) = match &snap.gpu {
            Some(g) => (
                g.usage
                    .map_or("– GPU".into(), |u| format!("{} GPU", percent(u))),
                vec![
                    g.name.clone(),
                    vram(g),
                    g.temperature.map_or(String::new(), |t| format!("{t:.0}°C")),
                ],
            ),
            None => ("No GPU found".into(), Vec::new()),
        };
        let others: Vec<String> = snap
            .other_gpus
            .iter()
            .map(|g| {
                let usage = g
                    .usage
                    .map_or(String::new(), |u| format!(" · {}", percent(u)));
                format!("Also {}{usage}", g.name)
            })
            .collect();
        let sleeping = snap.gpu.as_ref().is_some_and(|g| g.sleeping);
        let summary = card()
            .child(kit::headed(
                headline(main, rest),
                if reading.is_some() {
                    div()
                } else {
                    kit::status("Loading", None, time)
                },
            ))
            .when(!others.is_empty(), |el| {
                el.child(
                    div()
                        .mt(space::XS)
                        .text_color(muted())
                        .child(others.join(" · ")),
                )
            })
            .child(
                div()
                    .mt(space::S)
                    .text_size(text::META)
                    .text_color(muted())
                    .child(if sleeping {
                        format!("The discrete GPU is asleep, so nothing runs on it. {GPU_ABOUT}")
                    } else {
                        GPU_ABOUT.to_string()
                    }),
            );

        let sort_button =
            |id: &'static str, label: &'static str, to: Sort, cx: &mut Context<Self>| {
                tool_button(id, None, label, view.sort == to).on_click(cx.listener(
                    move |d, _: &ClickEvent, _, cx| {
                        d.pages.gpu.sort = to;
                        d.pages.gpu.shown = SHOWN;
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
            .child(sort_button("gpu-sort-usage", "Usage", Sort::Usage, cx))
            .when(has_memory, |el| {
                el.child(sort_button(
                    "gpu-sort-mem",
                    "Video memory",
                    Sort::Memory,
                    cx,
                ))
            });

        let shown = items.len().min(view.shown);
        let order: Rc<[u32]> = items.iter().take(shown).map(|(u, _)| u.pid).collect();
        let rows: Vec<_> = items
            .iter()
            .take(shown)
            .map(|(u, p)| {
                let tone = match view.sort {
                    Sort::Usage => theme::ramp_color(ramp::GPU, u.usage.unwrap_or(0.0)),
                    Sort::Memory => theme::data(VIOLET),
                };
                let main = columns()
                    .child(div().flex_1().min_w(px(0.)).child(name_cell(
                        "cpu",
                        p.name.clone(),
                        fg(),
                    )))
                    .child(
                        cell(COLS[0])
                            .text_color(match u.usage {
                                Some(v) if v >= 1.0 => {
                                    crate::widgets::color_raw(theme::ramp_color(ramp::GPU, v))
                                }
                                _ => muted(),
                            })
                            .child(u.usage.map_or("–".into(), percent)),
                    )
                    .child(div().w(px(COLS[1])).flex_shrink_0().child(kit::dots_raw(
                        metric(u),
                        top,
                        tone,
                        6.,
                    )))
                    .when(has_memory, |el| {
                        el.child(
                            cell(COLS[2]).child(u.memory.map_or("–".into(), |m| bytes(m as f64))),
                        )
                    })
                    .when(several, |el| el.child(small(COLS[3], u.device.clone())))
                    .child(cell(COLS[4]).child(self.quit_buttons(p, cx)));
                let mut lines = vec![about(Some(p.pid), &p.cmd)];
                if !p.mine {
                    lines.push(div().child(format!("as {}", p.user)));
                }
                self.pickable(row(main, lines), p.pid, &order, cx)
            })
            .collect();
        let mut list = card().child(tools);
        if !items.is_empty() {
            let mut labels = vec![("Process", 0.), ("GPU", COLS[0]), ("", COLS[1])];
            if has_memory {
                labels.push(("Video memory", COLS[2]));
            }
            if several {
                labels.push(("On", COLS[3]));
            }
            labels.push(("", COLS[4]));
            list = list.child(head(&labels));
        }
        list = list.child(
            div()
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(kit::border())
                .children(rows)
                .when(reading.is_none(), |el| el.child(kit::placeholder_rows(4)))
                .when_some(reading, |el, r| {
                    if r.is_none() {
                        el.child(empty(
                            "This system does not tell Holtty which processes use the GPU.",
                        ))
                    } else if items.is_empty() {
                        el.child(empty("No process is using the GPU right now."))
                    } else {
                        el
                    }
                })
                .when(items.len() > shown, |el| {
                    el.child(more(
                        "more-gpu",
                        items.len() - shown,
                        SHOWN,
                        |d| d.pages.gpu.shown += SHOWN,
                        cx,
                    ))
                }),
        );
        div().child(summary).children(self.note_line()).child(list)
    }
}

/// "1.2 GiB of 4.0 GiB video memory", where the GPU has its own.
fn vram(g: &Gpu) -> String {
    match (g.vram_used, g.vram_total) {
        (Some(u), Some(t)) if t > 0 => {
            format!("{} of {} video memory", bytes(u as f64), bytes(t as f64))
        }
        _ => String::new(),
    }
}
