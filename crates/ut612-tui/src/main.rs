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
use ratatui::widgets::{Axis, Block, Borders, Chart, Dataset, GraphType};
use ratatui::{DefaultTerminal, Frame};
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

// The GUI's colours.
const NIGHT: Color = Color::Rgb(0x03, 0x04, 0x07);
const RAISED: Color = Color::Rgb(0x16, 0x1c, 0x28);
const HAIRLINE: Color = Color::Rgb(0x26, 0x2c, 0x36);
const DIM: Color = Color::Rgb(0x71, 0x7a, 0x8a);
const STONE: Color = Color::Rgb(0xac, 0xb1, 0xbb);
const INK: Color = Color::Rgb(0xf4, 0xf5, 0xf8);
const LIME: Color = Color::Rgb(0xd4, 0xff, 0x24);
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
    f.render_widget(Block::new().bg(NIGHT).fg(INK), f.area());
    let live = screen.problem.is_none() && screen.reading.is_some();
    let [bar, _, body, _, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .margin(1)
    .horizontal_margin(2)
    .areas(f.area());

    let dot = Span::raw("● ").fg(if live { LIME } else { PROBLEM });
    f.render_widget(Line::from(vec![dot, "UT612".into()]), bar);
    let foot_text = match &screen.problem {
        Some(problem) => Line::from(problem.as_str()).fg(PROBLEM),
        None => Line::from(vec!["q".fg(STONE), " quit".fg(DIM)]),
    };
    f.render_widget(foot_text, foot);

    let Some(reading) = &screen.reading else {
        return;
    };
    // A value on screen while something is wrong is an old one.
    let (ink, soft) = if live { (INK, STONE) } else { (DIM, DIM) };
    let [heading, _, value, _, secondary, _, graph] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(body);

    let quantity = reading.primary.quantity.map(|q| q.to_string());
    f.render_widget(Line::from(quantity.unwrap_or_default()).fg(STONE), heading);
    f.render_widget(tags(reading).right_aligned(), heading);
    big(f, value, &reading.primary.text, ink);
    if reading.secondary.state != State::Blank {
        f.render_widget(
            Line::from(reading.secondary.to_string()).fg(soft),
            secondary,
        );
    }
    trend(f, graph, &screen.trend);
}

/// Frequency and modes, as chips: ` 120 Hz   AUTO `.
fn tags(reading: &Reading) -> Line<'static> {
    let mut tags = vec![];
    if let Some(hz) = reading.frequency {
        let text = if hz >= 1000 {
            format!("{} kHz", hz / 1000)
        } else {
            format!("{hz} Hz")
        };
        tags.push((text, STONE));
    }
    for (on, name) in [
        (reading.auto_lcr, "AUTO"),
        (reading.hold, "HOLD"),
        (reading.relative, "REL"),
        (reading.calibrating, "CAL"),
        (reading.sorting, "SORT"),
    ] {
        if on {
            tags.push((name.to_string(), LIME));
        }
    }
    let mut spans = vec![];
    for (i, (text, color)) in tags.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::raw(format!(" {text} ")).fg(color).bg(RAISED));
    }
    Line::from(spans)
}

/// Digits three rows high, drawn like a meter's segments.
fn glyph(c: char) -> Option<[&'static str; 3]> {
    Some(match c {
        '0' | 'O' => ["█▀▀█", "█  █", "█▄▄█"],
        '1' => ["   █", "   █", "   █"],
        '2' => ["▀▀▀█", "█▀▀▀", "█▄▄▄"],
        '3' => ["▀▀▀█", " ▀▀█", "▄▄▄█"],
        '4' => ["█  █", "▀▀▀█", "   █"],
        '5' => ["█▀▀▀", "▀▀▀█", "▄▄▄█"],
        '6' => ["█▀▀▀", "█▀▀█", "█▄▄█"],
        '7' => ["▀▀▀█", "   █", "   █"],
        '8' => ["█▀▀█", "█▀▀█", "█▄▄█"],
        '9' => ["█▀▀█", "▀▀▀█", "▄▄▄█"],
        'L' => ["█   ", "█   ", "█▄▄▄"],
        '-' => ["    ", "▀▀▀▀", "    "],
        '.' => [" ", " ", "▄"],
        _ => return None,
    })
}

/// The number in large digits with its unit beside it, as on the display: at
/// twice the size where that fits, and as plain text where neither does or it
/// has other characters.
fn big(f: &mut Frame, area: Rect, text: &str, ink: Color) {
    let (number, unit) = text.split_once(' ').unwrap_or((text, ""));
    let rows = number
        .chars()
        .map(glyph)
        .collect::<Option<Vec<_>>>()
        .and_then(|glyphs| {
            [2, 1]
                .into_iter()
                .map(|scale| digits(&glyphs, scale))
                .find(|rows| {
                    rows.len() <= area.height as usize
                        && rows[0].chars().count() + unit.chars().count() <= area.width as usize
                })
        });
    let Some(mut rows) = rows else {
        f.render_widget(Line::from(text.to_string()).bold().fg(ink), area);
        return;
    };
    if let Some(last) = rows.last_mut() {
        last.push_str(unit);
    }
    for (y, row) in rows.into_iter().enumerate() {
        let line = Rect {
            y: area.y + y as u16,
            height: 1,
            ..area
        };
        f.render_widget(Line::from(row).fg(ink), line);
    }
}

/// The glyphs side by side, each pixel `scale` times as wide and high: rows of
/// half blocks, two pixels to a character.
fn digits(glyphs: &[[&str; 3]], scale: usize) -> Vec<String> {
    // Pixels, top to bottom: each character holds an upper and a lower one. A
    // blank column after each glyph spaces them, and the last from the unit.
    let mut pixels: Vec<Vec<bool>> = vec![vec![]; 6];
    for g in glyphs {
        for (row, part) in g.iter().enumerate() {
            for ch in part.chars().chain([' ']) {
                let (upper, lower) = match ch {
                    '█' => (true, true),
                    '▀' => (true, false),
                    '▄' => (false, true),
                    _ => (false, false),
                };
                pixels[2 * row].extend(std::iter::repeat_n(upper, scale));
                pixels[2 * row + 1].extend(std::iter::repeat_n(lower, scale));
            }
        }
    }
    let scaled: Vec<&Vec<bool>> = pixels.iter().flat_map(|row| [row].repeat(scale)).collect();
    scaled
        .chunks(2)
        .map(|pair| {
            (0..pair[0].len())
                .map(|x| match (pair[0][x], pair[1][x]) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                })
                .collect()
        })
        .collect()
}

/// The primary value over the last readings, between the lowest and highest,
/// with each one's text above and below.
fn trend(f: &mut Frame, area: Rect, trend: &VecDeque<(f64, String)>) {
    if area.height < 5 || trend.is_empty() {
        return;
    }
    let [high_label, plot, low_label] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);
    let (low, high) = trend.iter().fold((&trend[0], &trend[0]), |(lo, hi), p| {
        (
            if p.0 < lo.0 { p } else { lo },
            if p.0 > hi.0 { p } else { hi },
        )
    });
    f.render_widget(Line::from(high.1.as_str()).fg(DIM), high_label);
    f.render_widget(Line::from(low.1.as_str()).fg(DIM), low_label);
    f.render_widget(Line::from("now").fg(DIM).right_aligned(), low_label);

    let frame = Block::new()
        .borders(Borders::TOP | Borders::BOTTOM)
        .border_style(Style::new().fg(HAIRLINE));
    let inside = frame.inner(plot);
    f.render_widget(frame, plot);
    if trend.len() < 2 {
        return;
    }
    let points: Vec<(f64, f64)> = trend
        .iter()
        .enumerate()
        .map(|(i, (value, _))| (i as f64, *value))
        .collect();
    // Room above and below, also for a flat line.
    let pad = ((high.0 - low.0) * 0.1)
        .max(high.0.abs() * 1e-4)
        .max(f64::MIN_POSITIVE);
    let data = Dataset::default()
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(Style::new().fg(LIME))
        .data(&points);
    let chart = Chart::new(vec![data])
        .bg(NIGHT)
        .x_axis(Axis::default().bounds([0.0, (trend.len() - 1) as f64]))
        .y_axis(Axis::default().bounds([low.0 - pad, high.0 + pad]));
    f.render_widget(chart, inside);
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    /// "Cs 87.25, ESR 0.6, 120 Hz", from the recordings.
    const FRAME: [u8; 17] = [
        0x00, 0x0d, 0x01, 0x38, 0x00, 0x02, 0x22, 0x15, 0x5a, 0x00, 0x03, 0x00, 0x41, 0x0a, 0x80,
        0x0d, 0x0a,
    ];

    fn settled() -> Screen {
        let mut screen = Screen::default();
        let mut reading = Reading::decode(&FRAME).unwrap();
        reading.hold = false;
        reading.auto_lcr = true;
        for i in 0..120 {
            let micro = 87.25 - 9.0 * (-(i as f64) / 15.0).exp();
            reading.primary.value = Some(micro * 1e-6);
            reading.primary.text = format!("{micro:.2} µF");
            screen.take(News::Reading(reading.clone()));
        }
        screen
    }

    fn text(screen: &Screen) -> String {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| draw(f, screen)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect()
    }

    #[test]
    fn shows_the_reading_and_its_last_values() {
        let shown = text(&settled());
        for part in [
            "UT612",
            "Cs",
            " 120 Hz ",
            " AUTO ",
            "ESR 0.65 Ω",
            "78.25 µF",
            "87.25 µF",
            "now",
            "q quit",
        ] {
            assert!(shown.contains(part), "no {part:?} in\n{shown}");
        }
    }

    #[test]
    fn a_problem_replaces_the_help() {
        let mut screen = settled();
        screen.take(News::Problem("the meter sends nothing".into()));
        let shown = text(&screen);
        assert!(shown.contains("the meter sends nothing"), "{shown}");
        assert!(!shown.contains("q quit"), "{shown}");
    }
}
