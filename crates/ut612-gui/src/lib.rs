//! The window: the meter's readings, live. `main.rs` opens it; the screenshot
//! program in `tests/` draws it offscreen.

use std::collections::VecDeque;
use std::thread;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender};
use gpui_kit::component::TitleBar;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use ut612::{Meter, Reading, State};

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
        window_bounds: Some(WindowBounds::centered(None, size(px(560.), px(420.)), cx)),
        window_min_size: Some(size(px(360.), px(300.))),
        titlebar: Some(TitleBar::title_bar_options()),
        app_id: Some("ut612-gui".into()),
        ..Default::default()
    }
}

/// What the reading thread found.
pub enum News {
    Reading(Reading),
    Problem(String),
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
                if tx.unbounded_send(News::Problem(e.to_string())).is_err() {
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
                    let _ = tx.unbounded_send(News::Problem(e.to_string()));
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
    problem: Option<SharedString>,
    /// Recent primary values of one kind, oldest first, with their text.
    trend: VecDeque<(f64, SharedString)>,
    _listen: Task<()>,
}

impl Live {
    pub fn new(mut rx: UnboundedReceiver<News>, cx: &mut Context<Self>) -> Self {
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
            _listen: listen,
        }
    }

    pub fn take(&mut self, news: News, cx: &mut Context<Self>) {
        match news {
            News::Problem(text) => self.problem = Some(text.into()),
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
        let label = |text: SharedString| div().text_size(px(12.)).text_color(c(DIM)).child(text);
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
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let live = self.problem.is_none() && self.reading.is_some();
        let bar = TitleBar::new().h(px(40.)).child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .bg(c(if live { LIME } else { PROBLEM })),
                )
                .child(div().text_size(px(14.)).child("UT612")),
        );
        let mut body = div().flex().flex_col().flex_1().min_h_0().p_5().gap_3();
        match &self.reading {
            None => {
                let text = self
                    .problem
                    .clone()
                    .unwrap_or("Waiting for the meter…".into());
                body = body.child(div().text_color(c(PROBLEM)).child(text));
            }
            Some(reading) => {
                // A value on screen while something is wrong is an old one.
                let ink = if live { INK } else { DIM };
                body = body
                    .child(heading(reading))
                    .child(
                        div()
                            .text_size(px(64.))
                            .line_height(px(72.))
                            .text_color(c(ink))
                            .child(SharedString::from(reading.primary.text.clone())),
                    )
                    .when(reading.secondary.state != State::Blank, |d| {
                        d.child(
                            div()
                                .text_size(px(22.))
                                .text_color(c(if live { STONE } else { DIM }))
                                .child(SharedString::from(reading.secondary.to_string())),
                        )
                    })
                    .child(self.graph())
                    .when_some(self.problem.clone(), |d, problem| {
                        d.child(
                            div()
                                .text_size(px(13.))
                                .text_color(c(PROBLEM))
                                .child(problem),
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

/// `Cs` on the left; frequency and modes on the right.
fn heading(reading: &Reading) -> Div {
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
        .child(
            div()
                .text_size(px(22.))
                .text_color(c(STONE))
                .child(quantity),
        )
        .child(tags)
}

fn tag(text: String, color: u32) -> Div {
    div()
        .px_2()
        .rounded(px(6.))
        .bg(c(RAISED))
        .text_size(px(13.))
        .text_color(c(color))
        .child(text)
}
