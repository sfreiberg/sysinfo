// Take a look at the license at the top of the repository in the LICENSE file.

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use libc::c_char;

use super::ffi;
use super::utils::{c_buf_to_utf8_str, get_sysctl_raw};
use crate::{Disk, DiskKind, DiskRefreshKind, DiskUsage, DisksInner, Error};

#[derive(Debug)]
#[cfg_attr(test, derive(Default))]
pub(crate) struct DiskInner {
    name: OsString,
    c_mount_point: Vec<c_char>,
    device_id: Option<u64>, //  Unix device id (st_dev)
    /// The drive's name in `hw.diskstats`, like "sd0" for "/dev/sd0a". Empty when the file system
    /// isn't on a drive.
    drive_name: Vec<u8>,
    mount_point: PathBuf,
    total_space: u64,
    available_space: u64,
    pub(crate) file_system: OsString,
    is_removable: bool,
    is_read_only: bool,
    read_bytes: u64,
    old_read_bytes: u64,
    written_bytes: u64,
    old_written_bytes: u64,
    updated: bool,
}

impl DiskInner {
    pub(crate) fn kind(&self) -> DiskKind {
        // Currently don't know how to retrieve this information on OpenBSD.
        DiskKind::Unknown(-1)
    }

    pub(crate) fn name(&self) -> &OsStr {
        &self.name
    }

    pub(crate) fn id(&self) -> Option<u64> {
        self.device_id
    }

    pub(crate) fn file_system(&self) -> &OsStr {
        &self.file_system
    }

    pub(crate) fn mount_point(&self) -> &Path {
        &self.mount_point
    }

    pub(crate) fn total_space(&self) -> u64 {
        self.total_space
    }

    pub(crate) fn available_space(&self) -> u64 {
        self.available_space
    }

    pub(crate) fn is_removable(&self) -> bool {
        self.is_removable
    }

    pub(crate) fn is_read_only(&self) -> bool {
        self.is_read_only
    }

    pub(crate) fn refresh_specifics(&mut self, refresh_kind: DiskRefreshKind) -> bool {
        refresh_disk(self, refresh_kind)
    }

    pub(crate) fn usage(&self) -> DiskUsage {
        DiskUsage {
            read_bytes: self.read_bytes.saturating_sub(self.old_read_bytes),
            total_read_bytes: self.read_bytes,
            written_bytes: self.written_bytes.saturating_sub(self.old_written_bytes),
            total_written_bytes: self.written_bytes,
        }
    }

    fn update_io(&mut self, drive: &ffi::diskstats) {
        self.old_read_bytes = self.read_bytes;
        self.old_written_bytes = self.written_bytes;
        self.read_bytes = drive.ds_rbytes;
        self.written_bytes = drive.ds_wbytes;
    }
}

impl DisksInner {
    pub(crate) fn new() -> Result<Self, Error> {
        Ok(Self {
            disks: Vec::with_capacity(2),
        })
    }

    pub(crate) fn refresh_specifics(
        &mut self,
        remove_not_listed_disks: bool,
        refresh_kind: DiskRefreshKind,
    ) {
        unsafe { get_all_list(&mut self.disks, remove_not_listed_disks, refresh_kind) }
    }

    pub(crate) fn list(&self) -> &[Disk] {
        &self.disks
    }

    pub(crate) fn list_mut(&mut self) -> &mut [Disk] {
        &mut self.disks
    }
}

/// Returns `(total_space, available_space, is_read_only)`, counted as `df` does.
unsafe fn get_statfs(c_mount_point: &[c_char]) -> Option<(u64, u64, bool)> {
    let mut fs: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c_mount_point.as_ptr(), &mut fs) < 0 } {
        sysinfo_debug!("statfs failed");
        None
    } else {
        let block_size = fs.f_bsize as u64;
        Some((
            fs.f_blocks.saturating_mul(block_size),
            // Negative when the space reserved for root is in use.
            (fs.f_bavail.max(0) as u64).saturating_mul(block_size),
            (fs.f_flags & libc::MNT_RDONLY as u32) != 0,
        ))
    }
}

fn refresh_disk(disk: &mut DiskInner, refresh_kind: DiskRefreshKind) -> bool {
    if refresh_kind.storage() {
        unsafe {
            if let Some((total_space, available_space, is_read_only)) =
                get_statfs(&disk.c_mount_point)
            {
                disk.total_space = total_space;
                disk.available_space = available_space;
                disk.is_read_only = is_read_only;
            }
        }
    }

    if refresh_kind.io_usage() {
        unsafe {
            refresh_disk_io(std::slice::from_mut(disk));
        }
    }

    true
}

trait DiskIo {
    fn inner(&mut self) -> &mut DiskInner;
}

impl DiskIo for Disk {
    fn inner(&mut self) -> &mut DiskInner {
        &mut self.inner
    }
}

impl DiskIo for DiskInner {
    fn inner(&mut self) -> &mut DiskInner {
        self
    }
}

/// `hw.diskstats` (HW_DISKSTATS): one `struct diskstats` per drive. A drive's counters are
/// given to every file system on it, so all partitions of a drive show the drive's totals.
unsafe fn get_drives() -> Option<Vec<ffi::diskstats>> {
    const ELEM_SIZE: usize = std::mem::size_of::<ffi::diskstats>();
    let mib = [libc::CTL_HW, ffi::HW_DISKSTATS];
    loop {
        let mut size: libc::size_t = 0;
        unsafe {
            if !get_sysctl_raw(&mib, null_mut(), &mut size) {
                sysinfo_debug!("failed to get diskstats info");
                return None;
            }
        }
        let nb_drives = size / ELEM_SIZE;
        if nb_drives < 1 {
            sysinfo_debug!("no drive");
            return None;
        }
        let mut drives: Vec<ffi::diskstats> = Vec::with_capacity(nb_drives);
        let mut size = nb_drives * ELEM_SIZE;
        unsafe {
            if !get_sysctl_raw(&mib, drives.as_mut_ptr() as *mut _, &mut size) {
                if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOMEM) {
                    // A drive was attached in between, try again.
                    continue;
                }
                sysinfo_debug!("failed to get diskstats drives");
                return None;
            }
            drives.set_len(size / ELEM_SIZE);
        }
        return Some(drives);
    }
}

unsafe fn refresh_disk_io<T: DiskIo>(disks: &mut [T]) {
    let Some(drives) = (unsafe { get_drives() }) else {
        return;
    };
    for disk in disks {
        let disk = disk.inner();
        if disk.drive_name.is_empty() {
            continue;
        }
        if let Some(drive) = drives.iter().find(|drive| {
            c_buf_to_utf8_str(&drive.ds_name).is_some_and(|name| name.as_bytes() == disk.drive_name)
        }) {
            disk.update_io(drive);
        }
    }
}

/// The drive a file system is mounted from, as `hw.diskstats` names it: "/dev/sd0a" is
/// partition "a" of drive "sd0". OpenBSD partitions are "a" to "p". Anything not under "/dev/"
/// isn't on a drive.
fn get_drive_name(mounted_from: &str) -> Vec<u8> {
    let Some(device) = mounted_from.strip_prefix("/dev/") else {
        return Vec::new();
    };
    let device = device.as_bytes();
    match device {
        [drive @ .., unit, partition]
            if unit.is_ascii_digit() && (b'a'..=b'p').contains(partition) =>
        {
            let mut drive = drive.to_vec();
            drive.push(*unit);
            drive
        }
        _ => device.to_vec(),
    }
}

pub unsafe fn get_all_list(
    container: &mut Vec<Disk>,
    remove_not_listed_disks: bool,
    refresh_kind: DiskRefreshKind,
) {
    let mut mnt_buf: *mut libc::statfs = null_mut();

    let count = unsafe { libc::getmntinfo(&mut mnt_buf, libc::MNT_NOWAIT) };
    if count < 1 {
        return;
    }

    let mnt_buf: &[libc::statfs] = unsafe { std::slice::from_raw_parts(mnt_buf as _, count as _) };

    for fs_info in mnt_buf {
        // Non-local disk.
        if (fs_info.f_flags & libc::MNT_LOCAL as u32) == 0 {
            continue;
        }
        if fs_info.f_mntfromname[0] == 0 || fs_info.f_mntonname[0] == 0 {
            // If we have missing information, no need to look any further...
            continue;
        }

        let fs_type: Vec<u8> = {
            let len = fs_info
                .f_fstypename
                .iter()
                .position(|x| *x == 0)
                .unwrap_or(fs_info.f_fstypename.len());
            fs_info.f_fstypename[..len]
                .iter()
                .map(|c| c.to_ne_bytes()[0])
                .collect()
        };
        match &fs_type[..] {
            // Memory file systems.
            b"tmpfs" | b"mfs" => {
                sysinfo_debug!(
                    "Memory filesystem `{:?}`, ignoring it.",
                    c_buf_to_utf8_str(&fs_info.f_fstypename),
                );
                continue;
            }
            _ => {}
        }

        let mount_point = match c_buf_to_utf8_str(&fs_info.f_mntonname) {
            Some(m) => m,
            None => {
                sysinfo_debug!("Cannot get disk mount point, ignoring it.");
                continue;
            }
        };

        // Device name from f_mntfromname (e.g., "/dev/sd0a")
        let mounted_from = match c_buf_to_utf8_str(&fs_info.f_mntfromname) {
            Some(device_name) => device_name,
            None => {
                sysinfo_debug!("Cannot get disk device name, ignoring it.");
                continue;
            }
        };
        let name = OsString::from(mounted_from);

        if let Some(disk) = container.iter_mut().find(|d| {
            d.inner.name == name
                && d.inner.mount_point.as_os_str() == OsStr::new(mount_point)
                && d.inner.file_system.as_encoded_bytes() == &fs_type[..]
        }) {
            // I/O usage is updated for all disks at once at the end.
            refresh_disk(&mut disk.inner, refresh_kind.without_io_usage());
            disk.inner.updated = true;
        } else {
            let drive_name = get_drive_name(mounted_from);
            // Optical drives are removable. OpenBSD doesn't tell USB drives apart: they are "sd"
            // drives like the others.
            let is_removable = drive_name.starts_with(b"cd");

            let device_id = std::fs::metadata(mount_point)
                .ok()
                .map(|metadata| metadata.dev());

            let mut disk = DiskInner {
                name,
                c_mount_point: fs_info.f_mntonname.to_vec(),
                device_id,
                drive_name,
                mount_point: PathBuf::from(mount_point),
                total_space: 0,
                available_space: 0,
                file_system: OsString::from_vec(fs_type),
                is_removable,
                is_read_only: false,
                read_bytes: 0,
                old_read_bytes: 0,
                written_bytes: 0,
                old_written_bytes: 0,
                updated: true,
            };
            // I/O usage is updated for all disks at once at the end.
            refresh_disk(&mut disk, refresh_kind.without_io_usage());
            container.push(Disk { inner: disk });
        }
    }

    if remove_not_listed_disks {
        container.retain_mut(|disk| {
            if !disk.inner.updated {
                return false;
            }
            disk.inner.updated = false;
            true
        });
    } else {
        for c in container.iter_mut() {
            c.inner.updated = false;
        }
    }

    if refresh_kind.io_usage() {
        unsafe {
            refresh_disk_io(container);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::get_drive_name;

    #[test]
    fn drive_names() {
        assert_eq!(get_drive_name("/dev/sd0a"), b"sd0");
        assert_eq!(get_drive_name("/dev/sd12p"), b"sd12");
        assert_eq!(get_drive_name("/dev/wd1d"), b"wd1");
        assert_eq!(get_drive_name("/dev/cd0c"), b"cd0");
        assert_eq!(get_drive_name("/dev/vnd0a"), b"vnd0");
        // Not a partition letter.
        assert_eq!(get_drive_name("/dev/sd0q"), b"sd0q");
        assert_eq!(get_drive_name("/dev/sd0"), b"sd0");
        // Not a device.
        assert_eq!(get_drive_name("server:/export"), b"");
        assert_eq!(get_drive_name("tmpfs"), b"");
    }
}
