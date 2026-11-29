//! The dot-matrix look, as data: which dots are lit, in what color and how brightly. The terminal UI and the
//! desktop app only turn these dots into characters or circles.
//!
//! A graph has one column of dots per time slice; a fill has one dot per equal share of the disk or memory,
//! lit column by column from the left, bottom to top. Lit dots are drawn at two brightnesses with a few bright
//! sparks that twinkle; unlit dots are barely there, and columns without samples fainter still, so a gap is not
//! read as zero. (Look borrowed from github.com/govijr/fix-storage via the Brainhome dashboard.)

use crate::ramp::{self, Ramp, Rgb};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Column without samples: only a faint grid.
    Empty,
    /// Unlit dot.
    Idle,
    Dim,
    Bright,
    /// Twinkles; `phase` in 0–1 keeps neighbouring sparks out of step. `edge` sparks lead a fill.
    Spark {
        phase: f32,
        edge: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Dot {
    pub col: u16,
    /// Rows count from the baseline (the bottom, or the middle for a mirrored half).
    pub row: u16,
    pub kind: Kind,
    pub color: Rgb,
}

impl Dot {
    /// Opacity at `time` seconds (constant unless the dot is a spark).
    pub fn alpha(&self, time: f32, still: bool) -> f32 {
        match self.kind {
            Kind::Empty => 0.03,
            Kind::Idle => 0.06,
            Kind::Dim => 0.4,
            Kind::Bright => 0.85,
            Kind::Spark { phase, edge } => twinkle(time, phase, edge, still),
        }
    }

    /// Color at `time`: sparks are mostly the foreground tinted by the dot's color.
    pub fn tone(&self) -> Rgb {
        match self.kind {
            Kind::Spark { .. } => ramp::spark(self.color),
            Kind::Empty | Kind::Idle => ramp::theme::FG,
            _ => self.color,
        }
    }
}

pub fn twinkle(time: f32, phase: f32, edge: bool, still: bool) -> f32 {
    if still {
        return 0.9;
    }
    if edge {
        0.85 + 0.15 * (time * 2.0 + phase * 6.0).sin()
    } else {
        0.6 + 0.4 * (time * (0.8 + phase * 2.6) + phase * 40.0).sin()
    }
}

/// Stable pseudo-random number in [0, 1) for a grid position.
pub fn hash(a: i64, b: i64) -> f32 {
    let a = a as i32;
    let b = b as i32;
    let mut h = (a.wrapping_add(374_761_393)).wrapping_mul(668_265_263_u32 as i32)
        ^ (b.wrapping_add(1_274_126_177)).wrapping_mul(2_246_822_519_u32 as i32);
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(3_266_489_917_u32 as i32);
    ((h ^ ((h as u32) >> 16) as i32) as u32) as f32 / 4_294_967_296.0
}

fn lit_kind(seed: f32, spark_seed: f32) -> Kind {
    if seed < 0.5 {
        Kind::Dim
    } else if seed < 0.88 {
        Kind::Bright
    } else {
        Kind::Spark {
            phase: spark_seed,
            edge: false,
        }
    }
}

/// How a graph's dots are colored.
#[derive(Clone, Copy)]
pub enum Paint {
    /// Every row has its own color, by the value at the top of the row.
    Rows(Ramp),
    /// The whole column takes the color of its value (temperature: a hot stretch is red top to bottom).
    Column(Ramp),
}

/// The dots of a time graph. `columns` holds one value per column (`None` = no samples) on a scale of
/// `0..=max`; `first_id` is the absolute index of the first column so the sparks stay put as time scrolls.
/// `seed` separates stacked graphs (download and upload).
pub fn graph(
    columns: &[Option<f64>],
    rows: usize,
    max: f64,
    paint: Paint,
    first_id: i64,
    seed: i64,
) -> Vec<Dot> {
    let mut dots = Vec::with_capacity(columns.len() * rows);
    let (stops, by_column) = match paint {
        Paint::Rows(r) => (r, false),
        Paint::Column(r) => (r, true),
    };
    // Network ramps run 0–1 over the graph's height; the others are on the value's own scale (%, °C).
    let relative = stops[stops.len() - 1].0 <= 1.0;
    let row_tone: Vec<Rgb> = (0..rows)
        .map(|r| {
            let share = (r + 1) as f64 / rows as f64;
            ramp::at(stops, (if relative { share } else { share * max }) as f32)
        })
        .collect();
    for (i, value) in columns.iter().enumerate() {
        let id = first_id + i as i64;
        let Some(v) = *value else {
            dots.extend((0..rows).map(|r| Dot {
                col: i as u16,
                row: r as u16,
                kind: Kind::Empty,
                color: ramp::theme::FG,
            }));
            continue;
        };
        let n = ((v / max) * rows as f64).round() as usize;
        let lit = if v > 0.0 { n.clamp(1, rows) } else { 0 };
        let column_tone = by_column.then(|| ramp::at(stops, v as f32));
        for (r, &tone) in row_tone.iter().enumerate() {
            let kind = if r >= lit {
                Kind::Idle
            } else {
                lit_kind(
                    hash(id, r as i64 + 31 * seed),
                    hash(r as i64 + 101, id + 17),
                )
            };
            dots.push(Dot {
                col: i as u16,
                row: r as u16,
                kind,
                color: column_tone.unwrap_or(tone),
            });
        }
    }
    dots
}

/// A category block in a fill.
#[derive(Clone, Debug)]
pub struct Segment {
    pub name: String,
    pub size: f64,
    pub color: Rgb,
}

/// Split `lit` dots between segments by size (largest remainder), at least one each when there is room.
pub fn allot(sizes: &[f64], lit: usize) -> Vec<usize> {
    let total: f64 = sizes.iter().sum();
    if total <= 0.0 || lit == 0 {
        return vec![0; sizes.len()];
    }
    let exact: Vec<f64> = sizes.iter().map(|s| s / total * lit as f64).collect();
    let mut counts: Vec<usize> = exact.iter().map(|e| e.floor() as usize).collect();
    let mut left = lit - counts.iter().sum::<usize>();
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|&a, &b| (exact[b] - counts[b] as f64).total_cmp(&(exact[a] - counts[a] as f64)));
    for i in order {
        if left == 0 {
            break;
        }
        counts[i] += 1;
        left -= 1;
    }
    if lit >= sizes.len() {
        for i in 0..counts.len() {
            if counts[i] == 0 && sizes[i] > 0.0 {
                let big = (0..counts.len()).max_by_key(|&j| counts[j]).unwrap();
                if counts[big] > 1 {
                    counts[big] -= 1;
                    counts[i] += 1;
                }
            }
        }
    }
    counts
}

/// The dots of a fill: `share` (0–1) of `cols × rows` lit column by column. With segments the lit dots are
/// split into one block per segment in its color; without, each column takes its place on `fallback`.
/// The last column's worth of lit dots are sparks, the very last two burning brightest.
pub fn fill(
    cols: usize,
    rows: usize,
    share: f64,
    segments: &[Segment],
    fallback: Ramp,
) -> Vec<Dot> {
    let total = cols * rows;
    let lit = ((share.clamp(0.0, 1.0)) * total as f64).round() as usize;
    let owner: Option<Vec<usize>> = (!segments.is_empty()).then(|| {
        let counts = allot(&segments.iter().map(|s| s.size).collect::<Vec<_>>(), lit);
        counts
            .iter()
            .enumerate()
            .flat_map(|(s, &n)| std::iter::repeat_n(s, n))
            .collect()
    });
    let scale = fallback[fallback.len() - 1].0;
    let mut dots = Vec::with_capacity(total);
    for col in 0..cols {
        let ramp_tone = ramp::at(fallback, ((col as f32 + 0.5) / cols as f32) * scale);
        for row in 0..rows {
            let i = col * rows + row;
            let (c, r) = (col as i64, row as i64);
            let color = owner
                .as_ref()
                .and_then(|o| o.get(i))
                .map_or(ramp_tone, |&s| segments[s].color);
            let kind = if i >= lit {
                Kind::Idle
            } else if i + rows >= lit {
                Kind::Spark {
                    phase: hash(r + 101, c + 17),
                    edge: i + 2 >= lit,
                }
            } else {
                lit_kind(hash(c, r), hash(r + 101, c + 17))
            };
            dots.push(Dot {
                col: col as u16,
                row: row as u16,
                kind,
                color,
            });
        }
    }
    dots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_stable_and_in_range() {
        for a in -50..50 {
            for b in 0..20 {
                let h = hash(a, b);
                assert!((0.0..1.0).contains(&h));
                assert_eq!(h, hash(a, b));
            }
        }
        assert_ne!(hash(1, 2), hash(2, 1));
    }

    #[test]
    fn graph_lights_rows_by_value_and_marks_gaps() {
        let dots = graph(
            &[Some(50.0), None, Some(0.0), Some(1.0)],
            10,
            100.0,
            Paint::Rows(ramp::CPU),
            0,
            0,
        );
        let lit = |col| {
            dots.iter()
                .filter(|d| d.col == col && !matches!(d.kind, Kind::Idle | Kind::Empty))
                .count()
        };
        assert_eq!(lit(0), 5);
        assert!(
            dots.iter()
                .filter(|d| d.col == 1)
                .all(|d| d.kind == Kind::Empty)
        );
        assert_eq!(lit(2), 0);
        assert_eq!(lit(3), 1, "any non-zero value lights one dot");
    }

    #[test]
    fn allot_splits_by_size_and_keeps_small_segments_visible() {
        assert_eq!(allot(&[1.0, 1.0], 10), vec![5, 5]);
        assert_eq!(allot(&[1000.0, 1.0], 10), vec![9, 1]);
        assert_eq!(allot(&[1.0, 2.0], 0), vec![0, 0]);
        assert_eq!(allot(&[3.0, 1.0], 5).iter().sum::<usize>(), 5);
    }

    #[test]
    fn fill_lights_share_and_sparks_the_edge() {
        let dots = fill(10, 4, 0.5, &[], ramp::DISK);
        let lit: Vec<_> = dots.iter().filter(|d| d.kind != Kind::Idle).collect();
        assert_eq!(lit.len(), 20);
        assert!(lit.iter().all(|d| d.col < 5));
        assert_eq!(
            dots.iter()
                .filter(|d| matches!(d.kind, Kind::Spark { edge: true, .. }))
                .count(),
            2
        );
    }
}
