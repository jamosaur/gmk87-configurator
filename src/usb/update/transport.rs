//! Finding and opening interface 2, where report 5 is the update channel (section 2.1). Its
//! reports are 64 bytes with the report number first, the same shape as the screen interface's
//! requests, so the same [`Transport`] carries them.
//!
//! The interface has no OUT endpoint: the operating system delivers a write as a SET_REPORT
//! control transfer, which is what the firmware listens for (section 3.1). Its IN endpoint also
//! carries the key, media and mouse reports (numbers 1, 2, 3 and 6); the layer above skips them.

#[cfg(not(feature = "hid"))]
use crate::usb::{Found, Opened, UsbError};

#[cfg(feature = "hid")]
pub use hid::{find, open};

/// Opens the one connected keyboard's update interface. This build has no USB support.
#[cfg(not(feature = "hid"))]
pub fn open() -> Result<Opened, UsbError> {
    Err(UsbError::Io(
        "this build has no USB support (the `hid` feature is off)".into(),
    ))
}

/// The update interface of every connected keyboard. This build has no USB support.
#[cfg(not(feature = "hid"))]
pub fn find() -> Result<Vec<Found>, UsbError> {
    Ok(Vec::new())
}

#[cfg(feature = "hid")]
mod hid {
    use crate::usb::transport::HidapiTransport;
    use crate::usb::update::{INTERFACE, USAGE_PAGE};
    use crate::usb::{Found, Opened, PRODUCT_ID, UsbError, VENDOR_ID};
    use std::ffi::CString;

    fn matching(api: &hidapi::HidApi) -> Vec<(CString, Found)> {
        let mut all: Vec<(CString, Found)> = api
            .device_list()
            .filter(|d| d.vendor_id() == VENDOR_ID && d.product_id() == PRODUCT_ID)
            // The interface is known by what it is, never by its place in a list. The
            // collection's usage is 0 and the updater does not compare it either.
            .filter(|d| d.usage_page() == USAGE_PAGE)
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
            .collect();
        // One entry for each keyboard, however the system lists the interface's collections.
        all.dedup_by(|a, b| a.0 == b.0);
        all
    }

    /// The update interface of every connected keyboard. Reads the device list only: nothing
    /// is opened.
    pub fn find() -> Result<Vec<Found>, UsbError> {
        let api =
            hidapi::HidApi::new().map_err(|e| UsbError::Io(format!("listing USB devices: {e}")))?;
        Ok(matching(&api).into_iter().map(|(_, found)| found).collect())
    }

    /// Opens the one connected keyboard's update interface: `NotFound` with none, `Ambiguous`
    /// with several.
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
            transport: Box::new(HidapiTransport::over(dev)),
            found: Some(found),
        })
    }

    /// Needs a keyboard, and only looks: `cargo test --lib -- --ignored --nocapture
    /// the_update_interface`. It reads the device list. Nothing is opened and nothing is sent.
    #[test]
    #[ignore = "reads the USB device list for a real keyboard"]
    fn the_update_interface_is_in_the_device_list() {
        let found = find().expect("listing devices");
        println!("found: {found:#?}");
        assert_eq!(found.len(), 1, "exactly one keyboard's update interface");
        assert_eq!(found[0].interface, Some(INTERFACE));
    }
}
