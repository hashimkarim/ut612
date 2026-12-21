//! Draws the window offscreen in each state it has and saves each as a PNG
//! in the given directory, to look at without a meter or a desktop:
//!
//! `cargo test --test screenshot -- <directory>`
//!
//! Without a GPU, `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`
//! renders in software.

fn main() {
    #[cfg(target_os = "linux")]
    shot::run();
}

#[cfg(target_os = "linux")]
mod shot {
    use std::path::PathBuf;
    use std::sync::Arc;

    use futures::channel::mpsc::unbounded;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Bounds, HeadlessAppContext, Point, WindowBounds, WindowOptions, px, size,
    };
    use ut612::Reading;
    use ut612_gui::{Live, News};

    /// Frames from the recordings.
    const CAPACITOR: &str = "00 0d 01 38 00 02 22 15 5a 00 03 00 41 0a 80 0d 0a";
    const OPEN: &str = "00 0d e0 58 00 01 4e 20 39 43 02 32 c5 00 a2 0d 0a";
    const RESISTOR: &str = "00 0d 81 b8 00 04 15 70 13 00 00 4e 20 00 85 0d 0a";
    const PARALLEL: &str = "00 0d 81 38 00 02 22 1d 5a 00 04 fc 95 71 00 0d 0a";

    fn decode(hex: &str) -> Reading {
        let bytes: Vec<u8> = hex
            .split(' ')
            .map(|b| u8::from_str_radix(b, 16).unwrap())
            .collect();
        Reading::decode(&bytes.try_into().unwrap()).unwrap()
    }

    /// Readings of a 100 µF capacitor settling at 87.25 µF, with a little noise.
    fn settling() -> Vec<News> {
        let mut reading = decode(CAPACITOR);
        reading.hold = false;
        reading.auto_lcr = true;
        (0..120)
            .map(|i| {
                let micro =
                    87.25 - 9.0 * (-(i as f64) / 15.0).exp() + 0.04 * (i as f64 * 1.7).sin();
                reading.primary.value = Some(micro * 1e-6);
                reading.primary.text = format!("{micro:.2} µF");
                News::Reading(reading.clone())
            })
            .collect()
    }

    fn states() -> Vec<(&'static str, Vec<News>)> {
        let mut silent = settling();
        silent.push(News::Problem(ut612::Error::Silent));
        vec![
            ("starting", vec![]),
            ("unplugged", vec![News::Problem(ut612::Error::NotFound)]),
            ("usb-off", vec![News::Problem(ut612::Error::Silent)]),
            ("other-device", vec![News::Problem(ut612::Error::NotAMeter)]),
            ("live", settling()),
            ("open", vec![News::Reading(decode(OPEN))]),
            ("hold", vec![News::Reading(decode(RESISTOR))]),
            ("theta", vec![News::Reading(decode(PARALLEL))]),
            ("silent", silent),
        ]
    }

    pub fn run() {
        let out: PathBuf = std::env::args()
            .nth(1)
            .expect("directory for the PNGs")
            .into();
        std::fs::create_dir_all(&out).unwrap();
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            ut612_gui::install(cx);
        });
        // Each view in the smooth font, and those with a reading in the pixel
        // font too.
        let views = states()
            .into_iter()
            .map(|(name, news)| (name.to_string(), news, false));
        let pixel = states().into_iter().filter_map(|(name, news)| {
            let reading = news.iter().any(|n| matches!(n, News::Reading(_)));
            reading.then(|| (format!("{name}-pixel"), news, true))
        });
        for (name, news, pixel) in views.chain(pixel) {
            let (tx, rx) = unbounded();
            let opening = cx.update(|cx| {
                let options = WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: Point::default(),
                        size: size(px(600.), px(450.)),
                    })),
                    show: false,
                    ..ut612_gui::window_options(cx)
                };
                gpui_kit::open_window(options, cx, move |_, cx| {
                    cx.new(|cx| Live::new(rx, pixel, cx))
                })
            });
            cx.run_until_parked();
            let (handle, _) = cx.foreground_executor().block_test(opening).unwrap();
            for n in news {
                tx.unbounded_send(n).unwrap();
            }
            cx.run_until_parked();
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
            let image = cx.capture_screenshot(handle).expect("offscreen rendering");
            let path = out.join(format!("gui-{name}.png"));
            image.save(&path).unwrap();
            println!("wrote {}", path.display());
            cx.update_window(handle, |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}
