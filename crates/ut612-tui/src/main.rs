//! `ut612-tui`: the meter's readings, live, in the terminal.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use clap::Parser;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, Borders, Chart, Dataset, GraphType, Paragraph, Wrap};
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
    Problem(ut612::Error),
}

/// What to do to get readings.
const STEPS: [&str; 2] = [
    "Plug the USB cable into the meter and the PC",
    "Press USB on the meter: it forgets this when switched off",
];

/// While there is no reading: a heading, and which of [`STEPS`] to do next
/// if the problem says.
fn advice(problem: Option<&ut612::Error>) -> (&'static str, Option<usize>) {
    match problem {
        None => ("Looking for the meter", None),
        Some(ut612::Error::NotFound) => ("Meter not connected", Some(0)),
        Some(ut612::Error::Silent) => ("Meter found, but not sending", Some(1)),
        Some(_) => ("Cannot read the meter", None),
    }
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
                if tx.send(News::Problem(e)).is_err() {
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
                    News::Problem(e)
                }
                Err(e) => {
                    let _ = tx.send(News::Problem(e));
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
    problem: Option<ut612::Error>,
    /// Recent primary values of one kind, oldest first, with their text.
    trend: VecDeque<(f64, String)>,
}

impl Screen {
    fn take(&mut self, news: News) {
        match news {
            News::Problem(e) => self.problem = Some(e),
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
    let start = Instant::now();
    loop {
        for news in rx.try_iter() {
            screen.take(news);
        }
        terminal.draw(|f| draw(f, &screen, start.elapsed().as_secs_f32()))?;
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

/// The screen, `t` seconds after start for what moves.
fn draw(f: &mut Frame, screen: &Screen, t: f32) {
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

    let dot = Span::raw("● ").fg(match (&screen.reading, &screen.problem) {
        (Some(_), None) => LIME,
        (None, None) => DIM,
        _ => PROBLEM,
    });
    f.render_widget(Line::from(vec![dot, "UT612".into()]), bar);
    let Some(reading) = &screen.reading else {
        f.render_widget(Line::from(vec!["q".fg(STONE), " quit".fg(DIM)]), foot);
        waiting(f, body, screen.problem.as_ref(), t);
        return;
    };
    let foot_text = match &screen.problem {
        Some(problem) => Line::from(problem.to_string()).fg(PROBLEM),
        None => Line::from(vec!["q".fg(STONE), " quit".fg(DIM)]),
    };
    f.render_widget(foot_text, foot);
    // A value on screen while something is wrong is an old one.
    let (ink, soft) = if live { (INK, STONE) } else { (DIM, DIM) };
    let [value_row, _, secondary, _, graph] = Layout::vertical([
        Constraint::Length(5),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(body);
    f.render_widget(tags(reading).right_aligned(), bar);

    // The quantity beside the value, at its top, as on the display.
    let quantity = reading
        .primary
        .quantity
        .map(|q| q.to_string())
        .unwrap_or_default();
    let width: usize = quantity
        .chars()
        .filter_map(glyph)
        .map(|g| g[0].chars().count() + 1)
        .sum();
    let [name, _, value] = Layout::horizontal([
        Constraint::Length(width as u16),
        Constraint::Length(if width > 0 { 2 } else { 0 }),
        Constraint::Min(0),
    ])
    .areas(value_row);
    big(f, name, &quantity, "", soft, &[Size::Small]);
    let (number, unit) = split_unit(&reading.primary.text);
    big(f, value, number, unit, ink, &[Size::Tall, Size::Small]);
    let second = &reading.secondary;
    if second.state != State::Blank {
        let (number, unit) = split_unit(&second.text);
        let text = match second.quantity {
            Some(quantity) => format!("{quantity} {number}"),
            None => number.to_string(),
        };
        big(f, secondary, &text, unit, soft, &[Size::Small]);
    }
    trend(f, graph, &screen.trend);
}

/// No reading yet: a plug, what is wrong, and the steps to fix it, centred.
fn waiting(f: &mut Frame, area: Rect, problem: Option<&ut612::Error>, t: f32) {
    let (title, next) = advice(problem);
    // The other problems are not about the steps: say what they are.
    let detail = match (problem, next) {
        (Some(e), None) => e.to_string(),
        _ => String::new(),
    };
    let [art, _, heading, _, steps, _, detail_row] = Layout::vertical([
        Constraint::Length(5),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(2),
    ])
    .flex(Flex::Center)
    .areas(area);
    for (y, line) in plug(next == Some(1), t, area.width).into_iter().enumerate() {
        let row = Rect {
            y: art.y + y as u16,
            height: 1,
            ..art
        };
        f.render_widget(line.centered(), row);
    }
    f.render_widget(Line::from(title).bold().centered(), heading);
    let detail = Paragraph::new(detail).wrap(Wrap { trim: true }).centered();
    f.render_widget(detail.fg(PROBLEM), detail_row);

    let lines: Vec<Line> = STEPS
        .iter()
        .enumerate()
        .flat_map(|(i, text)| {
            let (mark, ink, mark_ink) = match next {
                Some(n) if i < n => ("✓".to_string(), DIM, LIME),
                Some(n) if i == n => ((i + 1).to_string(), INK, LIME),
                Some(_) => ((i + 1).to_string(), DIM, DIM),
                None => ((i + 1).to_string(), STONE, STONE),
            };
            let line = Line::from(vec![
                Span::raw(format!(" {mark} ")).fg(mark_ink).bg(RAISED),
                Span::raw(format!("  {text}")).fg(ink),
            ]);
            [line, Line::default()]
        })
        .collect();
    let width = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let [steps] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(steps);
    for (y, line) in lines.into_iter().take(3).enumerate() {
        let row = Rect {
            y: steps.y + y as u16,
            height: 1,
            ..steps
        };
        f.render_widget(line, row);
    }
}

/// The plug's body, a little shorter than the socket.
const BODY: [&str; 5] = [
    "▄▄▄▄▄▄▄▄▄▄",
    "██████████",
    "██████████",
    "██████████",
    "▀▀▀▀▀▀▀▀▀▀",
];

/// Five rows: a plug moving toward its socket and back; once the meter is
/// found, the plug in it and the meter's USB key blinking.
fn plug(found: bool, t: f32, width: u16) -> Vec<Line<'static>> {
    // 1.8 s there and back, easing in and out, as in the GUI.
    let phase = 1.0 - (2.0 * (t / 1.8).fract() - 1.0).abs();
    let ease = phase * phase * (3.0 - 2.0 * phase);
    let gap = if found {
        0
    } else {
        1 + (9.0 * (1.0 - ease)).round() as usize
    };
    let cable = (width as usize).saturating_sub(48).min(28) / 2;
    let blink = ((t / 0.6) as u32).is_multiple_of(2);
    let wire = |row: usize| {
        let text = if row == 2 { "━" } else { " " };
        Span::raw(text.repeat(cable)).fg(HAIRLINE)
    };
    (0..5)
        .map(|row| {
            // The prongs, at rows 1 and 3, and the socket's holes facing them.
            let pin = row == 1 || row == 3;
            let (prong, hole) = if pin {
                ("██", "██")
            } else {
                ("  ", "  ")
            };
            let mut spans = vec![wire(row), Span::raw(BODY[row]).fg(STONE)];
            if found {
                // The prongs half in the socket.
                spans.push(Span::raw(prong).fg(STONE));
                let socket = if pin {
                    Span::raw(hole).fg(STONE)
                } else {
                    Span::raw("██").fg(HAIRLINE)
                };
                spans.push(socket);
            } else {
                spans.push(Span::raw(prong.repeat(2)).fg(STONE));
                spans.push(Span::raw(" ".repeat(gap)));
                spans.push(Span::raw(if pin { "  " } else { "██" }).fg(HAIRLINE));
            }
            spans.push(Span::raw("████████").fg(HAIRLINE));
            spans.push(wire(row));
            if found {
                let key = ["", "╭─────╮", "│ USB │", "╰─────╯", ""][row];
                spans.push(Span::raw(format!("    {key:7}")).fg(if blink { LIME } else { DIM }));
            }
            Line::from(spans)
        })
        .collect()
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

/// Digits, and the letters of the meter's names, three rows high, drawn like
/// a meter's segments.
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
        ' ' => [" ", " ", " "],
        'C' => ["█▀▀▀", "█   ", "█▄▄▄"],
        'D' => ["█▀▀▄", "█  █", "█▄▄▀"],
        'E' => ["█▀▀▀", "█▀▀ ", "█▄▄▄"],
        'Q' => ["█▀▀█ ", "█  █ ", "█▄▄█▄"],
        'R' => ["█▀▀█", "█▀█▀", "█  █"],
        'S' => ["█▀▀▀", "▀▀▀█", "▄▄▄█"],
        's' => ["    ", "█▀▀▀", "▄▄▄█"],
        'p' => ["    ", "█▀▀█", "█▀▀▀"],
        'θ' => ["▄▀▀▄", "█▀▀█", "▀▄▄▀"],
        // Units.
        'F' => ["█▀▀▀", "█▀▀ ", "█   "],
        'H' => ["█  █", "█▀▀█", "█  █"],
        'M' => ["█▄ ▄█", "█ ▀ █", "█   █"],
        'k' => ["█  ▄", "█▄▀ ", "█ ▀▄"],
        'm' => ["     ", "█▀█▀▄", "█ █ █"],
        'n' => ["    ", "█▀▀▄", "█  █"],
        'µ' => ["    ", "█  █", "█▀▀▀"],
        'Ω' => ["▄▀▀▀▀▄", "▀▄  ▄▀", "▀▀  ▀▀"],
        '%' => ["▀ ▄▀", " ▄▀ ", "▄▀ ▄"],
        '°' => ["█▀█", "▀▀▀", "   "],
        _ => return None,
    })
}

/// A value's number and its unit, as the meter writes them: `4.700 nF`,
/// `-87.5°`, `OL`.
fn split_unit(text: &str) -> (&str, &str) {
    match text.split_once(' ') {
        Some(parts) => parts,
        None => match text.strip_suffix('°') {
            Some(number) => (number, "°"),
            None => (text, ""),
        },
    }
}

/// How large to draw text.
#[derive(Clone, Copy)]
enum Size {
    /// Thin seven-segment digits five rows high, for the value.
    Tall,
    /// [`glyph`]s, three rows high.
    Small,
}

/// `text` in segment letters at the first of `sizes` that fits, and `unit`
/// after it at the small size, on its baseline as on the display. All as plain
/// text where nothing fits or a character has no glyph.
fn big(f: &mut Frame, area: Rect, text: &str, unit: &str, ink: Color, sizes: &[Size]) {
    let glyphs = |t: &str| t.chars().map(glyph).collect::<Option<Vec<_>>>();
    let small_unit = match glyphs(unit) {
        Some(g) if !g.is_empty() => Some(digits(&g)),
        _ => None,
    };
    // At each size: the unit in segments, then as plain text on the last row.
    let drawn = sizes.iter().filter_map(|size| match size {
        Size::Tall => segments(text),
        Size::Small => glyphs(text).map(|g| digits(&g)),
    });
    let plain = if unit.is_empty() {
        vec![]
    } else {
        vec![unit.to_string()]
    };
    let choices = drawn.flat_map(|rows| {
        [small_unit.clone(), Some(plain.clone())]
            .into_iter()
            .flatten()
            .map(move |u| (rows.clone(), u))
    });
    let fits = |(rows, unit): &(Vec<String>, Vec<String>)| {
        let unit_width = unit.first().map_or(0, |r| r.chars().count() + 1);
        rows.len() <= area.height as usize
            && rows[0].chars().count() + unit_width <= area.width as usize
    };
    let Some((rows, unit_rows)) = choices.into_iter().find(fits) else {
        let plain = format!("{text} {unit}");
        f.render_widget(Line::from(plain.trim().to_string()).bold().fg(ink), area);
        return;
    };
    // The unit's rows end with the text's.
    let below = rows.len() - unit_rows.len();
    for (y, row) in rows.into_iter().enumerate() {
        let unit = y.checked_sub(below).and_then(|i| unit_rows.get(i));
        let line = format!(" {}", unit.map_or("", |u| u.as_str()));
        let rect = Rect {
            y: area.y + y as u16,
            height: 1,
            ..area
        };
        f.render_widget(Line::from(row + &line).fg(ink), rect);
    }
}

/// The glyphs side by side, a blank column after each: three rows of half
/// blocks.
fn digits(glyphs: &[[&str; 3]]) -> Vec<String> {
    (0..3)
        .map(|row| glyphs.iter().map(|g| format!("{} ", g[row])).collect())
        .collect()
}

/// `text` in thin seven-segment digits, ten pixels high: five rows of half
/// blocks. `None` if a character has no segments.
fn segments(text: &str) -> Option<Vec<String>> {
    const W: usize = 6;
    const H: usize = 10;
    const MID: usize = 4;
    let mut pixels = vec![Vec::new(); H];
    for c in text.chars() {
        let mut glyph = match c {
            '.' => vec![vec![false; 2]; H],
            _ => vec![vec![false; W]; H],
        };
        // Segments a to g: top, upper right, lower right, bottom, lower left,
        // upper left, middle.
        let lit: &[u8] = match c {
            '0' | 'O' => b"abcdef",
            '1' => b"bc",
            '2' => b"abged",
            '3' => b"abgcd",
            '4' => b"fgbc",
            '5' => b"afgcd",
            '6' => b"afgecd",
            '7' => b"abc",
            '8' => b"abcdefg",
            '9' => b"abcdfg",
            '-' => b"g",
            'L' => b"fed",
            '.' => {
                glyph[H - 1][0] = true;
                b""
            }
            _ => return None,
        };
        for segment in lit {
            match segment {
                b'a' => glyph[0].fill(true),
                b'd' => glyph[H - 1].fill(true),
                b'g' => glyph[MID].fill(true),
                _ => {
                    let x = if b"bc".contains(segment) { W - 1 } else { 0 };
                    let ys = if b"bf".contains(segment) {
                        0..=MID
                    } else {
                        MID..=H - 1
                    };
                    for y in ys {
                        glyph[y][x] = true;
                    }
                }
            }
        }
        for (row, part) in pixels.iter_mut().zip(glyph) {
            row.extend(part);
            row.extend([false; 2]);
        }
    }
    Some(blocks(&pixels))
}

/// Rows of pixels as half blocks, two pixel rows to a character row.
fn blocks(pixels: &[Vec<bool>]) -> Vec<String> {
    pixels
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
        terminal.draw(|f| draw(f, screen, 0.0)).unwrap();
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
            " 120 Hz ",
            " AUTO ",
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
        screen.take(News::Problem(ut612::Error::Silent));
        let shown = text(&screen);
        assert!(shown.contains("the meter sends nothing"), "{shown}");
        assert!(!shown.contains("q quit"), "{shown}");
    }

    #[test]
    fn without_readings_it_says_what_to_do() {
        let mut screen = Screen::default();
        screen.take(News::Problem(ut612::Error::NotFound));
        let shown = text(&screen);
        assert!(shown.contains("Meter not connected"), "{shown}");
        assert!(shown.contains(STEPS[0]), "{shown}");

        screen.take(News::Problem(ut612::Error::Silent));
        let shown = text(&screen);
        assert!(shown.contains("Meter found, but not sending"), "{shown}");
        assert!(shown.contains("│ USB │"), "{shown}");
    }
}
