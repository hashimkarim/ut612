//! Readings from a UNI-T UT612 LCR meter over its USB cable.
//!
//! The meter only sends: a program cannot change its mode or test frequency.
//! It sends five frames a second, and only while its USB mode is on. It measures
//! slower than that, so frames repeat.
//!
//! ```no_run
//! let mut meter = ut612::Meter::open()?;
//! let reading = meter.read()?;
//! println!("{reading}");
//! if let Some(farads) = reading.primary.value {
//!     println!("{farads} {:?}", reading.primary.unit);
//! }
//! # Ok::<(), ut612::Error>(())
//! ```

mod reading;
mod usb;

use std::time::{Duration, Instant};

pub use reading::{Quantity, Reading, Shown, State, Unit};
pub use usb::{Cp2110, devices};

/// Length of one frame from the meter.
pub const FRAME_LEN: usize = 17;

/// One frame as sent: `00 0d`, 13 data bytes, `0d 0a`.
pub type Frame = [u8; FRAME_LEN];

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("no UT612 found (no USB device 10c4:ea80); is the cable plugged in?")]
    NotFound,
    #[error("several USB devices could be the meter, choose one: {}", .0.join(", "))]
    Ambiguous(Vec<String>),
    #[error("the meter sends nothing; is its USB mode on?")]
    Silent,
    #[error("the device sends data, but no UT612 frames; it may be another instrument")]
    NotAMeter,
    #[error("unknown {what} code {code} in frame {}", hex(.frame))]
    UnknownCode {
        what: &'static str,
        code: u8,
        frame: Frame,
    },
    #[error("USB: {0}")]
    Usb(#[from] hidapi::HidError),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Where the meter's bytes come from: the USB cable, or a recording in tests.
pub trait Link {
    /// Append received bytes to `buf` and return how many. Waits up to
    /// `timeout` for the first one; 0 means none came.
    fn receive(&mut self, buf: &mut Vec<u8>, timeout: Duration) -> Result<usize>;
    /// Throw away everything received but not read yet.
    fn discard(&mut self) -> Result<()>;
}

/// A connected meter.
pub struct Meter<L = Cp2110> {
    link: L,
    buf: Vec<u8>,
    timeout: Duration,
}

impl Meter {
    /// Open the only connected meter.
    pub fn open() -> Result<Self> {
        Ok(Self::new(Cp2110::open()?))
    }

    /// Open the meter at a path from [`devices`].
    pub fn open_path(path: &str) -> Result<Self> {
        Ok(Self::new(Cp2110::open_path(path)?))
    }
}

impl<L: Link> Meter<L> {
    pub fn new(link: L) -> Self {
        Self {
            link,
            buf: Vec::new(),
            timeout: Duration::from_secs(3),
        }
    }

    /// How long to wait for a frame before giving up (3 s at first).
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// A fresh reading: drops whatever arrived earlier and waits for the next
    /// one. After the part is changed, the meter itself takes a moment to
    /// settle.
    pub fn read(&mut self) -> Result<Reading> {
        self.link.discard()?;
        self.buf.clear();
        self.next_reading()
    }

    /// The reading after the previous one, for following the meter without
    /// gaps. If the caller was slow, this can be an old one.
    pub fn next_reading(&mut self) -> Result<Reading> {
        Reading::decode(&self.next_frame()?)
    }

    /// Like [`Self::next_reading`], without decoding.
    pub fn next_frame(&mut self) -> Result<Frame> {
        let deadline = Instant::now() + self.timeout;
        let mut received = false;
        loop {
            if let Some(frame) = take_frame(&mut self.buf) {
                return Ok(frame);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || self.link.receive(&mut self.buf, left)? == 0 {
                return Err(if received {
                    Error::NotAMeter
                } else {
                    Error::Silent
                });
            }
            received = true;
        }
    }
}

/// Remove the first whole frame from `buf`, and any stray bytes before it.
/// `00 0d` can also occur inside a frame, so both ends have to match.
fn take_frame(buf: &mut Vec<u8>) -> Option<Frame> {
    let is_frame = |f: &[u8]| f.starts_with(&[0x00, 0x0d]) && f.ends_with(&[0x0d, 0x0a]);
    match buf.windows(FRAME_LEN).position(is_frame) {
        Some(at) => {
            let frame = buf[at..at + FRAME_LEN].try_into().unwrap();
            buf.drain(..at + FRAME_LEN);
            Some(frame)
        }
        None => {
            // Only the last 16 bytes can still be the start of a frame.
            buf.drain(..buf.len().saturating_sub(FRAME_LEN - 1));
            None
        }
    }
}

/// `00 0d 40 ...`
pub fn hex(bytes: &[u8]) -> String {
    let bytes: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    bytes.join(" ")
}
