// Take a look at the license at the top of the repository in the LICENSE file.

// OpenBSD has neither `sysctlbyname` nor `sysctlnametomib`: every `sysctl` call in this module
// uses a numeric MIB.

#[cfg(feature = "system")]
use std::ffi::{CStr, OsStr, OsString};
#[cfg(feature = "system")]
use std::os::unix::ffi::OsStrExt;

/// Reads a fixed-size value. Fails if the kernel returns a different size than `T`'s.
#[cfg(any(feature = "system", feature = "component"))]
pub(crate) unsafe fn get_sys_value<T: Sized>(mib: &[libc::c_int], value: &mut T) -> bool {
    let mut len = std::mem::size_of::<T>() as libc::size_t;
    let original = len;
    unsafe {
        libc::sysctl(
            mib.as_ptr(),
            mib.len() as _,
            value as *mut _ as *mut _,
            &mut len,
            std::ptr::null_mut(),
            0,
        ) == 0
            && len == original
    }
}

#[cfg(any(feature = "disk", feature = "system", feature = "component"))]
pub(crate) fn c_buf_to_utf8_str(buf: &[libc::c_char]) -> Option<&str> {
    unsafe {
        let buf: &[u8] = std::slice::from_raw_parts(buf.as_ptr() as _, buf.len());
        std::str::from_utf8(if let Some(pos) = buf.iter().position(|x| *x == 0) {
            // Shrink buffer to terminate the null bytes
            &buf[..pos]
        } else {
            buf
        })
        .ok()
    }
}

#[cfg(feature = "system")]
pub(crate) fn c_buf_to_utf8_string(buf: &[libc::c_char]) -> Option<String> {
    c_buf_to_utf8_str(buf).map(|s| s.to_owned())
}

#[cfg(feature = "system")]
pub(crate) fn c_buf_to_os_str(buf: &[libc::c_char]) -> &OsStr {
    unsafe {
        let buf: &[u8] = std::slice::from_raw_parts(buf.as_ptr() as _, buf.len());
        OsStr::from_bytes(if let Some(pos) = buf.iter().position(|x| *x == 0) {
            // Shrink buffer to terminate the null bytes
            &buf[..pos]
        } else {
            buf
        })
    }
}

/// Calls `sysctl` with a raw output buffer. With a null `data`, `len` receives the size needed.
#[cfg(any(feature = "disk", feature = "system"))]
pub(crate) unsafe fn get_sysctl_raw(
    mib: &[libc::c_int],
    data: *mut (),
    len: &mut libc::size_t,
) -> bool {
    unsafe {
        libc::sysctl(
            mib.as_ptr(),
            mib.len() as _,
            data as _,
            len,
            std::ptr::null_mut(),
            0,
        ) == 0
    }
}

/// Reads a string value of unknown length.
#[cfg(feature = "system")]
pub(crate) unsafe fn get_sys_value_str(mib: &[libc::c_int]) -> Option<String> {
    let mut size = 0;

    unsafe {
        if !get_sysctl_raw(mib, std::ptr::null_mut(), &mut size) || size == 0 {
            return None;
        }
        // now create a buffer with the size and get the real value
        let mut buf: Vec<libc::c_char> = vec![0; size as _];

        if get_sysctl_raw(mib, buf.as_mut_ptr() as *mut _, &mut size) && size > 0 {
            c_buf_to_utf8_string(&buf[..size])
        } else {
            None
        }
    }
}

/// Reads an `argv`-like array (`KERN_PROC_ARGS`): the kernel writes a NULL-terminated array of
/// pointers into the buffer, followed by the strings they point to.
#[cfg(feature = "system")]
pub(crate) unsafe fn from_cstr_array(ptr: *const *const libc::c_char) -> Vec<OsString> {
    if ptr.is_null() {
        return Vec::new();
    }
    let mut max = 0;
    loop {
        unsafe {
            let ptr = ptr.add(max);
            if (*ptr).is_null() {
                break;
            }
        }
        max += 1;
    }
    if max == 0 {
        return Vec::new();
    }
    let mut ret = Vec::with_capacity(max);

    for pos in 0..max {
        unsafe {
            let p = ptr.add(pos);
            ret.push(OsStr::from_bytes(CStr::from_ptr(*p).to_bytes()).to_os_string());
        }
    }
    ret
}

#[cfg(feature = "system")]
pub(crate) fn boot_time() -> Result<u64, crate::Error> {
    let mut boot_time = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    unsafe {
        if get_sys_value(&[libc::CTL_KERN, libc::KERN_BOOTTIME], &mut boot_time) {
            Ok(boot_time.tv_sec as _)
        } else {
            Err(crate::Error::from("sysctl failed"))
        }
    }
}

// Needed to fill the process list from several threads at once.
#[cfg(feature = "system")]
pub(crate) struct WrapMap<'a>(
    pub std::cell::UnsafeCell<&'a mut std::collections::HashMap<crate::Pid, crate::Process>>,
);

#[cfg(feature = "system")]
unsafe impl Send for WrapMap<'_> {}
#[cfg(feature = "system")]
unsafe impl Sync for WrapMap<'_> {}
