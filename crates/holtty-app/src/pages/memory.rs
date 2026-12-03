//! The Memory page, opened from the Memory card; built like the Disk page. A dot bar of the RAM by what holds
//! it and one of swap, the categories, and a browser: your apps grouped by service, scope, session or
//! container (open one for its processes), system services, files in RAM disks such as /tmp, the kernel and
//! the cache. Your apps can be quit with two clicks.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use gpui::{ClickEvent, Context, Div, MouseMoveEvent, div, prelude::*, px};
use holtty_core::Snapshot;
use holtty_core::du::{self, Entry, Progress, Tree};
use holtty_core::format::bytes;
use holtty_core::procs::{
    Group, Process, RAM_APPS, RAM_CATEGORIES, RAM_FILES, RAM_KERNEL, RAM_SYSTEM, Ram,
};
use holtty_core::ramp::Rgb;
use holtty_core::storage::{self, Usage};

use super::kit::{
    self, SUCCESS, WARNING, armed, card, cell, columns, dots, empty, fg, head, headline,
    icon_button, muted, name_cell, rich, row, selected, small, subhead, swatch, tag, tool_button,
    uptime, warning_fg,
};
use super::more;
use super::processes::about;
use crate::Dashboard;
use crate::dots::{Bar, Piece, Probe};
use crate::theme::{self, space, text};
use crate::widgets::color;

const SHOWN: usize = 40;
/// Column widths after the name: RAM, dots, share, swap, age, actions.
const COLS: [f32; 6] = [72., 84., 36., 72., 40., 66.];
/// The Categories card's width beside the list.
const SIDE: f32 = 380.;
/// The least the list needs beside the categories: a readable name, the columns and the card's padding.
const BROWSER_MIN: f32 = 640.;
const MIB: u64 = 1024 * 1024;

/// The RAM disks (/tmp, /dev/shm, your runtime folder) measured, for Files in RAM.
struct RamDisks {
    running: Option<Receiver<Vec<(PathBuf, Tree)>>>,
    trees: Vec<(PathBuf, Rc<Tree>)>,
    at: Instant,
}

pub struct MemView {
    category: usize,
    /// The app (group id) opened in Your apps or System.
    open: Option<String>,
    /// Folders opened in Files in RAM: the disk, then the folders.
    files: Vec<(usize, usize)>,
    flagged: bool,
    shown: usize,
    hover: Option<usize>,
    probe: Probe,
    swap_probe: Probe,
    disks: Option<RamDisks>,
    ages: HashMap<PathBuf, Option<Usage>>,
}

impl Default for MemView {
    fn default() -> Self {
        MemView {
            category: RAM_APPS,
            open: None,
            files: Vec::new(),
            flagged: false,
            shown: SHOWN,
            hover: None,
            probe: Probe::default(),
            swap_probe: Probe::default(),
            disks: None,
            ages: HashMap::new(),
        }
    }
}

impl MemView {
    pub fn opened(&mut self) {
        self.hover = None;
        let stale = self
            .disks
            .as_ref()
            .is_none_or(|d| d.running.is_none() && d.at.elapsed() > Duration::from_secs(20));
        if stale && cfg!(target_os = "linux") {
            self.measure_disks();
        }
    }

    fn measure_disks(&mut self) {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("holtty-ramdisks".into())
            .spawn(move || {
                let trees = ram_disks()
                    .into_iter()
                    .filter_map(|root| du::scan(&root, &Progress::default()).map(|t| (root, t)))
                    .collect();
                let _ = tx.send(trees);
            })
            .expect("ram disk thread");
        let trees = self.disks.take().map(|d| d.trees).unwrap_or_default();
        self.files.clear();
        self.disks = Some(RamDisks {
            running: Some(rx),
            trees,
            at: Instant::now(),
        });
    }

    pub fn poll(&mut self) -> bool {
        let mut fresh = false;
        if let Some(d) = &mut self.disks
            && let Some(rx) = &d.running
        {
            match rx.try_recv() {
                Ok(trees) => {
                    d.trees = trees.into_iter().map(|(p, t)| (p, Rc::new(t))).collect();
                    d.running = None;
                    d.at = Instant::now();
                    self.files.clear();
                    fresh = true;
                }
                Err(TryRecvError::Disconnected) => d.running = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        // When the files on screen were last changed or opened.
        if self.category == RAM_FILES {
            let paths: Vec<PathBuf> = self
                .file_rows()
                .into_iter()
                .take(self.shown)
                .map(|r| r.path)
                .collect();
            for p in paths {
                if let std::collections::hash_map::Entry::Vacant(e) = self.ages.entry(p) {
                    let u = storage::usage(e.key());
                    e.insert(u);
                    fresh = true;
                }
            }
        }
        fresh
    }

    /// One level up; false at the top.
    pub fn up(&mut self) -> bool {
        self.shown = SHOWN;
        self.open.take().is_some() || self.files.pop().is_some()
    }

    fn select(&mut self, category: usize) {
        self.category = category;
        self.open = None;
        self.files.clear();
        self.flagged = false;
        self.shown = SHOWN;
    }

    /// What is in the RAM disks at the place on screen, biggest first.
    fn file_rows(&self) -> Vec<FileRow> {
        let Some(d) = &self.disks else {
            return Vec::new();
        };
        match self.files.last() {
            None => {
                let mut v: Vec<FileRow> = d
                    .trees
                    .iter()
                    .enumerate()
                    .map(|(i, (root, t))| FileRow {
                        path: root.clone(),
                        size: t.nodes[Tree::ROOT].size,
                        open: Some((i, Tree::ROOT)),
                        count: 0,
                    })
                    .collect();
                v.sort_by_key(|r| std::cmp::Reverse(r.size));
                v
            }
            Some(&(disk, node)) => {
                let Some((_, tree)) = d.trees.get(disk) else {
                    return Vec::new();
                };
                let here = tree.path(node);
                tree.entries(node)
                    .into_iter()
                    .map(|(e, size)| match e {
                        Entry::Dir(i) => FileRow {
                            path: here.join(&tree.nodes[i].name),
                            size,
                            open: Some((disk, i)),
                            count: 0,
                        },
                        Entry::File(name, _) => FileRow {
                            path: here.join(name),
                            size,
                            open: None,
                            count: 0,
                        },
                        Entry::Rest { count, .. } => FileRow {
                            path: here.clone(),
                            size,
                            open: None,
                            count,
                        },
                    })
                    .collect()
            }
        }
    }
}

struct FileRow {
    path: PathBuf,
    size: u64,
    open: Option<(usize, usize)>,
    /// For the smaller files of a folder, summed: how many.
    count: u64,
}

/// The RAM disks worth showing: /tmp, /dev/shm and your runtime folder, when they are tmpfs.
fn ram_disks() -> Vec<PathBuf> {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    #[cfg(unix)]
    let uid = {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata("/proc/self").map_or(0, |m| m.uid())
    };
    #[cfg(not(unix))]
    let uid = 0;
    let allowed = [
        "/tmp".to_string(),
        "/dev/shm".into(),
        format!("/run/user/{uid}"),
    ];
    let mut out: Vec<PathBuf> = Vec::new();
    for line in mounts.lines() {
        let f: Vec<&str> = line.split(' ').collect();
        if f.len() > 2 && f[2] == "tmpfs" && allowed.iter().any(|a| a == f[1]) {
            let p = PathBuf::from(f[1]);
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Mostly in swap: worth a look, it is slow to wake up.
fn swapped(memory: u64, swap: u64) -> Option<String> {
    (swap > (64 * MIB).max(memory)).then(|| {
        format!(
            "Mostly in swap: {} swapped out, {} in RAM, so it is slow to wake up.",
            bytes(swap as f64),
            bytes(memory as f64)
        )
    })
}

fn pressure_text(v: f32) -> String {
    if v < 1.0 {
        "Live · no memory pressure".into()
    } else if v < 10.0 {
        format!("Live · light memory pressure ({v:.1}%)")
    } else {
        format!("Live · apps wait for memory {v:.0}% of the time")
    }
}

impl Dashboard {
    pub(super) fn memory_page(
        &self,
        _snap: &Snapshot,
        time: f32,
        width: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let feed = self.pages.feed.as_ref();
        let Some(ram) = feed.and_then(|f| f.ram.as_ref()) else {
            // The page's shape while the first reading comes in, so it fills in without moving.
            return div()
                .flex()
                .flex_col()
                .gap(space::M)
                .child(card().child(kit::headed(
                    headline("– used", Vec::new()),
                    kit::status("Loading", None, time),
                )))
                .child(card().child(kit::placeholder_rows(8)));
        };
        let groups = feed.map_or(&[][..], |f| f.groups.as_slice());
        let v = &self.pages.mem;
        // Categories beside the list, or above it when the window is too narrow for both.
        let wide = width >= SIDE + f32::from(space::M) + BROWSER_MIN;
        div()
            .child(self.memory_summary(ram, time, cx))
            .children(self.note_line())
            .child(
                div()
                    .flex()
                    .when(wide, |el| el.items_start())
                    .when(!wide, |el| el.flex_col())
                    .gap(space::M)
                    .child(self.memory_categories(ram, wide, cx))
                    .child(self.memory_browser(ram, groups, v, cx)),
            )
    }

    fn memory_summary(&self, ram: &Ram, time: f32, cx: &mut Context<Self>) -> Div {
        let v = &self.pages.mem;
        let warn = ram.pressure.is_some_and(|p| p >= 10.0);
        let pieces = |field: &[u64; 5]| -> Vec<Piece> {
            RAM_CATEGORIES
                .iter()
                .enumerate()
                .map(|(i, c)| Piece {
                    id: i,
                    color: c.color,
                    size: field[i] as f64,
                })
                .collect()
        };
        let ram_pieces = pieces(&ram.sizes);
        let swap_pieces = pieces(&ram.swap);
        let swap_share = (100 * ram.swap_used)
            .checked_div(ram.swap_total)
            .unwrap_or(0) as u32;
        let swap_text = if ram.swap_total == 0 {
            "No swap".to_string()
        } else {
            format!(
                "{} of {}{}",
                bytes(ram.swap_used as f64),
                bytes(ram.swap_total as f64),
                if swap_share >= 95 {
                    " · full".to_string()
                } else {
                    format!(" · {swap_share}%")
                }
            )
        };
        let caption = v.hover.map(|h| {
            let c = &RAM_CATEGORIES[h];
            let mut t = format!(
                "{} · {} in RAM ({})",
                c.name,
                bytes(ram.sizes[h] as f64),
                kit::share(ram.sizes[h] as f64, ram.total as f64)
            );
            if ram.swap[h] > 0 {
                t.push_str(&format!(" · {} in swap", bytes(ram.swap[h] as f64)));
            }
            t
        });
        let bar = |id: &'static str,
                   pieces: Vec<Piece>,
                   total: u64,
                   rows: usize,
                   probe: Probe,
                   seed: i64,
                   cx: &mut Context<Self>| {
            let (p1, p2) = (pieces.clone(), probe.clone());
            div()
                .id(id)
                .cursor_pointer()
                .on_mouse_move(cx.listener(move |d, ev: &MouseMoveEvent, _, cx| {
                    let h = Bar::at(&p2, &p1, total as f64, ev.position);
                    if d.pages.mem.hover != h {
                        d.pages.mem.hover = h;
                        cx.notify();
                    }
                }))
                .on_hover(cx.listener(|d, on: &bool, _, cx| {
                    if !on {
                        d.pages.mem.hover = None;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                    if let Some(h) = d.pages.mem.hover {
                        d.pages.mem.select(h);
                        cx.notify();
                    }
                }))
                .child(
                    Bar {
                        pieces,
                        total: total.max(1) as f64,
                        rows,
                        hover: self.pages.mem.hover,
                        lead: false,
                        seed,
                        time,
                        probe,
                    }
                    .element(),
                )
        };
        card()
            .child(kit::headed(
                headline(
                    format!("{} used", bytes(ram.used as f64)),
                    vec![
                        format!("of {}", bytes(ram.total as f64)),
                        format!("{} available", bytes(ram.available as f64)),
                        format!("{} in use", kit::share(ram.used as f64, ram.total as f64)),
                    ],
                ),
                match ram.pressure {
                    Some(p) => kit::status(
                        pressure_text(p),
                        Some(if warn { WARNING } else { SUCCESS }),
                        time,
                    ),
                    None => div(),
                },
            ))
            .child(div().mt(space::M).child(bar(
                "ram-bar",
                ram_pieces,
                ram.total,
                7,
                v.probe.clone(),
                0,
                cx,
            )))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .mt(space::S)
                    .text_size(text::MICRO)
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(muted())
                    .child("Swap")
                    .child(
                        div()
                            .when(swap_share >= 95, |el| el.text_color(warning_fg()))
                            .child(swap_text),
                    ),
            )
            .child(div().mt(space::XXS).child(bar(
                "swap-bar",
                swap_pieces,
                ram.swap_total,
                3,
                v.swap_probe.clone(),
                311,
                cx,
            )))
            .child(
                div()
                    .min_h(px(18.))
                    .text_size(text::META)
                    .child(caption.unwrap_or_default()),
            )
    }

    fn memory_categories(&self, ram: &Ram, wide: bool, cx: &mut Context<Self>) -> Div {
        let v = &self.pages.mem;
        let biggest = ram.sizes.iter().copied().max().unwrap_or(1).max(1) as f64;
        let rows = RAM_CATEGORIES.iter().enumerate().map(|(i, c)| {
            let on = i == v.category;
            div()
                .id(("mem-cat", i))
                .flex()
                .items_center()
                .gap(space::S)
                .h(px(32.))
                .px(space::S)
                .rounded(theme::RADIUS)
                .cursor_pointer()
                .text_color(if on { fg() } else { muted() })
                .when(on, |el| {
                    el.bg(selected()).font_weight(gpui::FontWeight::MEDIUM)
                })
                .hover(|s| s.bg(kit::selected()))
                .on_hover(cx.listener(move |d, over: &bool, _, cx| {
                    let h = over.then_some(i);
                    if d.pages.mem.hover != h {
                        d.pages.mem.hover = h;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
                    d.pages.mem.select(i);
                    cx.notify();
                }))
                .child(swatch(c.color))
                .child(div().flex_1().min_w(px(0.)).truncate().child(c.name))
                .child(cell(70.).text_color(fg()).child(bytes(ram.sizes[i] as f64)))
                .child(small(
                    64.,
                    if ram.swap[i] > 0 {
                        bytes(ram.swap[i] as f64)
                    } else {
                        String::new()
                    },
                ))
                .child(dots(ram.sizes[i] as f64, biggest, c.color, 5.))
        });
        card()
            .when(wide, |el| el.w(px(SIDE)).flex_shrink_0())
            .px(space::S)
            .py(space::M)
            .child(
                div()
                    .flex()
                    .gap(space::S)
                    .pl(px(18.))
                    .pr(space::S)
                    .child(subhead("Categories").flex_1())
                    .child(cell(70.).child(subhead("RAM").mx(px(0.))))
                    .child(cell(64.).child(subhead("Swap").mx(px(0.))))
                    .child(div().w(px(70.))),
            )
            .child(div().flex().flex_col().gap(px(1.)).children(rows))
            .child(
                div()
                    .mt(space::M)
                    .mx(space::S)
                    .text_size(text::MICRO)
                    .text_color(muted())
                    .child(format!(
                        "{} completely unused. Cache counts as available too: the system hands it to apps when \
                         they need it.",
                        bytes(ram.free as f64)
                    )),
            )
    }

    fn memory_browser(
        &self,
        ram: &Ram,
        groups: &[Group],
        v: &MemView,
        cx: &mut Context<Self>,
    ) -> Div {
        let cat = &RAM_CATEGORIES[v.category];
        let group = v
            .open
            .as_ref()
            .and_then(|id| groups.iter().find(|g| g.id == *id));
        let files = v.category == RAM_FILES;
        // The place on screen and its size.
        let (place_ram, place_swap) = match (group, v.files.last()) {
            (Some(g), _) => (g.memory, g.swap),
            (None, Some(&(disk, node))) if files => (
                v.disks
                    .as_ref()
                    .and_then(|d| d.trees.get(disk))
                    .map_or(0, |(_, t)| t.nodes[node].size),
                0,
            ),
            _ => (ram.sizes[v.category], ram.swap[v.category]),
        };
        let mut crumbs = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::XXS)
            .min_w(px(0.))
            .child(
                crumb(
                    "mem-crumb-top",
                    Some(cat.color),
                    cat.name,
                    v.open.is_none() && v.files.is_empty(),
                )
                .on_click(cx.listener(|d, _: &ClickEvent, _, cx| {
                    d.pages.mem.open = None;
                    d.pages.mem.files.clear();
                    d.pages.mem.shown = SHOWN;
                    cx.notify();
                })),
            );
        if let Some(g) = group {
            crumbs = crumbs
                .child(div().text_color(muted()).child("/"))
                .child(crumb("mem-crumb-group", None, g.name.clone(), true));
        }
        if files && let Some(d) = &v.disks {
            for (k, &(disk, node)) in v.files.iter().enumerate() {
                let Some((root, tree)) = d.trees.get(disk) else {
                    continue;
                };
                let name = if k == 0 {
                    root.display().to_string()
                } else {
                    tree.nodes[node].name.clone()
                };
                let last = k + 1 == v.files.len();
                crumbs = crumbs.child(div().text_color(muted()).child("/")).child(
                    crumb(("mem-crumb", k), None, name, last).on_click(cx.listener(
                        move |d, _: &ClickEvent, _, cx| {
                            d.pages.mem.files.truncate(k + 1);
                            d.pages.mem.shown = SHOWN;
                            cx.notify();
                        },
                    )),
                );
            }
        }
        let meta = div()
            .flex()
            .flex_shrink_0()
            .items_baseline()
            .gap(space::M)
            .child(
                div()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(bytes(place_ram as f64)),
            )
            .child(
                div()
                    .text_size(text::META)
                    .text_color(muted())
                    .child(format!(
                        "{} of RAM{}",
                        kit::share(place_ram as f64, ram.total as f64),
                        if place_swap > 0 {
                            format!(" · {} in swap", bytes(place_swap as f64))
                        } else {
                            String::new()
                        }
                    )),
            );
        let at_top = v.open.is_none() && v.files.is_empty();
        let mut b = card()
            .flex_1()
            .min_w(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::M)
                    .min_h(px(20.))
                    .child(crumbs)
                    .child(meta),
            )
            .when(at_top, |el| {
                el.child(
                    div()
                        .mt(space::XS)
                        .mx(px(6.))
                        .text_size(text::META)
                        .text_color(muted())
                        .child(cat.blurb),
                )
            });

        let whole = place_ram.max(1) as f64;
        let mut rows: Vec<Div> = Vec::new();
        let total_rows;
        let mut flagged_count = (0usize, 0u64);
        let age_head;
        match (v.category, group) {
            (RAM_APPS | RAM_SYSTEM, None) => {
                age_head = "Up";
                let list: Vec<&Group> = groups
                    .iter()
                    .filter(|g| g.apps == (v.category == RAM_APPS))
                    .collect();
                for g in &list {
                    if swapped(g.memory, g.swap).is_some() {
                        flagged_count = (flagged_count.0 + 1, flagged_count.1 + g.memory + g.swap);
                    }
                }
                let shown: Vec<&&Group> = list
                    .iter()
                    .filter(|g| !v.flagged || swapped(g.memory, g.swap).is_some())
                    .collect();
                total_rows = shown.len();
                for g in shown.into_iter().take(v.shown) {
                    rows.push(self.group_row(g, ram.total, whole, cat.color, cx));
                }
            }
            (RAM_APPS | RAM_SYSTEM, Some(g)) => {
                age_head = "Up";
                total_rows = g.processes.len();
                for p in g.processes.iter().take(v.shown) {
                    rows.push(self.mem_process_row(p, ram.total, whole, cat.color, cx));
                }
            }
            (RAM_FILES, _) => {
                age_head = "Used";
                let list = v.file_rows();
                total_rows = list.len();
                let tree = v
                    .files
                    .last()
                    .and_then(|&(d, _)| v.disks.as_ref()?.trees.get(d).map(|t| t.1.clone()));
                for (k, r) in list.into_iter().take(v.shown).enumerate() {
                    rows.push(self.file_row(
                        &r,
                        k,
                        tree.as_deref(),
                        whole,
                        ram.total as f64,
                        cat.color,
                        cx,
                    ));
                }
                if v.disks.as_ref().is_some_and(|d| d.running.is_some()) && rows.is_empty() {
                    rows.push(empty("Measuring the RAM disks…"));
                }
            }
            _ => {
                age_head = "";
                let parts = if v.category == RAM_KERNEL {
                    &ram.kernel
                } else {
                    &ram.cache
                };
                let mut parts: Vec<&(&str, u64)> = parts.iter().filter(|p| p.1 > 0).collect();
                parts.sort_by_key(|p| std::cmp::Reverse(p.1));
                total_rows = parts.len();
                for (name, size) in parts {
                    rows.push(row(
                        columns()
                            .child(div().flex_1().min_w(px(0.)).child(name_cell(
                                "memory",
                                *name,
                                fg(),
                            )))
                            .child(cell(COLS[0]).child(bytes(*size as f64)))
                            .child(dots(*size as f64, whole, cat.color, 6.))
                            .child(small(COLS[2], kit::share(*size as f64, ram.total as f64)))
                            .child(div().w(px(COLS[3] + COLS[4] + COLS[5] + 24.))),
                        Vec::new(),
                    ));
                }
            }
        }
        if flagged_count.0 > 0 || v.flagged {
            b = b.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .min_h(px(28.))
                    .mt(space::M)
                    .child(
                        div()
                            .mr_auto()
                            .pl(px(6.))
                            .text_size(text::META)
                            .font_weight(gpui::FontWeight::MEDIUM)
                            .text_color(warning_fg())
                            .child(if flagged_count.0 > 0 {
                                format!(
                                    "{} flagged · {}",
                                    flagged_count.0,
                                    bytes(flagged_count.1 as f64)
                                )
                            } else {
                                String::new()
                            }),
                    )
                    .child(
                        tool_button("mem-flagged", None, "Only flagged", v.flagged).on_click(
                            cx.listener(|d, _: &ClickEvent, _, cx| {
                                d.pages.mem.flagged = !d.pages.mem.flagged;
                                cx.notify();
                            }),
                        ),
                    ),
            );
        }
        if total_rows > 0 {
            b = b.child(div().mt(space::S).child(head(&[
                ("Name", 0.),
                ("RAM", COLS[0]),
                ("", COLS[1]),
                ("", COLS[2]),
                ("Swap", COLS[3]),
                (age_head, COLS[4]),
                ("", COLS[5]),
            ])));
        } else {
            b = b.child(div().mt(space::S));
        }
        let empty_text = if v.flagged {
            "Nothing flagged here."
        } else {
            "Nothing here."
        };
        b.child(
            div()
                .flex()
                .flex_col()
                .border_t_1()
                .border_color(kit::border())
                .when(rows.is_empty(), |el| el.child(empty(empty_text)))
                .children(rows)
                .when(total_rows > v.shown, |el| {
                    el.child(more(
                        "more-mem",
                        total_rows - v.shown,
                        SHOWN,
                        |d| d.pages.mem.shown += SHOWN,
                        cx,
                    ))
                }),
        )
    }

    fn group_row(
        &self,
        g: &Group,
        total: u64,
        place: f64,
        tone: Rgb,
        cx: &mut Context<Self>,
    ) -> Div {
        let flag = swapped(g.memory, g.swap);
        let id = g.id.clone();
        let mut name = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap(space::S)
            .child(
                div()
                    .id(gpui::ElementId::Name(format!("open-{}", g.id).into()))
                    .min_w(px(0.))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
                        d.pages.mem.open = Some(id.clone());
                        d.pages.mem.shown = SHOWN;
                        d.pages.mem.flagged = false;
                        cx.notify();
                    }))
                    .child(name_cell("grid", g.name.clone(), fg())),
            );
        if flag.is_some() {
            name = name.child(tag("in swap", false));
        } else if g.blocked.is_some() && g.apps {
            name = name.child(tag("protected", false));
        }
        let main = columns()
            .child(name)
            .child(cell(COLS[0]).child(bytes(g.memory as f64)))
            .child(dots(g.memory as f64, place, tone, 6.))
            .child(small(COLS[2], kit::share(g.memory as f64, total as f64)))
            .child(
                small(
                    COLS[3],
                    if g.swap > 0 {
                        bytes(g.swap as f64)
                    } else {
                        String::new()
                    },
                )
                .text_color(color(kit::VIOLET)),
            )
            .child(small(COLS[4], uptime(g.age)))
            .child(cell(COLS[5]).child(self.group_buttons(g, cx)));
        let mut lines = Vec::new();
        if let Some(a) = &g.about {
            let pid = (g.processes.len() == 1).then(|| g.processes[0].pid);
            lines.push(about(pid, a));
        }
        if let Some(r) = flag {
            lines.push(div().child(r));
        } else if let Some(r) = g.blocked.as_ref().filter(|_| g.apps) {
            lines.push(div().opacity(0.8).child(r.clone()));
        }
        if g.processes.len() > 1 {
            let top = &g.processes[0];
            lines.push(rich(vec![
                (format!("└ {} processes, mostly", g.processes.len()), false),
                (top.name.clone(), true),
                (
                    format!(
                        "{} · {}",
                        bytes(top.memory as f64),
                        kit::share(top.memory as f64, g.memory as f64)
                    ),
                    false,
                ),
            ]));
        }
        row(main, lines)
    }

    /// Quit a whole app (two presses), then Force quit if it does not.
    fn group_buttons(&self, g: &Group, cx: &mut Context<Self>) -> Div {
        let slot = div().flex().items_center().justify_end();
        if !g.apps {
            return slot;
        }
        if g.blocked.is_some() {
            return slot.child(kit::on_row_hover(icon_button(
                gpui::ElementId::Name(format!("gblocked-{}", g.id).into()),
                "power",
                false,
            )));
        }
        let key = format!("g:{}", g.id);
        if self.quitting(&key) {
            return slot.child(tag("quitting", false));
        }
        let force = self.pages.stuck.contains(&key);
        let press = format!("{}:{key}", if force { "gkill" } else { "gquit" });
        let is_armed = self.armed(&press);
        let id = gpui::ElementId::Name(press.clone().into());
        let (gid, name) = (g.id.clone(), g.name.clone());
        let on_click = cx.listener(move |d, _: &ClickEvent, _, cx| {
            if d.press(&press) {
                let targets: Vec<Process> = d
                    .pages
                    .feed
                    .as_ref()
                    .and_then(|f| f.groups.iter().find(|g| g.id == gid))
                    .map(|g| g.quittable().cloned().collect())
                    .unwrap_or_default();
                d.send_quit(name.clone(), format!("g:{gid}"), targets, force);
            }
            cx.notify();
        });
        let button = if is_armed {
            armed(tool_button(
                id,
                None,
                if force { "Force quit?" } else { "Quit?" },
                false,
            ))
        } else if force {
            tool_button(id, None, "Force quit", false).text_color(kit::error_fg())
        } else {
            kit::on_row_hover(icon_button(id, "power", true))
        };
        slot.child(button.on_click(on_click))
    }

    fn mem_process_row(
        &self,
        p: &Process,
        total: u64,
        place: f64,
        tone: Rgb,
        cx: &mut Context<Self>,
    ) -> Div {
        let flag = swapped(p.memory, p.swap);
        let mut name = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .items_center()
            .gap(space::S)
            .child(name_cell("cpu", p.name.clone(), fg()));
        if flag.is_some() {
            name = name.child(tag("in swap", false));
        }
        let main = columns()
            .child(name)
            .child(cell(COLS[0]).child(bytes(p.memory as f64)))
            .child(dots(p.memory as f64, place, tone, 6.))
            .child(small(COLS[2], kit::share(p.memory as f64, total as f64)))
            .child(
                small(
                    COLS[3],
                    if p.swap > 0 {
                        bytes(p.swap as f64)
                    } else {
                        String::new()
                    },
                )
                .text_color(color(kit::VIOLET)),
            )
            .child(small(COLS[4], uptime(p.age)))
            .child(cell(COLS[5]).child(self.quit_buttons(p, cx)));
        let mut lines = vec![about(Some(p.pid), &p.cmd)];
        if let Some(r) = flag {
            lines.push(div().child(r));
        } else if let Some(r) = p.blocked.as_ref().filter(|_| p.mine) {
            lines.push(div().opacity(0.8).child(r.clone()));
        }
        row(main, lines)
    }

    #[allow(clippy::too_many_arguments)]
    fn file_row(
        &self,
        r: &FileRow,
        k: usize,
        tree: Option<&Tree>,
        place: f64,
        ram_total: f64,
        tone: Rgb,
        cx: &mut Context<Self>,
    ) -> Div {
        let v = &self.pages.mem;
        // At the top a RAM disk's share is of all RAM; inside one, of the folder.
        let base = if v.files.is_empty() { ram_total } else { place };
        let name = if r.count > 0 {
            format!("{} smaller files", kit::group_digits(r.count))
        } else if v.files.is_empty() {
            r.path.display().to_string()
        } else {
            r.path.file_name().map_or_else(
                || r.path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        };
        let glyph = if r.open.is_some() { "folder" } else { "file" };
        let label = name_cell(
            glyph,
            format!("{name}{}", if r.open.is_some() { "/" } else { "" }),
            fg(),
        );
        let name_el = match r.open {
            Some(target) => div().child(
                div()
                    .id(("mem-open", k))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(cx.listener(move |d, _: &ClickEvent, _, cx| {
                        d.pages.mem.files.push(target);
                        d.pages.mem.shown = SHOWN;
                        cx.notify();
                    }))
                    .child(label),
            ),
            None => label,
        };
        let used = v.ages.get(&r.path).copied().flatten();
        let reveal = if r.open.is_some() || r.count > 0 {
            r.path.clone()
        } else {
            r.path
                .parent()
                .map_or_else(|| r.path.clone(), Path::to_path_buf)
        };
        let main = columns()
            .child(div().flex_1().min_w(px(0.)).flex().child(name_el))
            .child(cell(COLS[0]).child(bytes(r.size as f64)))
            .child(dots(r.size as f64, place, tone, 6.))
            .child(small(COLS[2], kit::share(r.size as f64, base)))
            .child(div().w(px(COLS[3])))
            .child(small(
                COLS[4],
                used.map_or(String::new(), |u| {
                    storage::short_age(storage::now().saturating_sub(u.at))
                }),
            ))
            .child(
                cell(COLS[5]).child(kit::on_row_hover(
                    icon_button(("mem-reveal", k), "files", true)
                        .tooltip(kit::tip("Show in the file manager"))
                        .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                            cx.open_with_system(&reveal)
                        })),
                )),
            );
        let mut lines = Vec::new();
        if let (Some(tree), Some((_, node))) = (tree, r.open)
            && k < 6
        {
            let c = storage::culprit(tree, node, &r.path);
            if let Some(last) = c.chain.last() {
                lines.push(rich(vec![
                    ("└ mostly in".into(), false),
                    (relative(&last.path, &r.path, last.dir), true),
                    (
                        format!(
                            "{} · {}",
                            bytes(last.size as f64),
                            kit::share(last.size as f64, r.size as f64)
                        ),
                        false,
                    ),
                ]));
            }
        }
        row(main, lines)
    }
}

/// `path` inside `from`, as "src/app/" for a folder.
pub fn relative(path: &Path, from: &Path, dir: bool) -> String {
    let rel = path.strip_prefix(from).unwrap_or(path);
    format!("{}{}", rel.display(), if dir { "/" } else { "" })
}

/// A step in the way to the place on screen: a category (with its swatch) or a folder.
pub fn crumb(
    id: impl Into<gpui::ElementId>,
    tone: Option<Rgb>,
    label: impl Into<gpui::SharedString>,
    current: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(space::S)
        .h(theme::CONTROL)
        .px(px(6.))
        .rounded(theme::RADIUS)
        .max_w(px(280.))
        .cursor_pointer()
        .text_color(if current { fg() } else { muted() })
        .when(current, |el| el.font_weight(gpui::FontWeight::MEDIUM))
        .hover(|s| s.bg(kit::selected()))
        .when_some(tone, |el, t| el.child(swatch(t)))
        .child(div().truncate().child(label.into()))
}
