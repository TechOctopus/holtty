//! The Temperature page, opened from the Temperature card: every sensor with its reading and its range over
//! the last 10 minutes, the fans, and the processes using the most CPU, which is what heats the machine.

use std::collections::{HashMap, VecDeque};

use gpui::{Context, Div, div, prelude::*, px};
use gtop_core::Snapshot;
use gtop_core::procs::Process;
use gtop_core::ramp;
use gtop_core::sampler::Temperature;
use gtop_core::view::sensor_label;

use super::kit::{
    self, card, cell, columns, dots, empty, fg, head, headline, muted, name_cell, row, small,
    subhead,
};
use super::processes::{self, percent};
use crate::Dashboard;
use crate::theme::{space, text};
use crate::widgets::color;

/// Readings kept per sensor: 10 minutes at one a second.
const KEPT: usize = 600;
/// Busiest processes listed.
const BUSIEST: usize = 6;
/// Column widths after the name: dots, reading, 10-minute range.
const COLS: [f32; 3] = [84., 64., 96.];

/// Every sensor's recent readings, by its label.
#[derive(Default)]
pub struct TempLog {
    sensors: HashMap<String, VecDeque<f32>>,
}

impl TempLog {
    pub fn record(&mut self, t: &Temperature) {
        for s in &t.sensors {
            let log = self.sensors.entry(s.label.clone()).or_default();
            if log.len() == KEPT {
                log.pop_front();
            }
            log.push_back(s.celsius);
        }
    }

    /// The lowest and highest reading of a sensor over the last 10 minutes.
    fn range(&self, label: &str) -> Option<(f32, f32)> {
        let log = self.sensors.get(label)?;
        let lo = log.iter().copied().reduce(f32::min)?;
        let hi = log.iter().copied().reduce(f32::max)?;
        Some((lo, hi))
    }
}

impl Dashboard {
    pub(super) fn temperature_page(
        &self,
        snap: &Snapshot,
        time: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = &snap.temperature;
        let log = &self.pages.temps;
        let mut rest = vec![t.headline_label().map(sensor_label).unwrap_or_default()];
        if t.cpu.is_some()
            && let (Some(h), Some(label)) = (t.hottest, &t.hottest_label)
            && Some(label.as_str()) != t.headline_label()
        {
            rest.push(format!("hottest {} at {h:.0}°C", sensor_label(label)));
        }
        let summary = card().child(headline(
            t.headline().map_or("–".into(), |v| format!("{v:.0}°C")),
            rest,
        ));

        // Sensors, hottest first, each with a 0–100 °C meter and its range over the last 10 minutes.
        let sensors = card()
            .child(subhead("Sensors").mx(px(0.)).mb(space::M))
            .when(t.sensors.is_empty(), |el| {
                el.child(empty(
                    "This system reports no temperature sensors gtop can read.",
                ))
            })
            .when(!t.sensors.is_empty(), |el| {
                el.child(head(&[
                    ("Sensor", 0.),
                    ("", COLS[0]),
                    ("Now", COLS[1]),
                    ("10 min", COLS[2]),
                ]))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .border_t_1()
                        .border_color(kit::border())
                        .children(t.sensors.iter().map(|s| {
                            let tone = ramp::at(ramp::TEMP, s.celsius);
                            let range = log.range(&s.label).map_or(String::new(), |(lo, hi)| {
                                if hi - lo < 1.0 {
                                    "steady".into()
                                } else {
                                    format!("{lo:.0}–{hi:.0}°C")
                                }
                            });
                            let name = sensor_label(&s.label);
                            let main = columns()
                                .child(div().flex_1().min_w(px(0.)).child(name_cell(
                                    "thermometer",
                                    name.clone(),
                                    fg(),
                                )))
                                .child(div().w(px(COLS[0])).flex_shrink_0().child(dots(
                                    s.celsius as f64,
                                    100.0,
                                    tone,
                                    6.,
                                )))
                                .child(
                                    cell(COLS[1])
                                        .text_color(color(tone))
                                        .child(format!("{:.0}°C", s.celsius)),
                                )
                                .child(small(COLS[2], range));
                            // The full name when the short one dropped part of it.
                            let lines = if name != s.label {
                                vec![div().child(s.label.clone())]
                            } else {
                                Vec::new()
                            };
                            row(main, lines)
                        })),
                )
            });

        let fans = (!t.fans.is_empty()).then(|| {
            card().child(subhead("Fans").mx(px(0.)).mb(space::M)).child(
                div()
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(kit::border())
                    .children(t.fans.iter().map(|f| {
                        let speed = if f.off() {
                            "Off".to_string()
                        } else {
                            format!("{} rpm", f.rpm)
                        };
                        let main = columns()
                            .child(div().flex_1().min_w(px(0.)).child(name_cell(
                                "fan",
                                f.label.clone(),
                                fg(),
                            )))
                            .child(div().w(px(COLS[0])).flex_shrink_0().child(dots(
                                f.duty.unwrap_or(0.0) as f64,
                                100.0,
                                ramp::at(ramp::TEMP, f.duty.unwrap_or(0.0)),
                                6.,
                            )))
                            .child(cell(COLS[1]).child(speed))
                            .child(small(
                                COLS[2],
                                f.duty
                                    .map_or(String::new(), |d| format!("driven at {d:.0}%")),
                            ));
                        row(main, Vec::new())
                    })),
            )
        });

        // What heats it: the processes using the most CPU now.
        let feed = self.pages.feed.as_ref();
        let loaded = feed.is_some_and(|f| f.loaded);
        let mut busiest: Vec<&Process> = feed.map(|f| f.list.iter().collect()).unwrap_or_default();
        busiest.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
        busiest.retain(|p| p.cpu >= 0.1);
        busiest.truncate(BUSIEST);
        let cores = self.cores;
        let top = busiest.first().map_or(0.0, |p| p.cpu as f64);
        let heat = card()
            .child(kit::headed(
                subhead("What heats it").mx(px(0.)).mb(px(0.)),
                if loaded { div() } else { kit::status("Loading", None, time) },
            ))
            .child(
                div()
                    .mt(space::XS)
                    .mb(space::M)
                    .text_size(text::META)
                    .text_color(muted())
                    .child(
                        "The CPU heats up with load: these processes use the most of it now. Open the GPU card for \
                         what keeps the GPU busy.",
                    ),
            )
            .when(!busiest.is_empty(), |el| {
                let c = processes::COLS;
                el.child(head(&[
                    ("Process", 0.),
                    ("CPU", c[0]),
                    ("", c[1]),
                    ("Memory", c[2]),
                    ("Up", c[3]),
                    ("", c[4]),
                ]))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .border_t_1()
                    .border_color(kit::border())
                    .children(busiest.iter().map(|p| {
                        let tone = ramp::at(ramp::CPU, (p.cpu * cores).min(100.0));
                        self.process_row(p, dots(p.cpu as f64, top, tone, 6.), cx)
                    }))
                    .when(!loaded, |el| el.child(kit::placeholder_rows(BUSIEST)))
                    .when(loaded && busiest.is_empty(), |el| {
                        el.child(empty(format!("Nothing is using more than {} of the CPU.", percent(0.1))))
                    }),
            );

        div()
            .child(summary)
            .children(self.note_line())
            .child(sensors)
            .children(fans)
            .child(heat)
    }
}
