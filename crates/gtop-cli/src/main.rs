//! gtop: a dot-matrix system monitor for the terminal (free). The desktop app shares its core.

mod draw;
mod ui;

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use clap::Parser;
use gtop_core::{History, Point, Sampler, Snapshot, format};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

#[derive(Parser)]
#[command(
    name = "gtop",
    version,
    about = "CPU, memory, GPU, temperature, storage and network as dot-matrix graphs"
)]
struct Args {
    /// Print one reading as JSON and exit.
    #[arg(long, conflicts_with = "once")]
    json: bool,
    /// Print one reading as text and exit.
    #[arg(long)]
    once: bool,
    /// Milliseconds between readings.
    #[arg(long, default_value_t = 1000, value_parser = clap::value_parser!(u64).range(250..=60_000))]
    interval: u64,
    /// Keep the dots still (no twinkle).
    #[arg(long)]
    still: bool,
    /// Development: sample for a few seconds, then write the dashboard as an HTML page (for screenshots).
    #[arg(long, hide = true, value_name = "FILE")]
    render_html: Option<std::path::PathBuf>,
    /// Size for --render-html, as COLSxROWS.
    #[arg(long, hide = true, default_value = "200x50")]
    size: String,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    if let Some(path) = &args.render_html {
        return render_html(path, &args.size, args.interval);
    }
    if args.json || args.once {
        let mut sampler = Sampler::new()?;
        sampler.warm_up();
        let snap = sampler.sample();
        if args.json {
            println!("{}", serde_json::to_string_pretty(&snap)?);
        } else {
            print!("{}", summary(&snap));
        }
        return Ok(());
    }
    run(args)
}

fn run(args: Args) -> Result<(), Box<dyn std::error::Error>> {
    // Readings come from their own thread so a slow sensor never stalls the screen.
    let (tx, rx) = mpsc::channel::<Snapshot>();
    let interval = Duration::from_millis(args.interval);
    // The sampler holds GPU driver handles that stay on the thread that opened them.
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    thread::spawn(move || {
        let mut sampler = match Sampler::new() {
            Ok(s) => {
                let _ = ready_tx.send(Ok(()));
                s
            }
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
        };
        sampler.warm_up();
        loop {
            let started = Instant::now();
            if tx.send(sampler.sample()).is_err() {
                return;
            }
            thread::sleep(interval.saturating_sub(started.elapsed()));
        }
    });

    ready_rx.recv()??;
    let mut terminal = ratatui::init();
    let started = Instant::now();
    let mut history = History::default();
    let mut last: Option<Snapshot> = None;
    let result = loop {
        while let Ok(snap) = rx.try_recv() {
            history.push(Point::from(&snap));
            last = Some(snap);
        }
        let time = started.elapsed().as_secs_f32();
        if let Err(e) = terminal.draw(|f| ui::draw(f, last.as_ref(), &history, time, args.still)) {
            break Err(e.into());
        }
        // About 8 frames a second keeps the twinkle smooth and costs next to nothing.
        match event::poll(Duration::from_millis(125)) {
            Ok(true) => match event::read() {
                Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                    let ctrl_c =
                        k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL);
                    if ctrl_c || matches!(k.code, KeyCode::Char('q') | KeyCode::Esc) {
                        break Ok(());
                    }
                }
                Ok(_) => {}
                Err(e) => break Err(e.into()),
            },
            Ok(false) => {}
            Err(e) => break Err(e.into()),
        }
    };
    ratatui::restore();
    result
}

fn render_html(
    path: &std::path::Path,
    size: &str,
    interval: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;
    let (w, h) = size.split_once('x').ok_or("size is COLSxROWS")?;
    let (w, h): (u16, u16) = (w.parse()?, h.parse()?);
    let mut sampler = Sampler::new()?;
    sampler.warm_up();
    let mut history = History::default();
    let mut snap = sampler.sample();
    for _ in 0..8 {
        history.push(Point::from(&snap));
        thread::sleep(Duration::from_millis(interval));
        snap = sampler.sample();
    }
    history.push(Point::from(&snap));
    let mut terminal = ratatui::Terminal::new(TestBackend::new(w, h))?;
    terminal.draw(|f| ui::draw(f, Some(&snap), &history, 1.0, false))?;
    let buf = terminal.backend().buffer();
    let hex = |c: Color, dflt: &str| match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => dflt.to_string(),
    };
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><body style='margin:0;background:#000'><pre style='margin:0;font:14px/1.2 \"DejaVu Sans Mono\",monospace'>",
    );
    for y in 0..h {
        for x in 0..w {
            let cell = &buf[(x, y)];
            let bold = if cell.modifier.contains(ratatui::style::Modifier::BOLD) {
                "font-weight:bold;"
            } else {
                ""
            };
            let sym = cell.symbol().replace('&', "&amp;").replace('<', "&lt;");
            html.push_str(&format!(
                "<span style='color:{};background:{};{bold}'>{sym}</span>",
                hex(cell.fg, "#f5f5f5"),
                hex(cell.bg, "#000")
            ));
        }
        html.push('\n');
    }
    html.push_str("</pre>");
    std::fs::write(path, html)?;
    Ok(())
}

fn summary(s: &Snapshot) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let opt = |v: Option<f32>, unit: &str| v.map_or("—".into(), |v| format!("{v:.0}{unit}"));
    let cores = match s.cpu.core_split {
        Some((p, e)) => format!("{p}P + {e}E cores"),
        None => format!("{} threads", s.cpu.threads),
    };
    let _ = writeln!(
        out,
        "CPU          {:.0}%  {} · {cores} · {} MHz",
        s.cpu.usage, s.cpu.model, s.cpu.mhz
    );
    if let Some([a, b, c]) = s.cpu.load {
        let _ = writeln!(out, "Load         {a:.2} {b:.2} {c:.2}");
    }
    let m = &s.memory;
    let _ = writeln!(
        out,
        "Memory       {} of {} ({:.0}%) · available {} · swap {} / {}",
        format::bytes(m.used as f64),
        format::bytes(m.total as f64),
        m.used_percent(),
        format::bytes(m.available as f64),
        format::bytes(m.swap_used as f64),
        format::bytes(m.swap_total as f64)
    );
    match &s.gpu {
        Some(g) if g.sleeping => {
            let _ = writeln!(out, "GPU          {} · sleeping", g.name);
        }
        Some(g) => {
            let vram = match (g.vram_used, g.vram_total) {
                (Some(u), Some(t)) => format!(
                    " · VRAM {} / {}",
                    format::bytes(u as f64),
                    format::bytes(t as f64)
                ),
                _ => String::new(),
            };
            let temp = g
                .temperature
                .map_or(String::new(), |t| format!(" · {t:.0}°C"));
            let _ = writeln!(
                out,
                "GPU          {} {}{vram}{temp}",
                opt(g.usage, "%"),
                g.name
            );
        }
        None => {
            let _ = writeln!(out, "GPU          —");
        }
    }
    let t = &s.temperature;
    let fans: String = t
        .fans
        .iter()
        .map(|f| match f.off() {
            true => format!(" · {} off", f.label),
            false => format!(" · {} {} rpm", f.label, f.rpm),
        })
        .collect();
    let _ = writeln!(
        out,
        "Temperature  {}{}{fans}",
        opt(t.headline(), "°C"),
        t.headline_label()
            .map_or(String::new(), |l| format!(" ({l})"))
    );
    if let Some(d) = &s.disk {
        let _ = writeln!(
            out,
            "Storage      {} free of {} on {}",
            format::bytes(d.available as f64),
            format::bytes(d.total as f64),
            d.mount
        );
    }
    let n = &s.network;
    let _ = writeln!(
        out,
        "Network      ▼ {}  ▲ {}  ({})",
        format::rate(n.rx_rate),
        format::rate(n.tx_rate),
        n.interface.as_deref().unwrap_or("no physical adapter")
    );
    out
}
