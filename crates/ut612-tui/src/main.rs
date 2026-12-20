//! `ut612-tui`: the meter's readings, live, in the terminal.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use clap::Parser;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, Chart, Dataset, GraphType, Paragraph};
use ratatui::{DefaultTerminal, Frame};
use tui_big_text::{BigText, PixelSize};
use ut612::{Meter, Reading, State};

/// Show the meter's readings live. Turn on USB mode on the meter first.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Path of the meter, e.g. /dev/hidraw3. Only needed if several devices
    /// have its USB ID.
    #[arg(long, short, env = "UT612_DEVICE")]
    device: Option<String>,
}

/// How many readings the graph shows: a minute's worth, at five a second.
const SPAN: usize = 300;
const ACCENT: Color = Color::Rgb(0xd4, 0xff, 0x24);
const DIM: Color = Color::DarkGray;
const PROBLEM: Color = Color::Rgb(0xff, 0x7e, 0x77);

fn main() -> std::io::Result<()> {
    let cli = Cli::parse();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || follow(cli.device, tx));
    ratatui::run(|terminal| run(terminal, rx))
}

/// What the reading thread found.
enum News {
    Reading(Reading),
    Problem(String),
}

/// Read the meter until the screen goes away, opening it again whenever it
/// was not there or went away.
fn follow(device: Option<String>, tx: Sender<News>) {
    loop {
        let opened = match &device {
            Some(path) => Meter::open_path(path),
            None => Meter::open(),
        };
        let mut meter = match opened {
            Ok(meter) => meter,
            Err(e) => {
                if tx.send(News::Problem(e.to_string())).is_err() {
                    return;
                }
                thread::sleep(Duration::from_secs(1));
                continue;
            }
        };
        loop {
            let news = match meter.next_reading() {
                Ok(reading) => News::Reading(reading),
                // Still connected: a meter in USB mode again, or the next
                // frame, can come.
                Err(e @ (ut612::Error::Silent | ut612::Error::UnknownCode { .. })) => {
                    News::Problem(e.to_string())
                }
                Err(e) => {
                    let _ = tx.send(News::Problem(e.to_string()));
                    thread::sleep(Duration::from_secs(1));
                    break;
                }
            };
            if tx.send(news).is_err() {
                return;
            }
        }
    }
}

#[derive(Default)]
struct Screen {
    reading: Option<Reading>,
    /// Since the last reading, if anything went wrong.
    problem: Option<String>,
    /// Recent primary values of one kind, oldest first, with their text.
    trend: VecDeque<(f64, String)>,
}

impl Screen {
    fn take(&mut self, news: News) {
        match news {
            News::Problem(text) => self.problem = Some(text),
            News::Reading(reading) => {
                // A new quantity, unit or frequency starts a new graph.
                let kind = |r: &Reading| (r.primary.quantity, r.primary.unit, r.frequency);
                if self.reading.as_ref().map(kind) != Some(kind(&reading)) {
                    self.trend.clear();
                }
                if let Some(value) = reading.primary.value {
                    self.trend.push_back((value, reading.primary.text.clone()));
                }
                if self.trend.len() > SPAN {
                    self.trend.pop_front();
                }
                self.reading = Some(reading);
                self.problem = None;
            }
        }
    }
}

fn run(terminal: &mut DefaultTerminal, rx: Receiver<News>) -> std::io::Result<()> {
    let mut screen = Screen::default();
    loop {
        for news in rx.try_iter() {
            screen.take(news);
        }
        terminal.draw(|f| draw(f, &screen))?;
        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
        {
            let ctrl_c =
                key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
            if key.kind == KeyEventKind::Press
                && (ctrl_c || matches!(key.code, KeyCode::Char('q') | KeyCode::Esc))
            {
                return Ok(());
            }
        }
    }
}

fn draw(f: &mut Frame, screen: &Screen) {
    let title = Line::from(vec![" ut612 ".bold().fg(ACCENT)]);
    let help = Line::from(vec![" q ".bold(), "quit ".fg(DIM)]);
    let block = Block::bordered()
        .border_style(Style::new().fg(DIM))
        .title(title)
        .title_bottom(help);
    let area = block.inner(f.area());
    f.render_widget(block, f.area());

    let [top, value, secondary, _, graph, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(8),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .horizontal_margin(1)
    .areas(area);

    let Some(reading) = &screen.reading else {
        let waiting = screen
            .problem
            .as_deref()
            .unwrap_or("Waiting for the meter…");
        f.render_widget(Paragraph::new(waiting).fg(PROBLEM), top);
        return;
    };
    // A value on screen while something is wrong is an old one.
    let stale = screen.problem.is_some();
    let ink = if stale { DIM } else { Color::Reset };

    f.render_widget(Paragraph::new(heading(reading)), top);
    big(f, value, &reading.primary.text, ink);
    if reading.secondary.state != State::Blank {
        f.render_widget(
            Paragraph::new(reading.secondary.to_string()).fg(ink),
            secondary,
        );
    }
    trend(f, graph, &screen.trend);
    if let Some(problem) = &screen.problem {
        f.render_widget(Paragraph::new(problem.as_str()).fg(PROBLEM), status);
    }
}

/// `Cs   120 Hz  AUTO  HOLD`
fn heading(reading: &Reading) -> Line<'static> {
    let mut spans = vec![];
    if let Some(quantity) = reading.primary.quantity {
        spans.push(quantity.to_string().bold());
        spans.push("   ".into());
    }
    if let Some(hz) = reading.frequency {
        let text = if hz >= 1000 {
            format!("{} kHz", hz / 1000)
        } else {
            format!("{hz} Hz")
        };
        spans.push(text.into());
    }
    for (on, name) in [
        (reading.auto_lcr, "AUTO"),
        (reading.hold, "HOLD"),
        (reading.relative, "REL"),
        (reading.calibrating, "CAL"),
        (reading.sorting, "SORT"),
    ] {
        if on {
            spans.push("  ".into());
            spans.push(Span::raw(name).fg(ACCENT).bold());
        }
    }
    Line::from(spans)
}

/// The text in large letters, as large as fits.
fn big(f: &mut Frame, area: Rect, text: &str, ink: Color) {
    let chars = text.chars().count() as u16;
    let size = [
        (PixelSize::Full, 8, 8),
        (PixelSize::HalfHeight, 8, 4),
        (PixelSize::Quadrant, 4, 4),
    ]
    .into_iter()
    .find(|&(_, w, h)| chars * w <= area.width && h <= area.height);
    match size {
        Some((pixel_size, ..)) => {
            let big = BigText::builder()
                .pixel_size(pixel_size)
                .style(Style::new().fg(ink))
                .lines(vec![text.to_string().into()])
                .build();
            f.render_widget(big, area);
        }
        None => f.render_widget(Paragraph::new(text.to_string()).bold().fg(ink), area),
    }
}

/// The primary value over the last readings, between the lowest and highest.
fn trend(f: &mut Frame, area: Rect, trend: &VecDeque<(f64, String)>) {
    if area.height < 4 || trend.len() < 2 {
        return;
    }
    let points: Vec<(f64, f64)> = trend
        .iter()
        .enumerate()
        .map(|(i, (value, _))| (i as f64, *value))
        .collect();
    let (low, high) = trend.iter().fold((&trend[0], &trend[0]), |(lo, hi), p| {
        (
            if p.0 < lo.0 { p } else { lo },
            if p.0 > hi.0 { p } else { hi },
        )
    });
    // Room above and below, also for a flat line.
    let pad = ((high.0 - low.0) * 0.1)
        .max(high.0.abs() * 1e-4)
        .max(f64::MIN_POSITIVE);
    let data = Dataset::default()
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(Style::new().fg(ACCENT))
        .data(&points);
    let chart = Chart::new(vec![data])
        .x_axis(
            Axis::default()
                .bounds([0.0, (trend.len() - 1) as f64])
                .labels(["", "now"])
                .style(Style::new().fg(DIM)),
        )
        .y_axis(
            Axis::default()
                .bounds([low.0 - pad, high.0 + pad])
                .labels([low.1.as_str(), high.1.as_str()])
                .style(Style::new().fg(DIM)),
        );
    f.render_widget(chart, area);
}
