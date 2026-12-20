//! What a frame says. The layout is that of the ES51919 chipset, as in the
//! "PeakTech 2170 Interface Protocol". That document gives code 5 for AC
//! resistance; meters send 3.

use std::fmt;

use serde::{Serialize, Serializer};

use crate::{Error, Frame, Result, hex};

/// One reading: both lines of the display.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reading {
    /// Test frequency in Hz; `None` for DC resistance.
    pub frequency: Option<u32>,
    /// The large value: L, C, R or DCR.
    pub primary: Shown,
    /// The small value: D, Q, ESR, Rp or θ.
    pub secondary: Shown,
    /// The meter chose between L, C and R itself.
    pub auto_lcr: bool,
    /// HOLD: the value is frozen, not live.
    pub hold: bool,
    /// Relative mode: `secondary` is the deviation from a stored reference in
    /// percent, and `primary` can be that reference instead of the part.
    pub relative: bool,
    /// Open/short calibration is running.
    pub calibrating: bool,
    /// Sorting mode: `primary` is pass or fail, `secondary` the part.
    pub sorting: bool,
    /// The frame this came from.
    #[serde(serialize_with = "as_hex")]
    pub frame: Frame,
}

/// One value on the display.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Shown {
    /// `None` if the meter names none.
    pub quantity: Option<Quantity>,
    pub state: State,
    /// In plain ohms, henries, farads, percent or degrees, so 4.7 nF is
    /// 4.7e-9. Can have one digit more than `text`. `None` unless `state` is
    /// [`State::Number`].
    pub value: Option<f64>,
    /// `None` for D and Q, which have no unit.
    pub unit: Option<Unit>,
    /// As on the display: `4.700 nF`, `OL`.
    pub text: String,
}

/// What a value is, under the meter's own names. `s` is the series and `p` the
/// parallel equivalent circuit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Quantity {
    Ls,
    Lp,
    Cs,
    Cp,
    Rs,
    Rp,
    #[serde(rename = "DCR")]
    Dcr,
    D,
    Q,
    #[serde(rename = "ESR")]
    Esr,
    #[serde(rename = "theta")]
    Theta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Unit {
    Ohm,
    Henry,
    Farad,
    Percent,
    Degree,
}

/// What the display shows in place of, or as, a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Number,
    Blank,
    /// `----`
    Dashes,
    /// `OL`: out of range, as with open leads.
    Overload,
    Off,
    Error,
    Pass,
    Fail,
    Open,
    Short,
}

impl Reading {
    pub fn decode(frame: &Frame) -> Result<Self> {
        let unknown = |what, code| Error::UnknownCode {
            what,
            code,
            frame: *frame,
        };
        let flag = |bit: u8| frame[2] & 1 << bit != 0;
        let parallel = flag(7);
        let either = |series, par| Some(if parallel { par } else { series });

        let frequency = match frame[3] >> 5 {
            0 => Some(100),
            1 => Some(120),
            2 => Some(1_000),
            3 => Some(10_000),
            4 => Some(100_000),
            5 => None,
            code => return Err(unknown("frequency", code)),
        };
        let primary = match frame[5] & 7 {
            0 => None,
            1 => either(Quantity::Ls, Quantity::Lp),
            2 => either(Quantity::Cs, Quantity::Cp),
            3 => either(Quantity::Rs, Quantity::Rp),
            4 => Some(Quantity::Dcr),
            code => return Err(unknown("primary quantity", code)),
        };
        let secondary = match frame[10] & 7 {
            0 => None,
            1 => Some(Quantity::D),
            2 => Some(Quantity::Q),
            3 => either(Quantity::Esr, Quantity::Rp),
            4 => Some(Quantity::Theta),
            code => return Err(unknown("secondary quantity", code)),
        };
        let shown = |quantity, at: usize, places| {
            Shown::decode(quantity, [0, 1, 2, 3].map(|i| frame[at + i]), places)
                .map_err(|(what, code)| unknown(what, code))
        };
        Ok(Self {
            frequency: frequency.filter(|_| primary != Some(Quantity::Dcr)),
            primary: shown(primary, 6, 4)?,
            secondary: shown(secondary, 11, 3)?,
            auto_lcr: flag(5),
            hold: flag(0),
            relative: flag(1) || flag(2),
            calibrating: flag(3),
            sorting: flag(4),
            frame: *frame,
        })
    }
}

impl Shown {
    /// `bytes`: the count (high, low), unit and decimals, status. `places`: the
    /// most decimals this line of the display has room for. The meter can send
    /// one more, and its display cuts that off.
    fn decode(
        quantity: Option<Quantity>,
        bytes: [u8; 4],
        places: i32,
    ) -> std::result::Result<Self, (&'static str, u8)> {
        let [high, low, scope, status] = bytes;
        let state = match status & 0x1f {
            0 => State::Number,
            // 5 is "none".
            1 | 5 => State::Blank,
            2 => State::Dashes,
            3 => State::Overload,
            4 => State::Off,
            6 => State::Error,
            7 => State::Pass,
            8 => State::Fail,
            9 => State::Open,
            10 => State::Short,
            code => return Err(("status", code)),
        };
        // The unit, its power of ten, and how the meter writes both.
        let (unit, power, suffix) = match scope >> 3 {
            0 | 4 => (None, 0, ""),
            1 => (Some(Unit::Ohm), 0, " Ω"),
            2 => (Some(Unit::Ohm), 3, " kΩ"),
            3 => (Some(Unit::Ohm), 6, " MΩ"),
            5 => (Some(Unit::Henry), -6, " µH"),
            6 => (Some(Unit::Henry), -3, " mH"),
            7 => (Some(Unit::Henry), 0, " H"),
            8 => (Some(Unit::Henry), 3, " kH"),
            9 => (Some(Unit::Farad), -12, " pF"),
            10 => (Some(Unit::Farad), -9, " nF"),
            11 => (Some(Unit::Farad), -6, " µF"),
            12 => (Some(Unit::Farad), -3, " mF"),
            13 => (Some(Unit::Percent), 0, " %"),
            14 => (Some(Unit::Degree), 0, "°"),
            // Without a number on the display the unit does not matter.
            _ if state != State::Number => (None, 0, ""),
            code => return Err(("unit", code)),
        };
        let count = i16::from_be_bytes([high, low]);
        let decimals = i32::from(scope & 7);
        // Through text, so that 4.700 nF is exactly 4.7e-9.
        let scaled =
            |count: i16, power: i32| -> f64 { format!("{count}e{power}").parse().unwrap() };
        let text = match state {
            State::Number => {
                let places = decimals.min(places);
                let count = count / 10_i16.pow((decimals - places) as u32);
                format!("{:.*}{suffix}", places as usize, scaled(count, -places))
            }
            State::Blank => String::new(),
            State::Dashes => "----".into(),
            State::Overload => "OL".into(),
            State::Off => "OFF".into(),
            State::Error => "Err".into(),
            State::Pass => "PASS".into(),
            State::Fail => "FAIL".into(),
            State::Open => "OPEn".into(),
            State::Short => "Srt".into(),
        };
        Ok(Self {
            quantity,
            state,
            value: (state == State::Number).then(|| scaled(count, power - decimals)),
            unit,
            text,
        })
    }
}

impl fmt::Display for Quantity {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Dcr => f.write_str("DCR"),
            Self::Esr => f.write_str("ESR"),
            Self::Theta => f.write_str("θ"),
            other => write!(f, "{other:?}"),
        }
    }
}

/// The quantity, if any, and the text: `Cs 4.700 nF`.
impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.quantity {
            Some(quantity) => write!(f, "{quantity} {}", self.text),
            None => f.write_str(&self.text),
        }
    }
}

/// `Cs 4.700 nF, D 0.012, 1 kHz`, then any special mode.
impl fmt::Display for Reading {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.primary)?;
        if self.secondary.state != State::Blank {
            write!(f, ", {}", self.secondary)?;
        }
        match self.frequency {
            Some(hz) if hz >= 1000 => write!(f, ", {} kHz", hz / 1000)?,
            Some(hz) => write!(f, ", {hz} Hz")?,
            None => {}
        }
        for (on, name) in [
            (self.hold, "hold"),
            (self.relative, "relative"),
            (self.calibrating, "calibrating"),
            (self.sorting, "sorting"),
        ] {
            if on {
                write!(f, ", {name}")?;
            }
        }
        Ok(())
    }
}

fn as_hex<S: Serializer>(frame: &Frame, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    serializer.serialize_str(&hex(frame))
}
