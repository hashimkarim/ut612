//! Draws the window offscreen with readings of a settling capacitor and saves
//! it as a PNG, to look at without a meter or a desktop:
//!
//! `cargo test --test screenshot -- <file.png>`
//!
//! Without a GPU, `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.x86_64.json`
//! renders in software.

fn main() {
    #[cfg(target_os = "linux")]
    shot::run();
}

#[cfg(target_os = "linux")]
mod shot {
    use std::sync::Arc;

    use futures::channel::mpsc::unbounded;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Bounds, HeadlessAppContext, Point, WindowBounds, WindowOptions, px, size,
    };
    use ut612::Reading;
    use ut612_gui::{Live, News};

    /// "Cs 87.25, ESR 0.6, 120 Hz", from the recordings.
    const FRAME: [u8; 17] = [
        0x00, 0x0d, 0x01, 0x38, 0x00, 0x02, 0x22, 0x15, 0x5a, 0x00, 0x03, 0x00, 0x41, 0x0a, 0x80,
        0x0d, 0x0a,
    ];

    pub fn run() {
        let path = std::env::args().nth(1).expect("where to save the PNG");
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(gpui_kit::assets::Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_kit::init(cx);
            ut612_gui::install(cx);
        });
        let (tx, rx) = unbounded();
        let opening = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(560.), px(420.)),
                })),
                show: false,
                ..ut612_gui::window_options(cx)
            };
            gpui_kit::open_window(options, cx, move |_, cx| cx.new(|cx| Live::new(rx, cx)))
        });
        cx.run_until_parked();
        let (handle, _) = cx.foreground_executor().block_test(opening).unwrap();

        let mut reading = Reading::decode(&FRAME).unwrap();
        reading.hold = false;
        reading.auto_lcr = true;
        for i in 0..120 {
            // Rising toward 87.25 µF as the probes settle, with a little noise.
            let micro = 87.25 - 9.0 * (-(i as f64) / 15.0).exp() + 0.04 * (i as f64 * 1.7).sin();
            reading.primary.value = Some(micro * 1e-6);
            reading.primary.text = format!("{micro:.2} µF");
            tx.unbounded_send(News::Reading(reading.clone())).unwrap();
        }
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| window.render_frame(cx))
            .unwrap();
        let image = cx.capture_screenshot(handle).expect("offscreen rendering");
        image.save(&path).unwrap();
        println!("wrote {path}");
    }
}
