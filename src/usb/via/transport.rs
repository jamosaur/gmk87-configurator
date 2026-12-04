//! Moving single packets to and from interface 1 (section 2): 32 bytes out, 32 bytes in. The
//! report number that the operating system wants in front of a write is this layer's business.

use super::PACKET_LEN;
use crate::usb::{Found, UsbError};
use std::time::Duration;

pub trait ViaTransport {
    /// Send one packet. Anything but a complete write is an error.
    fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError>;
    /// Wait up to `timeout` for one input report. `Ok(None)` means the time ran out.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError>;
    /// The waits of section 2.6. The mock overrides this so tests do not sleep.
    fn pause(&mut self, d: Duration) {
        std::thread::sleep(d)
    }
}

impl<T: ViaTransport + ?Sized> ViaTransport for Box<T> {
    fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError> {
        (**self).write(packet)
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        (**self).read(timeout)
    }
    fn pause(&mut self, d: Duration) {
        (**self).pause(d)
    }
}

impl<T: ViaTransport + ?Sized> ViaTransport for &mut T {
    fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError> {
        (**self).write(packet)
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        (**self).read(timeout)
    }
    fn pause(&mut self, d: Duration) {
        (**self).pause(d)
    }
}

/// An opened VIA interface and the firmware version the device list gave for it.
pub struct OpenedVia {
    pub transport: Box<dyn ViaTransport + Send>,
    /// The USB descriptor's `bcdDevice`.
    pub firmware_version: u16,
    pub found: Option<Found>,
}

/// The report handed to the HID layer for a packet: report number 0, then the 32 bytes. The
/// interface has no report ID, and only this form is proven (section 2.3).
pub fn framed(packet: &[u8; PACKET_LEN]) -> [u8; PACKET_LEN + 1] {
    let mut report = [0u8; PACKET_LEN + 1];
    report[1..].copy_from_slice(packet);
    report
}

#[cfg(feature = "hid")]
pub use hid::{HidapiViaTransport, find, open};

/// Opens the one connected keyboard's VIA interface. This build has no USB support.
#[cfg(not(feature = "hid"))]
pub fn open() -> Result<OpenedVia, UsbError> {
    Err(UsbError::Io(
        "this build has no USB support (the `hid` feature is off)".into(),
    ))
}

/// Whether a keyboard's VIA interface is in the device list. This build has no USB support.
#[cfg(not(feature = "hid"))]
pub fn present() -> Result<bool, UsbError> {
    Ok(false)
}

/// Whether a keyboard's VIA interface is in the device list. Opens nothing.
#[cfg(feature = "hid")]
pub fn present() -> Result<bool, UsbError> {
    Ok(!find()?.is_empty())
}

#[cfg(feature = "hid")]
mod hid {
    use super::{OpenedVia, ViaTransport, framed};
    use crate::usb::via::{INTERFACE, PACKET_LEN, USAGE, USAGE_PAGE};
    use crate::usb::{Found, PRODUCT_ID, UsbError, VENDOR_ID};
    use std::ffi::CString;
    use std::time::Duration;

    pub struct HidapiViaTransport {
        dev: hidapi::HidDevice,
    }

    impl ViaTransport for HidapiViaTransport {
        fn write(&mut self, packet: &[u8; PACKET_LEN]) -> Result<(), UsbError> {
            let report = framed(packet);
            match self.dev.write(&report) {
                // One Windows backend reports 0 for a write that completed at once (section 7.2).
                Ok(n) if n == report.len() || cfg!(windows) => Ok(()),
                Ok(n) => Err(UsbError::Io(format!(
                    "wrote {n} of {} bytes to the keyboard",
                    report.len()
                ))),
                Err(e) => Err(UsbError::Io(format!("writing to the keyboard: {e}"))),
            }
        }

        fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
            let mut buf = [0u8; 64];
            let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
            match self.dev.read_timeout(&mut buf, ms) {
                Ok(0) => Ok(None),
                Ok(n) => Ok(Some(buf[..n].to_vec())),
                Err(e) => Err(UsbError::Io(format!("reading from the keyboard: {e}"))),
            }
        }
    }

    fn matching(api: &hidapi::HidApi) -> Vec<(CString, Found)> {
        api.device_list()
            .filter(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
            // The interface is known by what it is, never by its place in a list.
            .filter(|d| d.usage_page() == USAGE_PAGE && d.usage() == USAGE)
            .filter(|d| d.interface_number() < 0 || d.interface_number() == INTERFACE)
            .map(|d| {
                let found = Found {
                    path: d.path().to_string_lossy().into_owned(),
                    firmware_version: d.release_number(),
                    manufacturer: d
                        .manufacturer_string()
                        .map(str::to_owned)
                        .filter(|s| !s.is_empty()),
                    product: d
                        .product_string()
                        .map(str::to_owned)
                        .filter(|s| !s.is_empty()),
                    interface: Some(d.interface_number()).filter(|&n| n >= 0),
                };
                (d.path().to_owned(), found)
            })
            .collect()
    }

    /// The VIA interface of every connected keyboard. Reads the device list only: nothing is
    /// opened.
    pub fn find() -> Result<Vec<Found>, UsbError> {
        let api =
            hidapi::HidApi::new().map_err(|e| UsbError::Io(format!("listing USB devices: {e}")))?;
        Ok(matching(&api).into_iter().map(|(_, found)| found).collect())
    }

    /// Opens the one connected keyboard's VIA interface: `NotFound` with none, `Ambiguous` with
    /// several.
    pub fn open() -> Result<OpenedVia, UsbError> {
        let api =
            hidapi::HidApi::new().map_err(|e| UsbError::Io(format!("listing USB devices: {e}")))?;
        let mut all = matching(&api);
        let (path, found) = match all.len() {
            0 => return Err(UsbError::NotFound),
            1 => all.remove(0),
            n => return Err(UsbError::Ambiguous(n)),
        };
        let dev = api
            .open_path(&path)
            .map_err(|e| UsbError::Io(format!("opening {}: {e}", found.path)))?;
        Ok(OpenedVia {
            transport: Box::new(HidapiViaTransport { dev }),
            firmware_version: found.firmware_version,
            found: Some(found),
        })
    }
}
