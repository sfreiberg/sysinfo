// Take a look at the license at the top of the repository in the LICENSE file.

cfg_select! {
    target_os = "freebsd" => {
        pub(crate) mod freebsd;
        #[allow(unused_imports)]
        pub(crate) use freebsd::*;

        #[allow(unused_imports)]
        pub(crate) use libc::__error as libc_errno;
    }
    target_os = "netbsd" => {
        pub(crate) mod netbsd;
        #[allow(unused_imports)]
        pub(crate) use netbsd::*;

        #[allow(unused_imports)]
        pub(crate) use libc::__errno as libc_errno;
    }
    target_os = "openbsd" => {
        pub(crate) mod openbsd;
        #[allow(unused_imports)]
        pub(crate) use openbsd::*;
        #[cfg(feature = "system")]
        pub use openbsd::{MINIMUM_CPU_UPDATE_INTERVAL, SUPPORTED_SIGNALS};

        #[allow(unused_imports)]
        pub(crate) use libc::__errno as libc_errno;
    }
}

// `common`, `system_common` and `network_common` are shared by FreeBSD and NetBSD. OpenBSD has
// its own copy of what it needs, in `openbsd/`.
cfg_select! {
    all(feature = "system", not(target_os = "openbsd")) => {
        pub mod system_common;

        pub use self::system_common::*;
        pub use crate::sys::system::MINIMUM_CPU_UPDATE_INTERVAL;
    }
    _ => {}
}
cfg_select! {
    all(feature = "network", not(target_os = "openbsd")) => {
        pub mod network_common;

        pub(crate) use self::network_common::*;
    }
    _ => {}
}

#[cfg(not(target_os = "openbsd"))]
mod common;

// Little trick to ensure `rustfmt` works on all files.
#[cfg(any())]
mod freebsd;
#[cfg(any())]
mod netbsd;
#[cfg(any())]
mod network_common;
#[cfg(any())]
mod openbsd;
#[cfg(any())]
mod system_common;
