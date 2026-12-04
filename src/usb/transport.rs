//! Moving single HID reports to and from the screen interface (spec section 2).

use super::{REQUEST_LEN, UsbError};
use std::time::Duration;

/// One HID interface, in the form of section 2.3: 64 bytes out and 8 bytes in, report ID first.
pub trait Transport {
    /// Send one report. Anything but a complete write is an error.
    fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError>;
    /// Wait up to `timeout` for one input report. `Ok(None)` means the time ran out.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError>;
    /// The pauses of section 2.6. The mock overrides this so tests do not sleep.
    fn pause(&mut self, d: Duration) {
        std::thread::sleep(d)
    }
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError> {
        (**self).write(report)
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        (**self).read(timeout)
    }
    fn pause(&mut self, d: Duration) {
        (**self).pause(d)
    }
}

impl<T: Transport + ?Sized> Transport for &mut T {
    fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError> {
        (**self).write(report)
    }
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, UsbError> {
        (**self).read(timeout)
    }
    fn pause(&mut self, d: Duration) {
        (**self).pause(d)
    }
}

/// What the device list shows for one keyboard's screen interface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The operating system's name for the interface (`/dev/hidraw4` on Linux).
    pub path: String,
    /// The USB descriptor's `bcdDevice`: the version of the running firmware, 0x0112 for V0112.
    pub firmware_version: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    /// The USB interface number where the system reports one.
    pub interface: Option<i32>,
}

/// An opened keyboard: the transport to it and what the device list said about it. `found` is
/// `None` for a transport that isn't a USB device (the mock).
pub struct Opened {
    pub transport: Box<dyn Transport + Send>,
    pub found: Option<Found>,
}

#[cfg(feature = "hid")]
pub use hid::{HidapiTransport, find, open};

/// Opens the one connected keyboard. This build has no USB support.
#[cfg(not(feature = "hid"))]
pub fn open() -> Result<Opened, UsbError> {
    Err(UsbError::Io(
        "this build has no USB support (the `hid` feature is off)".into(),
    ))
}

#[cfg(feature = "hid")]
mod hid {
    use super::{Found, Opened, Transport};
    use crate::usb::{INTERFACE, PRODUCT_ID, REQUEST_LEN, USAGE, USAGE_PAGE, UsbError, VENDOR_ID};
    use std::ffi::CString;
    use std::time::Duration;

    pub struct HidapiTransport {
        dev: hidapi::HidDevice,
    }

    impl HidapiTransport {
        /// Over another of the keyboard's interfaces that takes 64-byte reports.
        pub(crate) fn over(dev: hidapi::HidDevice) -> HidapiTransport {
            HidapiTransport { dev }
        }
    }

    impl Transport for HidapiTransport {
        fn write(&mut self, report: &[u8; REQUEST_LEN]) -> Result<(), UsbError> {
            match self.dev.write(report) {
                Ok(n) if n == REQUEST_LEN => Ok(()),
                Ok(n) => Err(UsbError::Io(format!(
                    "wrote {n} of {REQUEST_LEN} bytes to the keyboard"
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

    /// The screen interface of every connected keyboard. Reads the device list only: nothing
    /// is opened.
    pub fn find() -> Result<Vec<Found>, UsbError> {
        let api =
            hidapi::HidApi::new().map_err(|e| UsbError::Io(format!("listing USB devices: {e}")))?;
        Ok(matching(&api).into_iter().map(|(_, found)| found).collect())
    }

    /// Opens the one connected keyboard: `NotFound` with none, `Ambiguous` with several.
    pub fn open() -> Result<Opened, UsbError> {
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
        Ok(Opened {
            transport: Box::new(HidapiTransport { dev }),
            found: Some(found),
        })
    }

    /// Needs a keyboard, so it only runs when asked for:
    /// `cargo test --lib -- --ignored --nocapture the_connected_keyboard`.
    /// It lists the device, opens it and sends the two read commands. Nothing is written.
    #[test]
    #[ignore = "talks to a real keyboard (read-only)"]
    fn the_connected_keyboard_answers_a_read() {
        let found = find().expect("listing devices");
        println!("found: {found:#?}");
        assert_eq!(found.len(), 1, "exactly one keyboard's screen interface");
        let opened = open().expect("opening the keyboard");
        let mut link = crate::usb::Link::new(opened.transport).expect("draining");
        let started = std::time::Instant::now();
        let (device, config) = crate::usb::ops::read_info(&mut link).expect("reading");
        println!("32 exchanges in {:?}", started.elapsed());
        println!("device block {}", crate::usb::hex(device.bytes()));
        println!("settings     {}", crate::usb::hex(config.bytes()));
        assert_eq!(link.acknowledged(), 32);
        assert!(device.has_signature());
        assert_eq!(
            (device.vendor_id(), device.product_id()),
            (VENDOR_ID, PRODUCT_ID)
        );
    }
}
