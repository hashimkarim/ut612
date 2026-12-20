//! Decoding and framing, without a meter. These frames are made up from the
//! protocol description, except the ones marked "seen", which come from the
//! tests of github.com/heyalexej/rusty-UT612 (0BSD).

use std::collections::VecDeque;
use std::time::Duration;

use ut612::{Error, FRAME_LEN, Frame, Link, Meter, Quantity, Reading, Result, State, Unit};

fn frame(hex: &str) -> Frame {
    let bytes: Vec<u8> = hex
        .split(' ')
        .map(|b| u8::from_str_radix(b, 16).unwrap())
        .collect();
    bytes.try_into().unwrap()
}

fn decode(hex: &str) -> Reading {
    Reading::decode(&frame(hex)).unwrap()
}

// 4.700 nF, D 0.012, series, 1 kHz.
const CAPACITOR: &str = "00 0d 00 58 00 02 12 5c 53 00 01 00 0c 03 00 0d 0a";
// Seen: inductance with a phase angle.
const INDUCTOR: &str = "00 0d 40 58 00 01 2d 99 33 00 04 fc 99 71 80 0d 0a";
// Seen: DC resistance with open leads.
const DCR_OPEN: &str = "00 0d 80 b8 00 04 4e 20 1a c3 00 01 9c 00 81 0d 0a";

#[test]
fn values_are_in_base_units() {
    let r = decode(CAPACITOR);
    assert_eq!(r.primary.quantity, Some(Quantity::Cs));
    assert_eq!(r.primary.value, Some(4.7e-9));
    assert_eq!(r.primary.unit, Some(Unit::Farad));
    assert_eq!(r.secondary.quantity, Some(Quantity::D));
    assert_eq!(r.secondary.value, Some(0.012));
    assert_eq!(r.secondary.unit, None);
    assert_eq!(r.frequency, Some(1000));
    assert_eq!(r.to_string(), "Cs 4.700 nF, D 0.012, 1 kHz");
}

#[test]
fn a_negative_phase_angle() {
    let r = decode(INDUCTOR);
    assert_eq!(r.secondary.value, Some(-87.1));
    assert_eq!(r.to_string(), "Ls 11.673 mH, θ -87.1°, 1 kHz");
}

#[test]
fn unit_code_4_also_means_no_unit() {
    // Sent by a UT612 measuring a 100 µF electrolytic.
    let r = decode("00 0d 61 58 00 02 21 1d 5a 00 01 07 66 24 80 0d 0a");
    assert_eq!(r.secondary.unit, None);
    assert_eq!(r.to_string(), "Cs 84.77 µF, D 0.189, 1 kHz, hold");
}

#[test]
fn the_small_value_has_a_digit_more_than_the_display_shows() {
    // Sent by a UT612 that showed 0.093: it cuts the digit off.
    let r = decode("00 0d 61 38 00 02 21 e8 5a 00 01 03 a9 24 80 0d 0a");
    assert_eq!(r.secondary.value, Some(0.0937));
    assert_eq!(r.secondary.text, "0.093");
}

#[test]
fn overload_has_no_value() {
    let r = decode(DCR_OPEN);
    assert_eq!(r.primary.state, State::Overload);
    assert_eq!(r.primary.value, None);
    assert_eq!(r.frequency, None, "DC resistance has no test frequency");
    assert_eq!(r.to_string(), "DCR OL");
}

#[test]
fn the_third_secondary_code_is_esr_in_series_and_rp_in_parallel() {
    // Seen, in parallel.
    let r = decode("00 0d e0 58 00 02 00 1e 49 00 03 4e 20 1a c3 0d 0a");
    assert_eq!(r.to_string(), "Cp 3.0 pF, Rp OL, 1 kHz");
    let r = decode("00 0d 60 58 00 02 00 1e 49 00 03 4e 20 1a c3 0d 0a");
    assert_eq!(r.to_string(), "Cs 3.0 pF, ESR OL, 1 kHz");
}

#[test]
fn a_failed_calibration() {
    // Seen.
    let r = decode("00 0d 88 b8 00 00 4e 20 00 08 00 0a 15 00 09 0d 0a");
    assert!(r.calibrating);
    assert_eq!(r.primary.state, State::Fail);
    assert_eq!(r.secondary.state, State::Open);
}

#[test]
fn an_unknown_code_is_an_error_that_shows_the_frame() {
    let error = Reading::decode(&frame(&CAPACITOR.replace("53", "a3"))).unwrap_err();
    assert_eq!(
        error.to_string(),
        "unknown unit code 20 in frame 00 0d 00 58 00 02 12 5c a3 00 01 00 0c 03 00 0d 0a"
    );
}

#[test]
fn json() {
    let json = serde_json::to_value(decode(DCR_OPEN)).unwrap();
    assert_eq!(json["primary"]["quantity"], "DCR");
    assert_eq!(json["primary"]["state"], "overload");
    assert!(json["primary"]["value"].is_null());
    assert_eq!(json["frame"], DCR_OPEN);
}

/// Delivers one chunk per call. What is in `stale` arrived before the caller
/// asked.
#[derive(Default)]
struct Replay {
    stale: VecDeque<Vec<u8>>,
    chunks: VecDeque<Vec<u8>>,
}

impl Link for Replay {
    fn receive(&mut self, buf: &mut Vec<u8>, _: Duration) -> Result<usize> {
        let chunk = self.stale.pop_front().or_else(|| self.chunks.pop_front());
        let chunk = chunk.unwrap_or_default();
        buf.extend(&chunk);
        Ok(chunk.len())
    }
    fn discard(&mut self) -> Result<()> {
        self.stale.clear();
        Ok(())
    }
}

fn meter(bytes: &[u8], chunk: usize) -> Meter<Replay> {
    Meter::new(Replay {
        chunks: bytes.chunks(chunk).map(Vec::from).collect(),
        ..Replay::default()
    })
}

#[test]
fn finds_frames_however_the_bytes_are_split() {
    // Starts inside a frame, and has a false start and stray bytes between
    // frames. A count of 13 puts `00 0d` inside the third frame.
    let inner = frame("00 0d 00 58 00 02 00 0d 49 00 01 00 0d 03 00 0d 0a");
    let mut bytes = frame(CAPACITOR)[5..].to_vec();
    bytes.extend(frame(CAPACITOR));
    bytes.extend([0x00, 0x0d, 0x00]);
    bytes.extend(frame(INDUCTOR));
    bytes.extend(inner);
    for chunk in 1..=bytes.len() {
        let mut meter = meter(&bytes, chunk);
        for expected in [frame(CAPACITOR), frame(INDUCTOR), inner] {
            assert_eq!(meter.next_frame().unwrap(), expected, "chunks of {chunk}");
        }
        assert!(matches!(meter.next_frame(), Err(Error::Silent)));
    }
}

#[test]
fn silence_and_another_instrument_are_different_errors() {
    assert!(matches!(meter(&[], 1).read(), Err(Error::Silent)));
    let other = b"+1.234E-3\r\n".repeat(20);
    assert!(matches!(meter(&other, 7).read(), Err(Error::NotAMeter)));
}

#[test]
fn read_skips_what_arrived_earlier() {
    let (old, new) = (frame(CAPACITOR), frame(INDUCTOR));
    let link = || Replay {
        // One and a half frames: the part is changed before the rest comes.
        stale: [old.to_vec(), old[..FRAME_LEN / 2].to_vec()].into(),
        chunks: [old[FRAME_LEN / 2..].to_vec(), new.to_vec()].into(),
    };
    assert_eq!(Meter::new(link()).read().unwrap().frame, new);
    assert_eq!(Meter::new(link()).next_reading().unwrap().frame, old);
}
