//! `ut612-gui`: the meter's readings, live, in a window.

use std::process::ExitCode;
use std::thread;

use clap::{Parser, ValueEnum};
use futures::channel::mpsc::unbounded;
use gpui_kit::*;
use ut612_gui::{Live, follow};

/// Show the meter's readings live in a window. Turn on USB mode on the meter
/// first.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Path of the meter, e.g. /dev/hidraw3. Only needed if several devices
    /// have its USB ID.
    #[arg(long, short, env = "UT612_DEVICE")]
    device: Option<String>,
    /// How to draw the values; the button in the title bar switches.
    #[arg(long, value_enum, default_value = "smooth")]
    font: Font,
}

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Font {
    /// The pixel font of the TUI.
    Pixel,
    /// Smooth text.
    Smooth,
}

fn main() -> ExitCode {
    // gpui reports a window that could not open through `log` only.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("error")).init();
    let Cli { device, font } = Cli::parse();
    let pixel = font == Font::Pixel;
    let (tx, rx) = unbounded();
    thread::spawn(move || follow(device, tx));
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            ut612_gui::install(cx);
            let options = ut612_gui::window_options(cx);
            gpui_kit::open_window(options, cx, move |_, cx| {
                cx.new(|cx| Live::new(rx, pixel, cx))
            })
            .detach_and_log_err(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        });
    ExitCode::SUCCESS
}
