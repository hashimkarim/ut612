//! Frames recorded from a real UT612 against what its display showed. To add
//! one, freeze the display with HOLD, read it, and run `ut612 raw -n 1`.

use std::time::Duration;

use ut612::{Link, Meter, Result};

struct Recording(Vec<u8>);

impl Link for Recording {
    fn receive(&mut self, buf: &mut Vec<u8>, _: Duration) -> Result<usize> {
        buf.append(&mut self.0);
        Ok(buf.len())
    }
    fn discard(&mut self) -> Result<()> {
        Ok(())
    }
}

#[test]
fn readings_agree_with_the_display() {
    let lines: Vec<&str> = include_str!("recordings/readings.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    for pair in lines.chunks(2) {
        let &[display, frame] = pair else {
            panic!("no frame under {}", pair[0]);
        };
        let bytes = frame.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap());
        let reading = Meter::new(Recording(bytes.collect())).read().unwrap();
        let decoded = reading.to_string();
        let (shown, read): (Vec<&str>, Vec<&str>) =
            (display.split(", ").collect(), decoded.split(", ").collect());
        let agree = shown.iter().zip(&read).all(|(s, r)| r.starts_with(s));
        assert!(shown.len() == read.len() && agree, "{display} / {decoded}");
    }
}
