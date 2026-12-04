// Take a look at the license at the top of the repository in the LICENSE file.

use crate::{
    Cpu, CpuRefreshKind, Error, LoadAvg, MemoryRefreshKind, Pid, Process, ProcessRefreshKind,
    ProcessStatus, ProcessesToUpdate,
};

use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::fmt;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use crate::sys::cpu::CpusWrapper;
use crate::sys::utils::{self, boot_time, get_sys_value, get_sys_value_str, get_sysctl_raw};

use super::ffi;

use libc::c_int;

declare_signals! {
    c_int,
    Signal::Hangup => libc::SIGHUP,
    Signal::Interrupt => libc::SIGINT,
    Signal::Quit => libc::SIGQUIT,
    Signal::Illegal => libc::SIGILL,
    Signal::Trap => libc::SIGTRAP,
    Signal::Abort => libc::SIGABRT,
    Signal::IOT => libc::SIGIOT,
    Signal::Bus => libc::SIGBUS,
    Signal::FloatingPointException => libc::SIGFPE,
    Signal::Kill => libc::SIGKILL,
    Signal::User1 => libc::SIGUSR1,
    Signal::Segv => libc::SIGSEGV,
    Signal::User2 => libc::SIGUSR2,
    Signal::Pipe => libc::SIGPIPE,
    Signal::Alarm => libc::SIGALRM,
    Signal::Term => libc::SIGTERM,
    Signal::Child => libc::SIGCHLD,
    Signal::Continue => libc::SIGCONT,
    Signal::Stop => libc::SIGSTOP,
    Signal::TSTP => libc::SIGTSTP,
    Signal::TTIN => libc::SIGTTIN,
    Signal::TTOU => libc::SIGTTOU,
    Signal::Urgent => libc::SIGURG,
    Signal::XCPU => libc::SIGXCPU,
    Signal::XFSZ => libc::SIGXFSZ,
    Signal::VirtualAlarm => libc::SIGVTALRM,
    Signal::Profiling => libc::SIGPROF,
    Signal::Winch => libc::SIGWINCH,
    Signal::IO => libc::SIGIO,
    Signal::Sys => libc::SIGSYS,
    _ => None,
}

#[doc = include_str!("../../../../md_doc/supported_signals.md")]
pub const SUPPORTED_SIGNALS: &[crate::Signal] = supported_signals();

#[doc = include_str!("../../../../md_doc/minimum_cpu_update_interval.md")]
pub const MINIMUM_CPU_UPDATE_INTERVAL: Duration = Duration::from_millis(250);

impl fmt::Display for ProcessStatus {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match *self {
            ProcessStatus::Idle => "Idle",
            ProcessStatus::Run => "Runnable",
            ProcessStatus::Sleep => "Sleeping",
            ProcessStatus::Stop => "Stopped",
            ProcessStatus::Zombie => "Zombie",
            ProcessStatus::Dead => "Dead",
            _ => "Unknown",
        })
    }
}

pub(crate) struct SystemInner {
    process_list: HashMap<Pid, Process>,
    mem_total: u64,
    mem_free: u64,
    mem_used: u64,
    mem_available: u64,
    swap_total: u64,
    swap_used: u64,
    system_info: SystemInfo,
    cpus: CpusWrapper,
}

impl SystemInner {
    pub(crate) fn new() -> Result<Self, Error> {
        Ok(Self {
            process_list: HashMap::with_capacity(200),
            mem_total: 0,
            mem_free: 0,
            mem_available: 0,
            mem_used: 0,
            swap_total: 0,
            swap_used: 0,
            system_info: SystemInfo::new(),
            cpus: CpusWrapper::new(),
        })
    }

    pub(crate) fn refresh_memory_specifics(&mut self, refresh_kind: MemoryRefreshKind) {
        if refresh_kind.ram() {
            self.refresh_ram();
        }
        if refresh_kind.swap() {
            self.refresh_swap();
        }
    }

    /// Free memory is `vm.uvmexp`'s free pages and the buffer cache is `vfs.generic.bcachestat`'s
    /// pages, the "Free" and "Cache" of `top`. The buffer cache can be given back, so it counts as
    /// available and not as used. Everything else, the kernel's own memory included, is used.
    ///
    /// `uvmexp.active + uvmexp.wired`, what NetBSD counts as used, leaves out the kernel and the
    /// buffer cache on OpenBSD: its `wired` only counts pages user processes wire.
    fn refresh_ram(&mut self) {
        let mut mem_total: u64 = 0;
        if unsafe { !get_sys_value(&[libc::CTL_HW, ffi::HW_PHYSMEM64], &mut mem_total) } {
            sysinfo_debug!("failed to get memory information: failed to query `hw.physmem`");
            return;
        }

        let mut info = MaybeUninit::<ffi::uvmexp>::uninit();
        let info = unsafe {
            if !get_sys_value(&[libc::CTL_VM, ffi::VM_UVMEXP], &mut info) {
                sysinfo_debug!("failed to get memory information: failed to query `vm.uvmexp`");
                return;
            }
            info.assume_init()
        };
        let mut bcstats = MaybeUninit::<ffi::bcachestats>::uninit();
        let bcstats = unsafe {
            if !get_sys_value(
                &[libc::CTL_VFS, ffi::VFS_GENERIC, ffi::VFS_BCACHESTAT],
                &mut bcstats,
            ) {
                sysinfo_debug!(
                    "failed to get memory information: failed to query `vfs.generic.bcachestat`"
                );
                return;
            }
            bcstats.assume_init()
        };
        let page_size = self.system_info.page_size;

        self.mem_total = mem_total;
        self.mem_free = (info.free.max(0) as u64).saturating_mul(page_size);
        let cache = (bcstats.numbufpages.max(0) as u64).saturating_mul(page_size);
        self.mem_available = self.mem_free.saturating_add(cache).min(mem_total);
        self.mem_used = mem_total - self.mem_available;
    }

    /// Sums the swap devices in use, as `swapctl -s` and `top` do.
    fn refresh_swap(&mut self) {
        let nb_devices = unsafe { ffi::swapctl(ffi::SWAP_NSWAP, std::ptr::null(), 0) };
        if nb_devices < 0 {
            sysinfo_debug!("failed to get swap information: `swapctl(SWAP_NSWAP)` failed");
            return;
        }
        let mut devices: Vec<ffi::swapent> = Vec::with_capacity(nb_devices as usize);
        let nb_devices = unsafe {
            let nb = ffi::swapctl(
                ffi::SWAP_STATS,
                devices.as_mut_ptr() as *const _,
                nb_devices,
            );
            if nb < 0 {
                sysinfo_debug!("failed to get swap information: `swapctl(SWAP_STATS)` failed");
                return;
            }
            nb.min(nb_devices)
        };
        unsafe {
            devices.set_len(nb_devices as usize);
        }

        let (mut total, mut used) = (0, 0);
        for device in devices.iter().filter(|d| d.se_flags & ffi::SWF_ENABLE != 0) {
            total += device.se_nblks.max(0) as u64 * ffi::DEV_BSIZE;
            used += device.se_inuse.max(0) as u64 * ffi::DEV_BSIZE;
        }
        self.swap_total = total;
        self.swap_used = used;
    }

    pub(crate) fn cgroup_limits(&self) -> Option<crate::CGroupLimits> {
        None
    }

    pub(crate) fn refresh_cpu_specifics(&mut self, refresh_kind: CpuRefreshKind) {
        self.cpus.refresh(refresh_kind)
    }

    pub(crate) fn refresh_cpu_list(&mut self, refresh_kind: CpuRefreshKind) {
        self.cpus = CpusWrapper::new();
        self.cpus.refresh(refresh_kind);
    }

    pub(crate) fn refresh_processes_specifics(
        &mut self,
        processes_to_update: ProcessesToUpdate<'_>,
        refresh_kind: ProcessRefreshKind,
    ) -> usize {
        unsafe { self.refresh_procs(processes_to_update, refresh_kind) }
    }

    // COMMON PART
    //
    // Need to be moved into a "common" file to avoid duplication.

    pub(crate) fn processes(&self) -> &HashMap<Pid, Process> {
        &self.process_list
    }

    pub(crate) fn processes_mut(&mut self) -> &mut HashMap<Pid, Process> {
        &mut self.process_list
    }

    pub(crate) fn process(&self, pid: Pid) -> Option<&Process> {
        self.process_list.get(&pid)
    }

    pub(crate) fn global_cpu_usage(&self) -> f32 {
        self.cpus.global_cpu_usage
    }

    pub(crate) fn cpus(&self) -> &[Cpu] {
        &self.cpus.cpus
    }

    pub(crate) fn total_memory(&self) -> u64 {
        self.mem_total
    }

    pub(crate) fn free_memory(&self) -> u64 {
        self.mem_free
    }

    pub(crate) fn available_memory(&self) -> u64 {
        self.mem_available
    }

    pub(crate) fn used_memory(&self) -> u64 {
        self.mem_used
    }

    pub(crate) fn total_swap(&self) -> u64 {
        self.swap_total
    }

    pub(crate) fn free_swap(&self) -> u64 {
        self.swap_total.saturating_sub(self.swap_used)
    }

    pub(crate) fn used_swap(&self) -> u64 {
        self.swap_used
    }

    pub(crate) fn uptime() -> Result<u64, Error> {
        unsafe {
            let csec = libc::time(std::ptr::null_mut());

            Ok(libc::difftime(csec, Self::boot_time()? as _) as u64)
        }
    }

    pub(crate) fn boot_time() -> Result<u64, Error> {
        boot_time()
    }

    pub(crate) fn load_average() -> Result<LoadAvg, Error> {
        let mut loads = vec![0f64; 3];
        unsafe {
            if libc::getloadavg(loads.as_mut_ptr(), 3) == -1 {
                Err(Error::from("getloadavg failed"))
            } else {
                Ok(LoadAvg {
                    one: loads[0],
                    five: loads[1],
                    fifteen: loads[2],
                })
            }
        }
    }

    pub(crate) fn name() -> Result<String, Error> {
        unsafe {
            Ok(get_sys_value_str(&[libc::CTL_KERN, libc::KERN_OSTYPE])
                .unwrap_or_else(|| "OpenBSD".to_owned()))
        }
    }

    pub(crate) fn os_version() -> Result<String, Error> {
        // Something like "8.0", or "8.0-current"/"8.0-beta" between releases. We want to keep
        // everything until the "-".
        unsafe {
            match get_sys_value_str(&[libc::CTL_KERN, libc::KERN_OSRELEASE])
                .and_then(|s| s.split('-').next().map(|s| s.to_owned()))
            {
                Some(info) => Ok(info),
                None => Err(Error::Other("failed to retrieve OS version".into())),
            }
        }
    }

    pub(crate) fn long_os_version() -> Result<String, Error> {
        unsafe {
            match get_sys_value_str(&[libc::CTL_KERN, libc::KERN_VERSION]) {
                Some(info) => Ok(info),
                None => Err(Error::Other("failed to retrieve long OS version".into())),
            }
        }
    }

    pub(crate) fn host_name() -> Result<String, Error> {
        unsafe {
            match get_sys_value_str(&[libc::CTL_KERN, libc::KERN_HOSTNAME]) {
                Some(info) => Ok(info),
                None => Err(Error::Other("failed to retrieve host name".into())),
            }
        }
    }

    pub(crate) fn kernel_version() -> Result<String, Error> {
        unsafe {
            let mut kern_version: libc::c_int = 0;
            if get_sys_value(&[libc::CTL_KERN, libc::KERN_OSREV], &mut kern_version) {
                Ok(kern_version.to_string())
            } else {
                Err(Error::Other("failed to retrieve kernel version".into()))
            }
        }
    }

    pub(crate) fn distribution_id() -> String {
        std::env::consts::OS.to_owned()
    }

    pub(crate) fn distribution_id_like() -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn kernel_name() -> Option<&'static str> {
        Some("OpenBSD")
    }

    pub(crate) fn cpu_arch() -> Option<String> {
        unsafe { get_sys_value_str(&[libc::CTL_HW, ffi::HW_MACHINE]) }
    }

    pub(crate) fn physical_core_count() -> Result<usize, Error> {
        let mut physical_core_count: libc::c_int = 0;

        unsafe {
            if get_sys_value(&[libc::CTL_HW, libc::HW_NCPU], &mut physical_core_count) {
                Ok(physical_core_count as _)
            } else {
                Err(Error::Other(
                    "failed to retrieve physical core count".into(),
                ))
            }
        }
    }

    pub(crate) fn open_files_limit() -> Result<usize, Error> {
        let mut value: libc::c_int = 0;
        unsafe {
            if get_sys_value(&[libc::CTL_KERN, libc::KERN_MAXFILES], &mut value) {
                Ok(value as _)
            } else {
                Err(Error::Other("failed to retrieve open files limit".into()))
            }
        }
    }
}

impl SystemInner {
    unsafe fn refresh_procs(
        &mut self,
        processes_to_update: ProcessesToUpdate<'_>,
        refresh_kind: ProcessRefreshKind,
    ) -> usize {
        let (op, arg) = match processes_to_update {
            ProcessesToUpdate::Some(&[]) => return 0,
            ProcessesToUpdate::Some(&[pid]) => (libc::KERN_PROC_PID, pid.as_u32() as c_int),
            _ => (libc::KERN_PROC_ALL, 0),
        };

        let Some(kprocs) = (unsafe { get_kinfo_procs(op, arg) }) else {
            sysinfo_debug!("`kern.proc` returned nothing...");
            return 0;
        };

        #[inline(always)]
        fn real_filter(e: &libc::kinfo_proc, filter: &[Pid]) -> bool {
            filter.contains(&Pid(e.p_pid))
        }

        #[inline(always)]
        fn empty_filter(_e: &libc::kinfo_proc, _filter: &[Pid]) -> bool {
            true
        }

        #[allow(clippy::type_complexity)]
        let (filter, filter_callback): (
            &[Pid],
            &(dyn Fn(&libc::kinfo_proc, &[Pid]) -> bool + Sync + Send),
        ) = match processes_to_update {
            ProcessesToUpdate::All => (&[], &empty_filter),
            ProcessesToUpdate::Some(pids) => {
                if pids.is_empty() {
                    return 0;
                }
                (pids, &real_filter)
            }
        };

        let nb_updated = AtomicUsize::new(0);

        let new_processes = {
            #[cfg(feature = "multithread")]
            use rayon::iter::{ParallelIterator, ParallelIterator as IterTrait};
            #[cfg(not(feature = "multithread"))]
            use std::iter::Iterator as IterTrait;

            let system_info = &self.system_info;
            let now = get_now();
            let proc_list = utils::WrapMap(UnsafeCell::new(&mut self.process_list));

            IterTrait::filter_map(crate::utils::into_iter(&kprocs), |kproc| {
                if !filter_callback(kproc, filter) {
                    return None;
                }
                let ret = unsafe {
                    super::process::get_process_data(
                        kproc,
                        &proc_list,
                        now,
                        refresh_kind,
                        system_info,
                    )
                }
                .ok()?;
                nb_updated.fetch_add(1, Ordering::Relaxed);
                ret
            })
            .collect::<Vec<_>>()
        };

        for process in new_processes {
            self.process_list.insert(process.inner.pid, process);
        }
        nb_updated.into_inner()
    }
}

/// `kern.proc.<op>.<arg>.<elem_size>.<elem_count>` (KERN_PROC), the way `kvm_getprocs(3)` reads
/// it: ask for the size, then read, and start over if processes appeared in between.
unsafe fn get_kinfo_procs(op: c_int, arg: c_int) -> Option<Vec<libc::kinfo_proc>> {
    const ELEM_SIZE: usize = std::mem::size_of::<libc::kinfo_proc>();
    let mut mib = [
        libc::CTL_KERN,
        libc::KERN_PROC,
        op,
        arg,
        ELEM_SIZE as c_int,
        0,
    ];
    loop {
        let mut len = 0;
        unsafe {
            if !get_sysctl_raw(&mib, std::ptr::null_mut(), &mut len) {
                return None;
            }
        }
        // The kernel already adds room for a few more processes to the size it returns.
        let count = len / ELEM_SIZE;
        if count == 0 {
            return None;
        }
        let mut len = count * ELEM_SIZE;
        mib[5] = count as c_int;
        let mut kprocs: Vec<libc::kinfo_proc> = Vec::with_capacity(count);
        unsafe {
            if !get_sysctl_raw(&mib, kprocs.as_mut_ptr() as *mut _, &mut len) {
                if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOMEM) {
                    continue;
                }
                return None;
            }
            kprocs.set_len(len / ELEM_SIZE);
        }
        if kprocs.is_empty() {
            return None;
        }
        return Some(kprocs);
    }
}

/// This struct is used to get system information more easily.
#[derive(Debug)]
pub(crate) struct SystemInfo {
    pub(crate) page_size: u64,
    /// From OpenBSD manual: "The kernel fixed-point scale factor". It's used when computing
    /// processes' CPU usage.
    pub(crate) fscale: f32,
    /// OpenBSD does not expose the block size per process, only the total
    /// blocks in and out. We use the User-preferred display block size
    /// `getbsize(3)` to convert `struct rusage` block-op counts to bytes
    /// for per-process disk-usage reporting.
    pub(crate) block_size: u64,
}

impl SystemInfo {
    fn new() -> Self {
        let mut si = SystemInfo {
            page_size: 0,
            fscale: 0.,
            block_size: 512,
        };
        unsafe {
            let mut fscale: c_int = 0;
            if !get_sys_value(&[libc::CTL_KERN, libc::KERN_FSCALE], &mut fscale) || fscale <= 0 {
                sysinfo_debug!("failed to get fscale, cannot retrieve CPU usage information");
            } else {
                si.fscale = fscale as f32;
            }

            let page_size = libc::sysconf(libc::_SC_PAGESIZE);
            if page_size < 0 {
                sysinfo_debug!("failed to get page size, cannot retrieve memory information");
            } else {
                si.page_size = page_size as _;
            }

            let mut header_len: c_int = 0;
            let mut block_size: libc::c_long = 0;
            // `getbsize` isn't thread-safe because it returns a `static char*`. However
            // we don't read from this `char*` so it's all fine. OpenBSD's writes both
            // arguments unconditionally: neither may be null.
            ffi::getbsize(&mut header_len, &mut block_size);
            if block_size > 0 {
                si.block_size = block_size as u64;
            }
        }
        si
    }
}

fn get_now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|n| n.as_secs())
        .unwrap_or(0)
}
