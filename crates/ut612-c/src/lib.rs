//! C API over the `ut612` crate. `include/ut612.h` is the contract.
#![allow(clippy::missing_safety_doc)]

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_int};
use std::time::Duration;

use ut612::{Error, FRAME_LEN, Frame, Meter, Quantity, Reading, Shown, State, Unit};

pub struct Ut612Meter(Meter);

#[repr(C)]
pub struct Ut612Value {
    quantity: i32,
    state: i32,
    unit: i32,
    value: f64,
    text: [u8; 24],
}

#[repr(C)]
pub struct Ut612Reading {
    primary: Ut612Value,
    secondary: Ut612Value,
    frequency: u32,
    auto_lcr: u8,
    hold: u8,
    relative: u8,
    calibrating: u8,
    sorting: u8,
    frame: Frame,
}

const UT612_OK: c_int = 0;
const UT612_ERR_ARGUMENT: c_int = -1;
const UT612_ERR_USB: c_int = -2;
const UT612_ERR_NOT_FOUND: c_int = -3;
const UT612_ERR_SILENT: c_int = -4;
const UT612_ERR_FRAME: c_int = -5;

impl From<&Shown> for Ut612Value {
    fn from(shown: &Shown) -> Self {
        let mut text = [0; 24];
        // The longest text is 14 bytes: a sign, 8 digits with a point, and a unit.
        text[..shown.text.len()].copy_from_slice(shown.text.as_bytes());
        Self {
            quantity: match shown.quantity {
                None => 0,
                Some(Quantity::Ls) => 1,
                Some(Quantity::Lp) => 2,
                Some(Quantity::Cs) => 3,
                Some(Quantity::Cp) => 4,
                Some(Quantity::Rs) => 5,
                Some(Quantity::Rp) => 6,
                Some(Quantity::Dcr) => 7,
                Some(Quantity::D) => 8,
                Some(Quantity::Q) => 9,
                Some(Quantity::Esr) => 10,
                Some(Quantity::Theta) => 11,
            },
            state: match shown.state {
                State::Number => 0,
                State::Blank => 1,
                State::Dashes => 2,
                State::Overload => 3,
                State::Off => 4,
                State::Error => 5,
                State::Pass => 6,
                State::Fail => 7,
                State::Open => 8,
                State::Short => 9,
            },
            unit: match shown.unit {
                None => 0,
                Some(Unit::Ohm) => 1,
                Some(Unit::Henry) => 2,
                Some(Unit::Farad) => 3,
                Some(Unit::Percent) => 4,
                Some(Unit::Degree) => 5,
            },
            value: shown.value.unwrap_or(f64::NAN),
            text,
        }
    }
}

impl From<&Reading> for Ut612Reading {
    fn from(r: &Reading) -> Self {
        Self {
            primary: (&r.primary).into(),
            secondary: (&r.secondary).into(),
            frequency: r.frequency.unwrap_or(0),
            auto_lcr: r.auto_lcr.into(),
            hold: r.hold.into(),
            relative: r.relative.into(),
            calibrating: r.calibrating.into(),
            sorting: r.sorting.into(),
            frame: r.frame,
        }
    }
}

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(message: String) {
    let text = CString::new(message.replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with(|e| *e.borrow_mut() = text);
}

fn fail(err: Error) -> c_int {
    let code = match &err {
        Error::NotFound | Error::Ambiguous(_) => UT612_ERR_NOT_FOUND,
        Error::Silent => UT612_ERR_SILENT,
        Error::NotAMeter | Error::UnknownCode { .. } => UT612_ERR_FRAME,
        Error::Usb(_) => UT612_ERR_USB,
    };
    set_error(err.to_string());
    code
}

fn argument(message: &str) -> c_int {
    set_error(message.to_string());
    UT612_ERR_ARGUMENT
}

unsafe fn put(reading: ut612::Result<Reading>, out: *mut Ut612Reading) -> c_int {
    match reading {
        Ok(reading) => {
            unsafe { out.write((&reading).into()) };
            UT612_OK
        }
        Err(e) => fail(e),
    }
}

unsafe fn read_with(
    meter: *mut Ut612Meter,
    out: *mut Ut612Reading,
    read: fn(&mut Meter) -> ut612::Result<Reading>,
) -> c_int {
    match unsafe { meter.as_mut() } {
        Some(meter) if !out.is_null() => unsafe { put(read(&mut meter.0), out) },
        _ => argument("meter or out is NULL"),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ut612_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ut612_open(path: *const c_char) -> *mut Ut612Meter {
    let opened = if path.is_null() {
        Meter::open()
    } else if let Ok(path) = unsafe { CStr::from_ptr(path) }.to_str() {
        Meter::open_path(path)
    } else {
        argument("path is not UTF-8");
        return std::ptr::null_mut();
    };
    match opened {
        Ok(meter) => Box::into_raw(Box::new(Ut612Meter(meter))),
        Err(e) => {
            fail(e);
            std::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ut612_close(meter: *mut Ut612Meter) {
    if !meter.is_null() {
        drop(unsafe { Box::from_raw(meter) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ut612_set_timeout_ms(meter: *mut Ut612Meter, ms: u32) -> c_int {
    let Some(meter) = (unsafe { meter.as_mut() }) else {
        return argument("meter is NULL");
    };
    meter.0.set_timeout(Duration::from_millis(ms.into()));
    UT612_OK
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ut612_read(meter: *mut Ut612Meter, out: *mut Ut612Reading) -> c_int {
    unsafe { read_with(meter, out, Meter::read) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ut612_next_reading(
    meter: *mut Ut612Meter,
    out: *mut Ut612Reading,
) -> c_int {
    unsafe { read_with(meter, out, Meter::next_reading) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ut612_decode(frame: *const u8, out: *mut Ut612Reading) -> c_int {
    if frame.is_null() || out.is_null() {
        return argument("frame or out is NULL");
    }
    let frame: Frame = unsafe { frame.cast::<[u8; FRAME_LEN]>().read() };
    unsafe { put(Reading::decode(&frame), out) }
}
