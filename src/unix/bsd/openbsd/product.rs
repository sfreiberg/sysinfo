// Take a look at the license at the top of the repository in the LICENSE file.

use super::ffi;
use super::utils::get_sys_value_str;
use crate::Error;

// The system's `hw.vendor`, `hw.product`, `hw.version`, `hw.serialno` and `hw.uuid`, which the
// kernel takes from SMBIOS (or the device tree). Each fails when the firmware doesn't give it.
fn get_hw_string(id: libc::c_int, what: &str) -> Result<String, Error> {
    unsafe { get_sys_value_str(&[libc::CTL_HW, id]) }
        .ok_or_else(|| Error::Other(format!("failed to retrieve product {what}").into()))
}

pub(crate) struct ProductInner;

impl ProductInner {
    pub(crate) fn family() -> Result<String, Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn name() -> Result<String, Error> {
        get_hw_string(ffi::HW_PRODUCT, "name")
    }

    pub(crate) fn serial_number() -> Result<String, Error> {
        get_hw_string(ffi::HW_SERIALNO, "serial number")
    }

    pub(crate) fn stock_keeping_unit() -> Result<String, Error> {
        Err(Error::Unsupported)
    }

    pub(crate) fn uuid() -> Result<String, Error> {
        get_hw_string(ffi::HW_UUID, "uuid")
    }

    pub(crate) fn version() -> Result<String, Error> {
        get_hw_string(ffi::HW_VERSION, "version")
    }

    pub(crate) fn vendor_name() -> Result<String, Error> {
        get_hw_string(ffi::HW_VENDOR, "vendor name")
    }
}
