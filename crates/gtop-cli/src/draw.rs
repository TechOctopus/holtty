//! Drawing primitives on a ratatui buffer: dots, segmented meters, text in theme colors.

use gtop_core::matrix::Dot;
use gtop_core::ramp::{self, Ramp, Rgb, theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};

pub fn color(c: Rgb) -> Color {
    let (r, g, b) = c.to_u8();
    Color::Rgb(r, g, b)
}

pub fn fg(c: Rgb) -> Style {
    Style::new().fg(color(c)).bg(color(theme::CARD))
}

pub fn muted() -> Style {
    fg(theme::MUTED)
}

pub fn strong() -> Style {
    fg(theme::FG).add_modifier(Modifier::BOLD)
}

/// Each dot takes two cells ("● "), so the grid comes out roughly square.
pub const DOT_W: u16 = 2;

pub fn dot_cols(area: Rect) -> usize {
    (area.width / DOT_W) as usize
}

/// Draw dots whose rows count up from `baseline_y` (`up`) or down from it.
pub fn dots(
    buf: &mut Buffer,
    area: Rect,
    dots: &[Dot],
    baseline_y: u16,
    up: bool,
    time: f32,
    still: bool,
) {
    let cols = dot_cols(area) as u16;
    let x0 = area.x + (area.width - cols * DOT_W) / 2;
    for d in dots {
        let x = x0 + d.col * DOT_W;
        let y = if up {
            baseline_y.checked_sub(d.row)
        } else {
            Some(baseline_y + d.row)
        };
        let Some(y) = y.filter(|y| *y >= area.y && *y < area.bottom()) else {
            continue;
        };
        if x >= area.right() {
            continue;
        }
        let alpha = d.alpha(time, still);
        let c = d.tone().over(theme::CARD, alpha);
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_char('●').set_style(fg(c));
        }
    }
}

/// A segmented meter: the whole width shows the ramp, and the part past `percent` is the track.
pub fn meter(buf: &mut Buffer, area: Rect, percent: Option<f64>, stops: Ramp) {
    let w = area.width as usize;
    if w == 0 {
        return;
    }
    let lit = percent.map_or(0, |p| {
        ((p.clamp(0.0, 100.0) / 100.0) * w as f64).round() as usize
    });
    let top = stops[stops.len() - 1].0;
    for i in 0..w {
        let c = if i < lit {
            ramp::at(stops, ((i as f32 + 0.5) / w as f32) * top)
        } else {
            theme::TRACK
        };
        if let Some(cell) = buf.cell_mut((area.x + i as u16, area.y)) {
            cell.set_char('▍').set_style(fg(c));
        }
    }
}

/// `s` cut to `w` cells with an ellipsis when it is longer.
pub fn ellipsize(s: &str, w: usize) -> String {
    if s.chars().count() <= w {
        s.to_string()
    } else if w == 0 {
        String::new()
    } else {
        s.chars().take(w - 1).chain(std::iter::once('…')).collect()
    }
}

/// Text clipped to the area's width.
pub fn text(buf: &mut Buffer, x: u16, y: u16, max_w: u16, s: &str, style: Style) -> u16 {
    if max_w == 0 {
        return x;
    }
    buf.set_stringn(x, y, s, max_w as usize, style).0
}

/// `label` on the left and `value` on the right of one line.
pub fn kv(buf: &mut Buffer, area: Rect, y: u16, label: &str, value: &str, value_style: Style) {
    // The value wins: the label is clipped to leave it a space.
    let w = value.chars().count() as u16;
    text(
        buf,
        area.x,
        y,
        area.width.saturating_sub(w + 1),
        label,
        muted(),
    );
    if w < area.width {
        text(buf, area.right() - w, y, w, value, value_style);
    }
}

/// Three captions on one line: left, centre, right.
pub fn caption(
    buf: &mut Buffer,
    area: Rect,
    y: u16,
    left: &str,
    mid: &str,
    right: &str,
    mid_style: Style,
) {
    text(buf, area.x, y, area.width, left, muted());
    let rw = right.chars().count() as u16;
    if rw < area.width {
        text(buf, area.right() - rw, y, rw, right, muted());
    }
    let mw = mid.chars().count() as u16;
    if mw + 2 < area.width {
        text(buf, area.x + (area.width - mw) / 2, y, mw, mid, mid_style);
    }
}

/// A big reading: the number bold, the unit muted.
pub fn value(buf: &mut Buffer, area: Rect, y: u16, number: &str, unit: &str) {
    let x = text(buf, area.x, y, area.width, number, strong());
    text(
        buf,
        x + 1,
        y,
        area.right().saturating_sub(x + 1),
        unit,
        muted(),
    );
}
