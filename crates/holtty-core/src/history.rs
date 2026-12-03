//! A rolling window of recent samples, and bucketing them into graph columns.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::Snapshot;

/// Samples further apart than this are drawn as a gap, so a pause does not look like zero.
pub const GAP_MS: u64 = 10_000;
/// The window the graphs show.
pub const WINDOW_MS: u64 = 10 * 60 * 1000;

/// What the graphs need from one sample.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Point {
    pub at_ms: u64,
    pub cpu: f32,
    pub mem: f32,
    pub gpu: Option<f32>,
    pub temp: Option<f32>,
    /// Download, bytes per second.
    pub rx: f64,
    /// Upload, bytes per second.
    pub tx: f64,
}

impl From<&Snapshot> for Point {
    fn from(s: &Snapshot) -> Self {
        Point {
            at_ms: s.at_ms,
            cpu: s.cpu.usage,
            mem: s.memory.used_percent(),
            gpu: s.gpu.as_ref().and_then(|g| g.usage),
            temp: s.temperature.headline(),
            rx: s.network.rx_rate,
            tx: s.network.tx_rate,
        }
    }
}

#[derive(Debug)]
pub struct History {
    points: VecDeque<Point>,
    keep_ms: u64,
}

impl Default for History {
    fn default() -> Self {
        History::new(WINDOW_MS)
    }
}

impl History {
    pub fn new(keep_ms: u64) -> Self {
        History {
            points: VecDeque::new(),
            keep_ms,
        }
    }

    pub fn push(&mut self, point: Point) {
        self.points.push_back(point);
        while let Some(first) = self.points.front() {
            if point.at_ms.saturating_sub(first.at_ms) <= self.keep_ms {
                break;
            }
            self.points.pop_front();
        }
    }

    /// Put back samples saved earlier (by an app that was quit), keeping those still in the window that ends
    /// at `now_ms`, oldest first. The time between them and the next sample shows as a gap.
    pub fn restore(&mut self, mut saved: Vec<Point>, now_ms: u64) {
        saved.retain(|p| p.at_ms <= now_ms && now_ms - p.at_ms <= self.keep_ms);
        saved.sort_by_key(|p| p.at_ms);
        let first_new = self.points.front().map_or(u64::MAX, |p| p.at_ms);
        for p in saved.into_iter().rev().filter(|p| p.at_ms < first_new) {
            self.points.push_front(p);
        }
    }

    pub fn points(&self) -> impl Iterator<Item = &Point> + Clone {
        self.points.iter()
    }

    pub fn last(&self) -> Option<&Point> {
        self.points.back()
    }

    /// Highest download and upload rate in the window.
    pub fn peaks(&self) -> (f64, f64) {
        self.points
            .iter()
            .fold((0.0, 0.0), |(rx, tx), p| (p.rx.max(rx), p.tx.max(tx)))
    }
}

/// One value per column for the window ending at `now_ms`: the average of the samples in the column, or the
/// highest one when `peak` (bursty data such as network traffic). `None` means no samples. Columns narrower
/// than the sample interval would look like gaps, so they are filled from the column before when the samples
/// around them are closer than [`GAP_MS`].
pub fn bucket<'a>(
    points: impl IntoIterator<Item = &'a Point>,
    now_ms: u64,
    window_ms: u64,
    cols: usize,
    pick: impl Fn(&Point) -> Option<f64>,
    peak: bool,
) -> Vec<Option<f64>> {
    let mut out: Vec<Option<f64>> = vec![None; cols];
    if cols == 0 {
        return out;
    }
    let span = window_ms as f64 / cols as f64;
    let start = now_ms.saturating_sub(window_ms);
    let mut count = vec![0u32; cols];
    let mut last_at = None;
    for p in points {
        if p.at_ms <= start || p.at_ms > now_ms + 1000 {
            continue;
        }
        let Some(v) = pick(p) else { continue };
        let i = (((p.at_ms - start) as f64 / span) as usize).min(cols - 1);
        out[i] = Some(match out[i] {
            None => v,
            Some(s) if peak => s.max(v),
            Some(s) => s + v,
        });
        count[i] += 1;
        last_at = Some(last_at.map_or(p.at_ms, |l: u64| l.max(p.at_ms)));
    }
    if !peak {
        for (v, n) in out.iter_mut().zip(&count) {
            if let Some(s) = v {
                *s /= *n as f64;
            }
        }
    }
    let mut prev: Option<usize> = None;
    for i in 0..cols {
        if out[i].is_none() {
            continue;
        }
        if let Some(p) = prev
            && i - p > 1
            && ((i - p) as f64 * span) <= GAP_MS as f64
        {
            let fill = out[p];
            out[p + 1..i].fill(fill);
        }
        prev = Some(i);
    }
    if let (Some(p), Some(last)) = (prev, last_at)
        && now_ms.saturating_sub(last) <= GAP_MS
    {
        let fill = out[p];
        out[p + 1..].fill(fill);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(at_ms: u64, cpu: f32) -> Point {
        Point {
            at_ms,
            cpu,
            mem: 0.0,
            gpu: None,
            temp: None,
            rx: cpu as f64,
            tx: 0.0,
        }
    }

    #[test]
    fn averages_or_peaks_per_column_and_leaves_gaps() {
        let now = 100_000;
        // 10 columns of 10 s. Two samples in column 9, one in column 0, nothing in between.
        let pts = [
            point(now - 99_000, 10.0),
            point(now - 5_000, 20.0),
            point(now - 1_000, 40.0),
        ];
        let avg = bucket(&pts, now, 100_000, 10, |p| Some(p.cpu as f64), false);
        assert_eq!(avg[0], Some(10.0));
        assert_eq!(avg[9], Some(30.0));
        assert!(avg[1..9].iter().all(Option::is_none), "{avg:?}");
        let top = bucket(&pts, now, 100_000, 10, |p| Some(p.rx), true);
        assert_eq!(top[9], Some(40.0));
    }

    #[test]
    fn fills_columns_narrower_than_the_sample_interval() {
        let now = 60_000;
        // 60 columns of 1 s, samples every 3 s: the columns between are filled.
        let pts: Vec<_> = (1..=20).map(|i| point(i * 3_000, 50.0)).collect();
        let cols = bucket(&pts, now, 60_000, 60, |p| Some(p.cpu as f64), false);
        assert!(cols[3..].iter().all(|c| *c == Some(50.0)), "{cols:?}");
    }

    #[test]
    fn history_drops_old_points() {
        let mut h = History::new(1_000);
        h.push(point(0, 1.0));
        h.push(point(500, 2.0));
        h.push(point(1_600, 3.0));
        assert_eq!(h.points().count(), 1);
    }

    #[test]
    fn restores_saved_samples_still_in_the_window() {
        let now = 10 * WINDOW_MS;
        let mut h = History::default();
        h.push(point(now - 1000, 9.0));
        let saved = vec![
            point(now - WINDOW_MS - 1, 1.0),
            point(now - 5000, 3.0),
            point(now - 6000, 2.0),
            point(now + 60_000, 4.0),
        ];
        h.restore(saved, now);
        let cpu: Vec<f32> = h.points().map(|p| p.cpu).collect();
        assert_eq!(cpu, [2.0, 3.0, 9.0]);
    }
}
