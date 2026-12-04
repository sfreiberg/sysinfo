// Take a look at the license at the top of the repository in the LICENSE file.

use std::collections::{HashMap, hash_map};
use std::ffi::{CStr, OsString};
use std::os::unix::ffi::OsStringExt;

use crate::network::refresh_networks_addresses;
use crate::{Error, InterfaceOperationalState, IpNetwork, MacAddr, NetworkData};

macro_rules! old_and_new {
    ($ty_:expr, $name:ident, $old:ident, $data:expr) => {{
        $ty_.$old = $ty_.$name;
        $ty_.$name = $data.$name;
    }};
}

pub(crate) struct NetworksInner {
    pub(crate) interfaces: HashMap<OsString, NetworkData>,
}

impl NetworksInner {
    pub(crate) fn new() -> Result<Self, Error> {
        Ok(Self {
            interfaces: HashMap::new(),
        })
    }

    pub(crate) fn list(&self) -> &HashMap<OsString, NetworkData> {
        &self.interfaces
    }

    pub(crate) fn refresh(&mut self, remove_not_listed_interfaces: bool) {
        unsafe {
            self.refresh_interfaces();
        }
        if remove_not_listed_interfaces {
            // Remove interfaces which are gone.
            self.interfaces.retain(|_, i| {
                if !i.inner.updated {
                    return false;
                }
                i.inner.updated = false;
                true
            });
        } else {
            for i in self.interfaces.values_mut() {
                i.inner.updated = false;
            }
        }
        // FIXME: Try to find a way to call `getifaddrs` only once. Currently it's called in
        // `Self::refresh_interfaces` and in `refresh_networks_addresses`.
        refresh_networks_addresses(&mut self.interfaces);
    }

    /// Reads the counters `getifaddrs(3)` gives with each interface's `AF_LINK` entry: a
    /// `struct if_data`, the counters `netstat -i` shows.
    unsafe fn refresh_interfaces(&mut self) {
        unsafe {
            let Some(ifaddrs) = InterfaceAddressIterator::new() else {
                sysinfo_debug!("getifaddrs failed");
                return;
            };

            for ifa in ifaddrs {
                let ifa = &*ifa;
                // SAFETY: `ifa_name` is terminated by `\0`.
                let bytes = CStr::from_ptr(ifa.ifa_name).to_bytes();
                let name = OsString::from_vec(bytes.to_owned());
                let flags = ifa.ifa_flags;
                // The `if_data` is copied rather than borrowed: nothing promises it's aligned.
                let data = std::ptr::read_unaligned(ifa.ifa_data as *const libc::if_data);
                let mtu = data.ifi_mtu as u64;
                let baudrate = data.ifi_baudrate;
                let link_speed = if baudrate != 0 { Some(baudrate) } else { None };
                let operational_state = InterfaceOperationalState::from_flag(
                    flags as libc::c_int,
                    data.ifi_link_state as libc::c_int,
                );

                match self.interfaces.entry(name) {
                    hash_map::Entry::Occupied(mut e) => {
                        let interface = e.get_mut();
                        let interface = &mut interface.inner;

                        old_and_new!(interface, ifi_ibytes, old_ifi_ibytes, data);
                        old_and_new!(interface, ifi_obytes, old_ifi_obytes, data);
                        old_and_new!(interface, ifi_ipackets, old_ifi_ipackets, data);
                        old_and_new!(interface, ifi_opackets, old_ifi_opackets, data);
                        old_and_new!(interface, ifi_ierrors, old_ifi_ierrors, data);
                        old_and_new!(interface, ifi_oerrors, old_ifi_oerrors, data);
                        interface.mtu = mtu;
                        interface.link_speed = link_speed;
                        interface.operational_state = operational_state;
                        interface.updated = true;
                    }
                    hash_map::Entry::Vacant(e) => {
                        e.insert(NetworkData {
                            inner: NetworkDataInner {
                                ifi_ibytes: data.ifi_ibytes,
                                old_ifi_ibytes: 0,
                                ifi_obytes: data.ifi_obytes,
                                old_ifi_obytes: 0,
                                ifi_ipackets: data.ifi_ipackets,
                                old_ifi_ipackets: 0,
                                ifi_opackets: data.ifi_opackets,
                                old_ifi_opackets: 0,
                                ifi_ierrors: data.ifi_ierrors,
                                old_ifi_ierrors: 0,
                                ifi_oerrors: data.ifi_oerrors,
                                old_ifi_oerrors: 0,
                                updated: true,
                                mac_addr: MacAddr::UNSPECIFIED,
                                ip_networks: vec![],
                                mtu,
                                link_speed,
                                operational_state,
                            },
                        });
                    }
                }
            }
        }
    }
}

/// Goes through the `AF_LINK` entries of `getifaddrs(3)`, one per interface.
struct InterfaceAddressIterator {
    /// Pointer to the current `ifaddrs` struct.
    ifap: *mut libc::ifaddrs,
    /// Pointer to the first element in linked list.
    buf: *mut libc::ifaddrs,
}

impl InterfaceAddressIterator {
    fn new() -> Option<Self> {
        let mut ifap = std::ptr::null_mut();
        if unsafe { retry_eintr!(libc::getifaddrs(&mut ifap)) } == 0 && !ifap.is_null() {
            Some(Self { ifap, buf: ifap })
        } else {
            None
        }
    }
}

impl Iterator for InterfaceAddressIterator {
    type Item = *mut libc::ifaddrs;

    fn next(&mut self) -> Option<Self::Item> {
        unsafe {
            while !self.ifap.is_null() {
                // Safety: `ifap` is already checked as non-null in the loop condition.
                let ifap = self.ifap;
                let r_ifap = &*ifap;
                self.ifap = r_ifap.ifa_next;

                if r_ifap.ifa_addr.is_null()
                    || r_ifap.ifa_name.is_null()
                    || r_ifap.ifa_data.is_null()
                    || (*r_ifap.ifa_addr).sa_family as libc::c_int != libc::AF_LINK
                {
                    continue;
                }
                return Some(ifap);
            }
            None
        }
    }
}

impl Drop for InterfaceAddressIterator {
    fn drop(&mut self) {
        unsafe {
            libc::freeifaddrs(self.buf);
        }
    }
}

pub(crate) struct NetworkDataInner {
    /// Total number of bytes received over interface.
    pub(crate) ifi_ibytes: u64,
    pub(crate) old_ifi_ibytes: u64,
    /// Total number of bytes transmitted over interface.
    pub(crate) ifi_obytes: u64,
    pub(crate) old_ifi_obytes: u64,
    /// Total number of packets received.
    pub(crate) ifi_ipackets: u64,
    pub(crate) old_ifi_ipackets: u64,
    /// Total number of packets transmitted.
    pub(crate) ifi_opackets: u64,
    pub(crate) old_ifi_opackets: u64,
    /// Shows the total number of packets received with error. This includes
    /// too-long-frames errors, ring-buffer overflow errors, CRC errors,
    /// frame alignment errors, fifo overruns, and missed packets.
    pub(crate) ifi_ierrors: u64,
    pub(crate) old_ifi_ierrors: u64,
    /// similar to `ifi_ierrors`
    pub(crate) ifi_oerrors: u64,
    pub(crate) old_ifi_oerrors: u64,
    /// Whether or not the above data has been updated during refresh
    pub(crate) updated: bool,
    /// MAC address
    pub(crate) mac_addr: MacAddr,
    /// IP networks
    pub(crate) ip_networks: Vec<IpNetwork>,
    /// Interface Maximum Transfer Unit (MTU)
    pub(crate) mtu: u64,
    /// Link speed in bits per second
    pub(crate) link_speed: Option<u64>,
    pub(crate) operational_state: InterfaceOperationalState,
}

impl NetworkDataInner {
    pub(crate) fn received(&self) -> u64 {
        self.ifi_ibytes.saturating_sub(self.old_ifi_ibytes)
    }

    pub(crate) fn total_received(&self) -> u64 {
        self.ifi_ibytes
    }

    pub(crate) fn transmitted(&self) -> u64 {
        self.ifi_obytes.saturating_sub(self.old_ifi_obytes)
    }

    pub(crate) fn total_transmitted(&self) -> u64 {
        self.ifi_obytes
    }

    pub(crate) fn packets_received(&self) -> u64 {
        self.ifi_ipackets.saturating_sub(self.old_ifi_ipackets)
    }

    pub(crate) fn total_packets_received(&self) -> u64 {
        self.ifi_ipackets
    }

    pub(crate) fn packets_transmitted(&self) -> u64 {
        self.ifi_opackets.saturating_sub(self.old_ifi_opackets)
    }

    pub(crate) fn total_packets_transmitted(&self) -> u64 {
        self.ifi_opackets
    }

    pub(crate) fn errors_on_received(&self) -> u64 {
        self.ifi_ierrors.saturating_sub(self.old_ifi_ierrors)
    }

    pub(crate) fn total_errors_on_received(&self) -> u64 {
        self.ifi_ierrors
    }

    pub(crate) fn errors_on_transmitted(&self) -> u64 {
        self.ifi_oerrors.saturating_sub(self.old_ifi_oerrors)
    }

    pub(crate) fn total_errors_on_transmitted(&self) -> u64 {
        self.ifi_oerrors
    }

    pub(crate) fn mac_address(&self) -> MacAddr {
        self.mac_addr
    }

    pub(crate) fn ip_networks(&self) -> &[IpNetwork] {
        &self.ip_networks
    }

    pub(crate) fn mtu(&self) -> u64 {
        self.mtu
    }

    pub(crate) fn transmit_link_speed(&self) -> Option<u64> {
        self.link_speed
    }

    pub(crate) fn receive_link_speed(&self) -> Option<u64> {
        self.link_speed
    }

    pub(crate) fn operational_state(&self) -> InterfaceOperationalState {
        self.operational_state
    }
}

impl InterfaceOperationalState {
    pub(crate) fn from_flag(flags: libc::c_int, link_state: libc::c_int) -> Self {
        // OpenBSD's link states, from sys/net/if.h: a link is up from LINK_STATE_UP on
        // (LINK_STATE_HALF_DUPLEX and LINK_STATE_FULL_DUPLEX come after it), and an unknown
        // link state counts as up, as `LINK_STATE_IS_UP` says. Loopback and most virtual
        // interfaces have an unknown link state.
        if (flags & libc::IFF_RUNNING) != 0 {
            if link_state >= libc::LINK_STATE_UP || link_state == libc::LINK_STATE_UNKNOWN {
                InterfaceOperationalState::Up
            } else {
                InterfaceOperationalState::Dormant
            }
        } else {
            InterfaceOperationalState::Down
        }
    }
}
