//! The CP2110 USB-to-UART chip in the meter's cable. It is a HID device, not a
//! serial port, and is set up with feature reports (Silicon Labs AN434).

use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::{Error, Link, Result};

/// Silicon Labs' default IDs for the chip: other instruments have them too.
const VID: u16 = 0x10c4;
const PID: u16 = 0xea80;

const UART_ENABLE: [u8; 2] = [0x41, 1];
const PURGE_RECEIVED: [u8; 2] = [0x43, 2];
/// 9600 baud (big-endian), no parity, no flow control, 8 data bits, 1 stop bit.
const UART_9600_8N1: [u8; 9] = [0x50, 0x00, 0x00, 0x25, 0x80, 0, 0, 3, 0];

/// Paths of the connected devices that could be a UT612.
pub fn devices() -> Result<Vec<String>> {
    Ok(find(&HidApi::new()?))
}

fn find(api: &HidApi) -> Vec<String> {
    api.device_list()
        .filter(|d| d.vendor_id() == VID && d.product_id() == PID)
        .map(|d| d.path().to_string_lossy().into_owned())
        .collect()
}

/// The USB link to the meter.
pub struct Cp2110 {
    device: HidDevice,
}

impl Cp2110 {
    pub fn open() -> Result<Self> {
        let api = HidApi::new()?;
        let mut paths = find(&api);
        match paths.len() {
            0 => Err(Error::NotFound),
            1 => Self::set_up(&api, &paths.remove(0)),
            _ => Err(Error::Ambiguous(paths)),
        }
    }

    /// Only opens a path that [`devices`] lists: setting up any other HID
    /// device as a UART could upset it.
    pub fn open_path(path: &str) -> Result<Self> {
        let api = HidApi::new()?;
        if !find(&api).iter().any(|p| p == path) {
            return Err(Error::NotFound);
        }
        Self::set_up(&api, path)
    }

    fn set_up(api: &HidApi, path: &str) -> Result<Self> {
        let path = std::ffi::CString::new(path).map_err(|_| Error::NotFound)?;
        let device = api.open_path(&path)?;
        device.send_feature_report(&UART_9600_8N1)?;
        device.send_feature_report(&UART_ENABLE)?;
        let mut link = Self { device };
        link.discard()?;
        Ok(link)
    }
}

impl Link for Cp2110 {
    fn receive(&mut self, buf: &mut Vec<u8>, timeout: Duration) -> Result<usize> {
        // Report ID 1 to 63 is the number of bytes that follow.
        let mut report = [0; 64];
        let millis = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        let len = self.device.read_timeout(&mut report, millis)?;
        let data = &report[..len];
        let Some((&count, data)) = data.split_first() else {
            return Ok(0);
        };
        let data = &data[..data.len().min(count.into())];
        buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn discard(&mut self) -> Result<()> {
        // The chip's buffer, then the reports the system has queued.
        self.device.send_feature_report(&PURGE_RECEIVED)?;
        while self.receive(&mut Vec::new(), Duration::ZERO)? > 0 {}
        Ok(())
    }
}
