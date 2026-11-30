//! The dashboard: six cards laid out like the desktop app, adapting to the terminal's size.

use gtop_core::history::WINDOW_MS;
use gtop_core::matrix::{self, Paint};
use gtop_core::ramp::{self, theme};
use gtop_core::view::{self, Cards, Chip, Meter};
use gtop_core::{History, Snapshot, bucket};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Widget};

use crate::draw::{self, fg, muted, strong};

struct Ctx<'a> {
    history: &'a History,
    now_ms: u64,
    time: f32,
    still: bool,
}

pub fn draw(f: &mut Frame, snap: Option<&Snapshot>, history: &History, time: f32, still: bool) {
    let area = f.area();
    let buf = f.buffer_mut();
    buf.set_style(area, Style::new().bg(draw::color(theme::BG)));
    let Some(snap) = snap else {
        draw::text(
            buf,
            area.x + 2,
            area.y + 1,
            area.width.saturating_sub(4),
            "Reading the system…",
            fg(theme::MUTED).bg(draw::color(theme::BG)),
        );
        return;
    };
    let cards = view::cards(snap, history);
    let ctx = Ctx {
        history,
        now_ms: snap.at_ms,
        time,
        still,
    };
    let area = area.inner(ratatui::layout::Margin {
        horizontal: 1,
        vertical: 0,
    });

    // Wide: CPU, Memory, GPU, Temperature over Storage and a three-wide Network (as in the app).
    // Then three columns, two columns, and one column where the graphs get what is left.
    if area.width >= 140 && area.height >= 30 {
        let [top, bottom] =
            Layout::vertical([Constraint::Percentage(58), Constraint::Percentage(42)]).areas(area);
        let [a, b, c, d] = Layout::horizontal([Constraint::Ratio(1, 4); 4]).areas(top);
        let [e, n] =
            Layout::horizontal([Constraint::Ratio(1, 4), Constraint::Ratio(3, 4)]).areas(bottom);
        cpu(buf, a, &cards, &ctx);
        memory(buf, b, &cards, &ctx);
        gpu(buf, c, &cards, &ctx);
        temperature(buf, d, &cards, &ctx);
        storage(buf, e, &cards, &ctx);
        network(buf, n, &cards, &ctx, true);
    } else if area.width >= 100 && area.height >= 28 {
        let [top, bottom] = Layout::vertical([Constraint::Ratio(1, 2); 2]).areas(area);
        let three = |r: Rect| Layout::horizontal([Constraint::Ratio(1, 3); 3]).areas::<3>(r);
        let [a, b, c] = three(top);
        let [d, e, n] = three(bottom);
        cpu(buf, a, &cards, &ctx);
        memory(buf, b, &cards, &ctx);
        gpu(buf, c, &cards, &ctx);
        temperature(buf, d, &cards, &ctx);
        storage(buf, e, &cards, &ctx);
        network(buf, n, &cards, &ctx, false);
    } else if area.width >= 70 && area.height >= 42 {
        let rows = Layout::vertical([Constraint::Ratio(1, 3); 3]).split(area);
        let pair = |r: Rect| Layout::horizontal([Constraint::Ratio(1, 2); 2]).areas::<2>(r);
        let [a, b] = pair(rows[0]);
        let [c, d] = pair(rows[1]);
        let [e, n] = pair(rows[2]);
        cpu(buf, a, &cards, &ctx);
        memory(buf, b, &cards, &ctx);
        gpu(buf, c, &cards, &ctx);
        temperature(buf, d, &cards, &ctx);
        storage(buf, e, &cards, &ctx);
        network(buf, n, &cards, &ctx, false);
    } else {
        compact(buf, area, &cards, &ctx);
    }
}

/// A card's frame; returns the inner area.
fn card(buf: &mut Buffer, area: Rect, title: &str, meta: &str) -> Rect {
    // The subtitle gives way to the title. Two borders, a space each side of both titles and one between.
    let room = (area.width as usize).saturating_sub(title.chars().count() + 7);
    let meta = fit_meta(meta, room);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(fg(theme::BORDER))
        .style(Style::new().bg(draw::color(theme::CARD)))
        .title_top(Line::from(Span::styled(format!(" {title} "), strong())))
        .title_top(Line::from(Span::styled(format!(" {meta} "), muted())).right_aligned());
    let inner = block.inner(area).inner(ratatui::layout::Margin {
        horizontal: 1,
        vertical: 0,
    });
    block.render(area, buf);
    inner
}

/// A subtitle such as "Cortex-A76 · 4 cores · 1.5 GHz" in `room` cells: whole parts are dropped from the
/// end, so it never stops mid-word, and only a first part that is too long on its own gets an ellipsis.
fn fit_meta(meta: &str, room: usize) -> String {
    let parts: Vec<&str> = meta.split(" · ").collect();
    (1..=parts.len())
        .rev()
        .map(|n| parts[..n].join(" · "))
        .find(|m| m.chars().count() <= room)
        .unwrap_or_else(|| draw::ellipsize(parts[0], room))
}

/// Split a card's inner area into the value line, the graph, its caption and `details` lines below.
fn sections(inner: Rect, details: u16) -> (u16, Rect, u16, Rect) {
    let details = details.min(inner.height.saturating_sub(4));
    let graph_h = inner.height.saturating_sub(details + 3);
    let graph = Rect {
        x: inner.x,
        y: inner.y + 1,
        width: inner.width,
        height: graph_h,
    };
    let caption_y = graph.bottom();
    let rest = Rect {
        x: inner.x,
        y: caption_y + 2,
        width: inner.width,
        height: details,
    };
    (inner.y, graph, caption_y, rest)
}

fn graph(
    buf: &mut Buffer,
    area: Rect,
    ctx: &Ctx,
    pick: impl Fn(&gtop_core::Point) -> Option<f64>,
    paint: Paint,
) {
    if area.height == 0 || area.width < 2 {
        return;
    }
    let cols = draw::dot_cols(area);
    let columns = bucket(
        ctx.history.points(),
        ctx.now_ms,
        WINDOW_MS,
        cols,
        pick,
        false,
    );
    let span = WINDOW_MS as f64 / cols.max(1) as f64;
    let first = ((ctx.now_ms - WINDOW_MS.min(ctx.now_ms)) as f64 / span).round() as i64;
    let dots = matrix::graph(&columns, area.height as usize, 100.0, paint, first, 0);
    draw::dots(
        buf,
        area,
        &dots,
        area.bottom() - 1,
        true,
        ctx.time,
        ctx.still,
    );
}

fn fill(
    buf: &mut Buffer,
    area: Rect,
    percent: Option<f64>,
    segments: &[matrix::Segment],
    fallback: ramp::Ramp,
    ctx: &Ctx,
) {
    if area.height == 0 || area.width < 2 {
        return;
    }
    let cols = draw::dot_cols(area);
    let dots = matrix::fill(
        cols,
        area.height as usize,
        percent.unwrap_or(0.0) / 100.0,
        segments,
        fallback,
    );
    draw::dots(
        buf,
        area,
        &dots,
        area.bottom() - 1,
        true,
        ctx.time,
        ctx.still,
    );
}

fn meters(buf: &mut Buffer, area: Rect, y: u16, rows: &[Meter]) -> u16 {
    let label_w = (rows
        .iter()
        .map(|m| m.label.chars().count() as u16 + 1)
        .max()
        .unwrap_or(0))
    .min(area.width / 3);
    let value_w = rows
        .iter()
        .map(|m| m.value.chars().count() as u16)
        .max()
        .unwrap_or(0)
        .min(area.width.saturating_sub(label_w + 3));
    for (i, m) in rows.iter().enumerate() {
        let y = y + i as u16;
        if y >= area.bottom() {
            break;
        }
        draw::text(buf, area.x, y, label_w, &m.label, muted());
        let bar = Rect {
            x: area.x + label_w,
            y,
            width: area.width.saturating_sub(label_w + value_w + 1),
            height: 1,
        };
        draw::meter(buf, bar, m.percent, m.ramp);
        draw::text(
            buf,
            area.right() - value_w,
            y,
            value_w,
            &format!("{:>w$}", m.value, w = value_w as usize),
            fg(theme::FG),
        );
    }
    y + rows.len() as u16
}

fn kvs(buf: &mut Buffer, area: Rect, y: u16, rows: &[(String, String)]) -> u16 {
    for (i, (k, v)) in rows.iter().enumerate() {
        if y + (i as u16) < area.bottom() {
            draw::kv(buf, area, y + i as u16, k, v, fg(theme::FG));
        }
    }
    y + rows.len() as u16
}

fn cpu(buf: &mut Buffer, area: Rect, cards: &Cards, ctx: &Ctx) {
    let c = &cards.cpu;
    let inner = card(buf, area, "CPU", &c.meta);
    let core_rows = c.cores.len().div_ceil(2) as u16;
    let (vy, g, cy, rest) = sections(inner, core_rows + 2);
    draw::value(buf, inner, vy, &c.value, "%");
    graph(buf, g, ctx, |p| Some(p.cpu as f64), Paint::Rows(ramp::CPU));
    draw::caption(buf, inner, cy, "10 min", "", "now", muted());
    let half = rest.width / 2;
    for (i, m) in c.cores.iter().enumerate() {
        let (col, row) = (i % 2, i / 2);
        let y = rest.y + row as u16;
        if y >= rest.bottom() {
            break;
        }
        // "C0 ▍▍▍▍▍▍  27%": label, meter, value right-aligned in its half.
        let x = rest.x + col as u16 * (half + 1);
        let w = half.saturating_sub(1);
        draw::text(buf, x, y, 3, &m.label, muted());
        draw::meter(
            buf,
            Rect {
                x: x + 3,
                y,
                width: w.saturating_sub(8),
                height: 1,
            },
            m.percent,
            m.ramp,
        );
        draw::text(
            buf,
            x + w.saturating_sub(4),
            y,
            4,
            &format!("{:>4}", m.value),
            fg(theme::FG),
        );
    }
    if let Some(load) = &c.load {
        let y = rest.y + core_rows + 1;
        if y < inner.bottom() {
            draw::kv(buf, inner, y, "Load average", load, fg(theme::FG));
        }
    }
}

fn memory(buf: &mut Buffer, area: Rect, cards: &Cards, ctx: &Ctx) {
    let m = &cards.memory;
    let inner = card(buf, area, "Memory", &m.meta);
    let (vy, g, cy, rest) = sections(inner, m.meters.len() as u16);
    draw::value(buf, inner, vy, &m.value, &m.unit);
    fill(buf, g, Some(m.percent), &m.segments, ramp::MEM, ctx);
    draw::caption(buf, inner, cy, "0%", &m.caption, "100%", fg(theme::FG));
    meters(buf, rest, rest.y, &m.meters);
}

fn gpu(buf: &mut Buffer, area: Rect, cards: &Cards, ctx: &Ctx) {
    let g = &cards.gpu;
    let inner = card(buf, area, "GPU", &g.meta);
    let (vy, gr, cy, rest) = sections(inner, g.rows.len() as u16 + u16::from(g.vram.is_some()));
    draw::value(buf, inner, vy, &g.value, "%");
    graph(
        buf,
        gr,
        ctx,
        |p| p.gpu.map(f64::from),
        Paint::Rows(ramp::GPU),
    );
    draw::caption(buf, inner, cy, "10 min", "", "now", muted());
    let y = match &g.vram {
        Some(v) => meters(buf, rest, rest.y, std::slice::from_ref(v)),
        None => rest.y,
    };
    kvs(buf, rest, y, &g.rows);
}

fn chips(buf: &mut Buffer, area: Rect, y: u16, chips: &[Chip], columns: usize) {
    let w = area.width / columns as u16;
    for (i, c) in chips.iter().enumerate() {
        let (col, row) = (i % columns, i / columns);
        let y = y + row as u16;
        if y >= area.bottom() {
            break;
        }
        let r = Rect {
            x: area.x + col as u16 * w,
            y,
            width: w.saturating_sub(1),
            height: 1,
        };
        buf.set_style(r, Style::new().bg(draw::color(theme::CHIP)));
        let chip = |s: Style| s.bg(draw::color(theme::CHIP));
        let vw = c.value.chars().count() as u16;
        // The value wins; the label keeps a space before it.
        let lw = r.width.saturating_sub(vw + 3);
        draw::text(
            buf,
            r.x + 1,
            y,
            lw,
            &draw::ellipsize(&c.label, lw as usize),
            chip(muted()),
        );
        if vw + 2 < r.width {
            let color = c.celsius.map_or(theme::FG, |t| ramp::at(ramp::TEMP, t));
            draw::text(
                buf,
                r.right() - vw - 1,
                y,
                vw,
                &c.value,
                chip(fg(color).add_modifier(Modifier::BOLD)),
            );
        }
    }
}

fn temperature(buf: &mut Buffer, area: Rect, cards: &Cards, ctx: &Ctx) {
    let t = &cards.temperature;
    let inner = card(buf, area, "Temperature", &t.meta);
    // A chip needs about 10 cells ("C0  65°"); halve the columns on narrow cards so rows stay even.
    let mut columns = t.chip_columns;
    while columns > 1 && inner.width < columns as u16 * 10 {
        columns /= 2;
    }
    let chip_rows = t.chips.len().div_ceil(columns) as u16;
    let chip_lines = if t.chips.is_empty() { 0 } else { chip_rows + 1 };
    let (vy, g, cy, rest) = sections(inner, chip_lines + t.rows.len() as u16);
    draw::value(buf, inner, vy, &t.value, "°C");
    graph(
        buf,
        g,
        ctx,
        |p| p.temp.map(f64::from),
        Paint::Rows(ramp::TEMP),
    );
    draw::caption(buf, inner, cy, "10 min · 0–100 °C", "", "now", muted());
    if !t.chips.is_empty() {
        draw::text(buf, rest.x, rest.y, rest.width, &t.chips_title, muted());
        chips(buf, rest, rest.y + 1, &t.chips, columns);
    }
    kvs(buf, rest, rest.y + chip_lines, &t.rows);
}

fn storage(buf: &mut Buffer, area: Rect, cards: &Cards, ctx: &Ctx) {
    let s = &cards.storage;
    let inner = card(buf, area, "Storage", &s.meta);
    let (vy, g, cy, rest) = sections(inner, 1 + s.rows.len() as u16);
    draw::value(buf, inner, vy, &s.value, &s.unit);
    fill(buf, g, s.percent, &[], ramp::DISK, ctx);
    draw::caption(buf, inner, cy, "0%", &s.caption, "100%", fg(theme::FG));
    let y = meters(buf, rest, rest.y, std::slice::from_ref(&s.used));
    kvs(buf, rest, y, &s.rows);
}

fn network(buf: &mut Buffer, area: Rect, cards: &Cards, ctx: &Ctx, side_by_side: bool) {
    let n = &cards.network;
    let inner = card(buf, area, "Network", &n.meta);
    let (rates, plot) = if side_by_side {
        let [a, b] = Layout::horizontal([
            Constraint::Length(44.min(inner.width / 3)),
            Constraint::Fill(1),
        ])
        .spacing(3)
        .areas(inner);
        (a, b)
    } else {
        let [a, b] = Layout::vertical([Constraint::Length(5), Constraint::Fill(1)]).areas(inner);
        (a, b)
    };
    let half = rates.width / 2;
    for (i, (name, d, color)) in [
        ("▼ Download", &n.down, theme::DOWN),
        ("▲ Upload", &n.up, theme::UP),
    ]
    .into_iter()
    .enumerate()
    {
        let col = Rect {
            x: rates.x + i as u16 * (half + 1),
            y: rates.y,
            width: half.saturating_sub(1),
            height: rates.height,
        };
        draw::text(
            buf,
            col.x,
            col.y,
            col.width,
            name,
            fg(color).add_modifier(Modifier::BOLD),
        );
        draw::value(buf, col, col.y + 1, &d.value, &d.unit);
        if col.height > 3 {
            draw::kv(buf, col, col.y + 3, "Peak", &d.peak, fg(theme::FG));
        }
        if col.height > 4 {
            let label = if col.width >= 24 {
                "Since boot"
            } else {
                "Total"
            };
            draw::kv(buf, col, col.y + 4, label, &d.total, fg(theme::FG));
        }
    }
    let g = Rect {
        height: plot.height.saturating_sub(1),
        ..plot
    };
    if g.height >= 2 && g.width >= 4 {
        let cols = draw::dot_cols(g);
        let span = WINDOW_MS as f64 / cols as f64;
        let first = ((ctx.now_ms - WINDOW_MS.min(ctx.now_ms)) as f64 / span).round() as i64;
        let up_rows = g.height / 2;
        let down_rows = g.height - up_rows;
        let rx = bucket(
            ctx.history.points(),
            ctx.now_ms,
            WINDOW_MS,
            cols,
            |p| Some(p.rx),
            true,
        );
        let tx = bucket(
            ctx.history.points(),
            ctx.now_ms,
            WINDOW_MS,
            cols,
            |p| Some(p.tx),
            true,
        );
        let up = matrix::graph(
            &rx,
            up_rows as usize,
            n.scale,
            Paint::Rows(ramp::DOWN),
            first,
            0,
        );
        let down = matrix::graph(
            &tx,
            down_rows as usize,
            n.scale,
            Paint::Rows(ramp::UP),
            first,
            1,
        );
        draw::dots(buf, g, &up, g.y + up_rows - 1, true, ctx.time, ctx.still);
        draw::dots(buf, g, &down, g.y + up_rows, false, ctx.time, ctx.still);
    }
    draw::caption(
        buf,
        plot,
        plot.bottom().saturating_sub(1),
        "10 min",
        &n.scale_label,
        "now",
        muted(),
    );
}

/// Small terminals: one line per statistic with a meter.
fn compact(buf: &mut Buffer, area: Rect, cards: &Cards, ctx: &Ctx) {
    let inner = card(buf, area, "gtop", "q to quit");
    let rows: Vec<Meter> = vec![
        Meter {
            label: "CPU".into(),
            percent: cards.cpu.value.parse().ok(),
            value: format!("{}%", cards.cpu.value),
            ramp: ramp::CPU,
        },
        Meter {
            label: "Memory".into(),
            percent: Some(cards.memory.percent),
            value: format!("{} {}", cards.memory.value, cards.memory.unit),
            ramp: ramp::MEM,
        },
        Meter {
            label: "GPU".into(),
            percent: cards.gpu.value.parse().ok(),
            value: format!("{}%", cards.gpu.value),
            ramp: ramp::GPU,
        },
        Meter {
            label: "Temp".into(),
            percent: cards.temperature.value.parse().ok(),
            value: format!("{}°C", cards.temperature.value),
            ramp: ramp::TEMP,
        },
        Meter {
            label: "Storage".into(),
            percent: cards.storage.percent,
            value: format!("{} {}", cards.storage.value, cards.storage.unit),
            ramp: ramp::DISK,
        },
    ];
    let y = meters(buf, inner, inner.y, &rows);
    let n = &cards.network;
    if y < inner.bottom() {
        draw::kv(
            buf,
            inner,
            y,
            "Network",
            &format!(
                "▼ {} {}  ▲ {} {}",
                n.down.value, n.down.unit, n.up.value, n.up.unit
            ),
            fg(theme::FG),
        );
    }
    let g = Rect {
        x: inner.x,
        y: y + 2,
        width: inner.width,
        height: inner.bottom().saturating_sub(y + 3),
    };
    if g.height >= 2 {
        graph(buf, g, ctx, |p| Some(p.cpu as f64), Paint::Rows(ramp::CPU));
        draw::caption(buf, inner, g.bottom(), "CPU · 10 min", "", "now", muted());
    }
}
