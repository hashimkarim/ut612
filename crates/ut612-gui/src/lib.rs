//! The window: the meter's readings, live. `main.rs` opens it; the screenshot
//! program in `tests/` draws it offscreen.

use std::collections::VecDeque;
use std::thread;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::{Sizable as _, TitleBar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use ut612::{Meter, Reading, State};
use ut612_segments::{self as segments, Pixels, split_unit};

/// How many readings the graph shows: a minute's worth, at five a second.
const SPAN: usize = 300;

const NIGHT: u32 = 0x030407;
const RAISED: u32 = 0x161c28;
const HAIRLINE: u32 = 0x262c36;
const DIM: u32 = 0x717a8a;
const STONE: u32 = 0xacb1bb;
const INK: u32 = 0xf4f5f8;
const LIME: u32 = 0xd4ff24;
const PROBLEM: u32 = 0xff7e77;

fn c(v: u32) -> Hsla {
    rgb(v).into()
}

/// The dark theme.
pub fn install(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        t.colors.background = c(NIGHT);
        t.colors.foreground = c(INK);
        t.colors.title_bar = c(NIGHT);
        t.colors.title_bar_border = c(NIGHT);
    });
}

pub fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(None, size(px(600.), px(450.)), cx)),
        window_min_size: Some(size(px(360.), px(300.))),
        titlebar: Some(TitleBar::title_bar_options()),
        app_id: Some("ut612-gui".into()),
        ..Default::default()
    }
}

/// What the reading thread found.
pub enum News {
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

/// Read the meter until the window goes away, opening it again whenever it
/// was not there or went away.
pub fn follow(device: Option<String>, tx: UnboundedSender<News>) {
    loop {
        let opened = match &device {
            Some(path) => Meter::open_path(path),
            None => Meter::open(),
        };
        let mut meter = match opened {
            Ok(meter) => meter,
            Err(e) => {
                if tx.unbounded_send(News::Problem(e)).is_err() {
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
                    let _ = tx.unbounded_send(News::Problem(e));
                    thread::sleep(Duration::from_secs(1));
                    break;
                }
            };
            if tx.unbounded_send(news).is_err() {
                return;
            }
        }
    }
}

pub struct Live {
    reading: Option<Reading>,
    /// Since the last reading, if anything went wrong.
    problem: Option<ut612::Error>,
    /// Recent primary values of one kind, oldest first, with their text.
    trend: VecDeque<(f64, SharedString)>,
    /// Values in the pixel font, as in the TUI, rather than smooth text.
    pixel: bool,
    _listen: Task<()>,
}

impl Live {
    pub fn new(mut rx: UnboundedReceiver<News>, pixel: bool, cx: &mut Context<Self>) -> Self {
        let listen = cx.spawn(async move |this, cx| {
            while let Some(news) = rx.next().await {
                if this.update(cx, |s, cx| s.take(news, cx)).is_err() {
                    break;
                }
            }
        });
        Live {
            reading: None,
            problem: None,
            trend: VecDeque::new(),
            pixel,
            _listen: listen,
        }
    }

    pub fn take(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Problem(e) => self.problem = Some(e),
            News::Reading(reading) => {
                // A new quantity, unit or frequency starts a new graph.
                let kind = |r: &Reading| (r.primary.quantity, r.primary.unit, r.frequency);
                if self.reading.as_ref().map(kind) != Some(kind(&reading)) {
                    self.trend.clear();
                }
                if let Some(value) = reading.primary.value {
                    let text = reading.primary.text.clone().into();
                    self.trend.push_back((value, text));
                }
                if self.trend.len() > SPAN {
                    self.trend.pop_front();
                }
                self.reading = Some(reading);
                self.problem = None;
            }
        }
        cx.notify();
    }

    fn graph(&self) -> impl IntoElement {
        let empty = self.trend.len() < 2;
        let (low, high) =
            self.trend
                .iter()
                .fold((self.trend.front(), self.trend.front()), |(lo, hi), p| {
                    let lower = lo.is_none_or(|lo| p.0 < lo.0);
                    let higher = hi.is_none_or(|hi| p.0 > hi.0);
                    (
                        if lower { Some(p) } else { lo },
                        if higher { Some(p) } else { hi },
                    )
                });
        let label = |text: SharedString| div().text_size(px(13.)).text_color(c(DIM)).child(text);
        let value = |p: Option<&(f64, SharedString)>| p.map(|p| p.1.clone()).unwrap_or_default();
        let last = self.trend.len().saturating_sub(1).max(1) as f32;
        let (lo, hi) = (low.map_or(0.0, |p| p.0), high.map_or(0.0, |p| p.0));
        // Room above and below, also for a flat line.
        let pad = ((hi - lo) * 0.1)
            .max(hi.abs() * 1e-4)
            .max(f64::MIN_POSITIVE);
        let points: Vec<(f32, f32)> = self
            .trend
            .iter()
            .enumerate()
            .map(|(i, (value, _))| {
                let x = i as f32 / last;
                let y = ((hi + pad - value) / (hi - lo + 2.0 * pad)) as f32;
                (x, y)
            })
            .collect();
        let line = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let at = |(x, y): (f32, f32)| {
                    point(
                        bounds.origin.x + bounds.size.width * x,
                        bounds.origin.y + bounds.size.height * y,
                    )
                };
                let mut path = PathBuilder::stroke(px(2.));
                for (i, p) in points.iter().enumerate() {
                    if i == 0 {
                        path.move_to(at(*p));
                    } else {
                        path.line_to(at(*p));
                    }
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, c(LIME));
                }
            },
        )
        .size_full();
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap_1()
            .child(label(value(high)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_b_1()
                    .border_color(c(HAIRLINE))
                    .when(!empty, |d| d.child(line)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(label(value(low)))
                    .child(label("now".into())),
            )
    }
}

impl Render for Live {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let live = self.problem.is_none() && self.reading.is_some();
        let bar = TitleBar::new().h(px(40.)).child(
            div()
                .flex()
                .flex_1()
                .items_center()
                .gap_2()
                .px_3()
                .child(div().size(px(8.)).rounded_full().bg(c(
                    match (&self.reading, &self.problem) {
                        (Some(_), None) => LIME,
                        (None, None) => DIM,
                        _ => PROBLEM,
                    },
                )))
                .child(div().text_size(px(15.)).child("UT612"))
                .child(div().flex_1())
                .child(
                    Button::new("font")
                        .ghost()
                        .small()
                        .label(if self.pixel {
                            "Font: pixel"
                        } else {
                            "Font: smooth"
                        })
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.pixel = !s.pixel;
                            cx.notify();
                        })),
                ),
        );
        let mut body = div().flex().flex_col().flex_1().min_h_0().p_5().gap_3();
        match &self.reading {
            None => body = body.child(waiting(self.problem.as_ref())),
            Some(reading) => {
                // A value on screen while something is wrong is an old one.
                let ink = if live { INK } else { DIM };
                let soft = if live { STONE } else { DIM };
                let pixel = self.pixel;
                let second = &reading.secondary;
                body = body
                    .child(heading(reading, pixel))
                    .child(value(&reading.primary.text, ink, pixel))
                    .when(second.state != State::Blank, |d| {
                        let (number, unit) = split_unit(&second.text);
                        let text = match second.quantity {
                            Some(quantity) => format!("{quantity} {number} {unit}"),
                            None => format!("{number} {unit}"),
                        };
                        d.child(label(text.trim(), soft, pixel))
                    })
                    .child(self.graph())
                    .when_some(self.problem.as_ref(), |d, problem| {
                        d.child(
                            div()
                                .text_size(px(14.))
                                .text_color(c(PROBLEM))
                                .child(problem.to_string()),
                        )
                    });
            }
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(c(NIGHT))
            .text_color(c(INK))
            .child(bar)
            .child(body)
    }
}

/// No reading yet: a plug, what is wrong, and the steps to fix it, centred.
fn waiting(problem: Option<&ut612::Error>) -> Div {
    let (title, next) = advice(problem);
    let steps = STEPS.iter().enumerate().map(|(i, text)| {
        let (mark, ink, mark_ink) = match next {
            Some(n) if i < n => ("✓".to_string(), DIM, LIME),
            Some(n) if i == n => ((i + 1).to_string(), INK, LIME),
            Some(_) => ((i + 1).to_string(), DIM, DIM),
            None => ((i + 1).to_string(), STONE, STONE),
        };
        div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .size(px(24.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(c(RAISED))
                    .text_size(px(14.))
                    .text_color(c(mark_ink))
                    .child(mark),
            )
            .child(div().text_size(px(17.)).text_color(c(ink)).child(*text))
    });
    // The other problems are not about the steps: say what they are.
    let detail = match (problem, next) {
        (Some(e), None) => Some(e.to_string()),
        _ => None,
    };
    div()
        .flex()
        .flex_col()
        .flex_1()
        .items_center()
        .justify_center()
        .gap_6()
        .child(plug(next == Some(1)))
        .child(div().text_size(px(30.)).child(title))
        .child(div().flex().flex_col().gap_3().children(steps))
        .when_some(detail, |d, detail| {
            d.child(
                div()
                    .text_size(px(14.))
                    .text_color(c(PROBLEM))
                    .child(detail),
            )
        })
}

/// A plug moving toward its socket and back; once the meter is found, the
/// plug in it and the meter's USB key blinking.
fn plug(found: bool) -> Div {
    let cable = || div().w(px(90.)).h(px(6.)).rounded(px(3.)).bg(c(HAIRLINE));
    let prong = || div().w(px(22.)).h(px(9.)).bg(c(STONE));
    let plug = div()
        .flex()
        .items_center()
        .child(cable())
        .child(div().w(px(70.)).h(px(48.)).rounded(px(9.)).bg(c(STONE)))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(prong())
                .child(prong()),
        );
    let hole = || div().w(px(12.)).h(px(9.)).bg(c(NIGHT));
    let socket = div()
        .flex()
        .items_center()
        .child(
            div()
                .w(px(70.))
                .h(px(64.))
                .flex()
                .flex_col()
                .justify_center()
                .gap(px(12.))
                .rounded(px(9.))
                .bg(c(RAISED))
                .border_1()
                .border_color(c(HAIRLINE))
                .child(hole())
                .child(hole()),
        )
        .child(cable());
    let gap = div().h(px(1.));
    let row = div().flex().items_center().child(plug);
    if found {
        let key = div()
            .px_3()
            .py_1()
            .rounded(px(8.))
            .border_2()
            .border_color(c(LIME))
            .text_size(px(20.))
            .text_color(c(LIME))
            .child("USB")
            .with_animation(
                "usb",
                Animation::new(Duration::from_millis(1200))
                    .repeat()
                    .with_easing(pulsating_between(0.25, 1.0)),
                |key, t| key.opacity(t),
            );
        row.child(socket).child(div().ml_6().child(key))
    } else {
        let gap = gap.with_animation(
            "plug",
            Animation::new(Duration::from_millis(1800))
                .repeat()
                .with_easing(bounce(ease_in_out)),
            |gap, t| gap.w(px(64. - 56. * t)),
        );
        row.child(gap).child(socket)
    }
}

/// `Cs` on the left; frequency and modes on the right.
fn heading(reading: &Reading, pixel: bool) -> Div {
    let quantity = reading
        .primary
        .quantity
        .map(|q| q.to_string())
        .unwrap_or_default();
    let mut tags = div().flex().gap_2();
    if let Some(hz) = reading.frequency {
        let text = if hz >= 1000 {
            format!("{} kHz", hz / 1000)
        } else {
            format!("{hz} Hz")
        };
        tags = tags.child(tag(text, STONE));
    }
    for (on, name) in [
        (reading.auto_lcr, "AUTO"),
        (reading.hold, "HOLD"),
        (reading.relative, "REL"),
        (reading.calibrating, "CAL"),
        (reading.sorting, "SORT"),
    ] {
        if on {
            tags = tags.child(tag(name.to_string(), LIME));
        }
    }
    div()
        .flex()
        .justify_between()
        .items_center()
        .child(label(&quantity, STONE, pixel))
        .child(tags)
}

/// The value, 80 pixels high: in seven segments with the unit in the small
/// font if `pixel` and they have glyphs, else as text.
fn value(text: &str, ink: u32, pixel: bool) -> AnyElement {
    let (number, unit) = split_unit(text);
    let digits = segments::seven(number, 10).zip(segments::small(unit));
    match digits.filter(|_| pixel) {
        Some((digits, unit)) => div()
            .flex()
            .items_end()
            .gap(px(16.))
            .h(px(88.))
            .child(lit(digits, 8., ink))
            .child(lit(unit, 8., ink))
            .into_any_element(),
        None => div()
            .text_size(px(80.))
            .line_height(px(88.))
            .text_color(c(ink))
            .child(SharedString::from(text.to_string()))
            .into_any_element(),
    }
}

/// A label, about 26 pixels high: in the small font if `pixel` and it has
/// glyphs, else as text.
fn label(text: &str, ink: u32, pixel: bool) -> AnyElement {
    match segments::small(text).filter(|_| pixel) {
        Some(letters) => lit(letters, 4., ink).into_any_element(),
        None => div()
            .text_size(px(26.))
            .text_color(c(ink))
            .child(SharedString::from(text.to_string()))
            .into_any_element(),
    }
}

/// The lit pixels as squares `cell` wide.
fn lit(pixels: Pixels, cell: f32, ink: u32) -> impl IntoElement {
    let width = pixels.first().map_or(0, Vec::len) as f32 * cell;
    let height = pixels.len() as f32 * cell;
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for (y, row) in pixels.iter().enumerate() {
                for (x, &on) in row.iter().enumerate() {
                    if on {
                        let at = bounds.origin + point(px(x as f32 * cell), px(y as f32 * cell));
                        window.paint_quad(fill(Bounds::new(at, size(px(cell), px(cell))), c(ink)));
                    }
                }
            }
        },
    )
    .flex_none()
    .w(px(width))
    .h(px(height))
}

fn tag(text: String, color: u32) -> Div {
    div()
        .px_2()
        .rounded(px(6.))
        .bg(c(RAISED))
        .text_size(px(14.))
        .text_color(c(color))
        .child(text)
}
