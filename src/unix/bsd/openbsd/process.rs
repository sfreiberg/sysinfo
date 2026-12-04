// Take a look at the license at the top of the repository in the LICENSE file.

use crate::{DiskUsage, Gid, Pid, Process, ProcessRefreshKind, ProcessStatus, Signal, Uid};

use super::ffi;
use super::utils::{WrapMap, c_buf_to_os_str, from_cstr_array, get_sysctl_raw};

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

pub(crate) struct ProcessInner {
    pub(crate) name: OsString,
    pub(crate) cmd: Vec<OsString>,
    pub(crate) exe: Option<PathBuf>,
    pub(crate) pid: Pid,
    pub(crate) parent: Option<Pid>,
    pub(crate) environ: Vec<OsString>,
    pub(crate) cwd: Option<PathBuf>,
    pub(crate) root: Option<PathBuf>,
    pub(crate) memory: u64,
    pub(crate) virtual_memory: u64,
    pub(crate) updated: bool,
    pub(crate) cpu_usage: f32,
    pub(crate) start_time: u64,
    pub(crate) run_time: u64,
    pub(crate) status: ProcessStatus,
    pub(crate) user_id: Uid,
    pub(crate) effective_user_id: Uid,
    pub(crate) group_id: Gid,
    pub(crate) effective_group_id: Gid,
    pub(crate) read_bytes: u64,
    pub(crate) old_read_bytes: u64,
    pub(crate) written_bytes: u64,
    pub(crate) old_written_bytes: u64,
    pub(crate) accumulated_cpu_time: u64,
    pub(crate) exists: bool,
}

impl ProcessInner {
    pub(crate) fn kill_with(&self, signal: Signal) -> Option<bool> {
        let c_signal = crate::sys::convert_signal(signal)?;
        unsafe { Some(libc::kill(self.pid.0, c_signal) == 0) }
    }

    pub(crate) fn name(&self) -> &OsStr {
        &self.name
    }

    pub(crate) fn cmd(&self) -> &[OsString] {
        &self.cmd
    }

    pub(crate) fn exe(&self) -> Option<&Path> {
        self.exe.as_deref()
    }

    pub(crate) fn pid(&self) -> Pid {
        self.pid
    }

    pub(crate) fn cgroup_limits(&self) -> Option<crate::CGroupLimits> {
        None
    }

    pub(crate) fn environ(&self) -> &[OsString] {
        &self.environ
    }

    pub(crate) fn cwd(&self) -> Option<&Path> {
        self.cwd.as_deref()
    }

    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub(crate) fn memory(&self) -> u64 {
        self.memory
    }

    pub(crate) fn virtual_memory(&self) -> u64 {
        self.virtual_memory
    }

    pub(crate) fn parent(&self) -> Option<Pid> {
        self.parent
    }

    pub(crate) fn status(&self) -> ProcessStatus {
        self.status
    }

    pub(crate) fn start_time(&self) -> u64 {
        self.start_time
    }

    pub(crate) fn run_time(&self) -> u64 {
        self.run_time
    }

    pub(crate) fn cpu_usage(&self) -> f32 {
        self.cpu_usage
    }

    pub(crate) fn accumulated_cpu_time(&self) -> u64 {
        self.accumulated_cpu_time
    }

    pub(crate) fn user_id(&self) -> Option<&Uid> {
        Some(&self.user_id)
    }

    pub(crate) fn effective_user_id(&self) -> Option<&Uid> {
        Some(&self.effective_user_id)
    }

    pub(crate) fn group_id(&self) -> Option<Gid> {
        Some(self.group_id)
    }

    pub(crate) fn effective_group_id(&self) -> Option<Gid> {
        Some(self.effective_group_id)
    }

    pub(crate) fn wait(&self) -> Option<ExitStatus> {
        crate::unix::utils::wait_process(self.pid)
    }

    pub(crate) fn session_id(&self) -> Option<Pid> {
        unsafe {
            let session_id = libc::getsid(self.pid.0);
            if session_id < 0 {
                None
            } else {
                Some(Pid(session_id))
            }
        }
    }

    pub(crate) fn switch_updated(&mut self) -> bool {
        std::mem::replace(&mut self.updated, false)
    }

    pub(crate) fn set_nonexistent(&mut self) {
        self.exists = false;
    }

    pub(crate) fn exists(&self) -> bool {
        self.exists
    }

    #[cfg(feature = "gpu")]
    pub(crate) fn gpu_usage(&self) -> Option<f32> {
        None
    }

    #[cfg(feature = "gpu")]
    pub fn gpu_memory(&self) -> Option<u64> {
        None
    }

    pub(crate) fn disk_usage(&self) -> DiskUsage {
        DiskUsage {
            written_bytes: self.written_bytes.saturating_sub(self.old_written_bytes),
            total_written_bytes: self.written_bytes,
            read_bytes: self.read_bytes.saturating_sub(self.old_read_bytes),
            total_read_bytes: self.read_bytes,
        }
    }

    /// Counts the process' file descriptors in `kern.file` (KERN_FILE_BYPID), as `fstat(1)` lists
    /// them. The entries for the text, working and root directory and trace vnodes have a negative
    /// `fd_fd` and are left out.
    pub(crate) fn open_files(&self) -> Option<usize> {
        const ELEM_SIZE: usize = std::mem::size_of::<libc::kinfo_file>();
        let mut mib = [
            libc::CTL_KERN,
            libc::KERN_FILE,
            libc::KERN_FILE_BYPID,
            self.pid.0,
            ELEM_SIZE as libc::c_int,
            0,
        ];
        unsafe {
            loop {
                let mut len = 0;
                if !get_sysctl_raw(&mib, std::ptr::null_mut(), &mut len) {
                    sysinfo_debug!("Failed to query `open_files` info");
                    return None;
                }
                // The kernel already adds room for a few more files to the size it returns.
                let count = len / ELEM_SIZE;
                let mut len = count * ELEM_SIZE;
                mib[5] = count as libc::c_int;
                let mut files: Vec<libc::kinfo_file> = Vec::with_capacity(count);
                if !get_sysctl_raw(&mib, files.as_mut_ptr() as *mut _, &mut len) {
                    if last_errno() == libc::ENOMEM {
                        // More files were opened in between, try again.
                        continue;
                    }
                    sysinfo_debug!("Couldn't retrieve `open_files` data");
                    return None;
                }
                files.set_len(len / ELEM_SIZE);
                return Some(files.iter().filter(|file| file.fd_fd >= 0).count());
            }
        }
    }

    /// OpenBSD does not give the limits of another process.
    pub(crate) fn open_files_limit(&self) -> Option<usize> {
        None
    }
}

#[inline]
fn get_accumulated_cpu_time(kproc: &libc::kinfo_proc) -> u64 {
    // `p_rtime_*` is timeval-style seconds and microseconds; this returns milliseconds.
    kproc.p_rtime_sec as u64 * 1_000 + kproc.p_rtime_usec as u64 / 1_000
}

fn get_status(kproc: &libc::kinfo_proc) -> ProcessStatus {
    // For a process, `p_stat` is the "best" state of its threads, see `fill_kproc` in
    // sys/kern/kern_sysctl.c.
    match kproc.p_stat {
        ffi::SIDL => ProcessStatus::Idle,
        ffi::SRUN | ffi::SONPROC => ProcessStatus::Run,
        ffi::SSLEEP => ProcessStatus::Sleep,
        ffi::SSTOP => ProcessStatus::Stop,
        // The kernel says SDEAD for any exiting process; zombies are the ones waiting to be
        // reaped.
        ffi::SDEAD if kproc.p_psflags & ffi::PS_ZOMBIE != 0 => ProcessStatus::Zombie,
        ffi::SDEAD => ProcessStatus::Dead,
        stat => ProcessStatus::Unknown(stat as _),
    }
}

fn update_proc_info(
    kproc: &libc::kinfo_proc,
    system_info: &super::system::SystemInfo,
    now: u64,
    refresh_kind: ProcessRefreshKind,
    proc_: &mut ProcessInner,
) {
    proc_.run_time = now.saturating_sub(proc_.start_time);

    if refresh_kind.cwd().needs_update(|| proc_.cwd.is_none()) {
        proc_.cwd = unsafe { get_cwd(proc_.pid) };
    }

    // OpenBSD gives no reliable path to a process' executable, so `exe` stays `None`. It
    // doesn't give a process' root directory either, so `root` stays `None` as well.

    if refresh_kind.disk_usage() {
        proc_.old_read_bytes = proc_.read_bytes;
        proc_.read_bytes = kproc.p_uru_inblock.saturating_mul(system_info.block_size);
        proc_.old_written_bytes = proc_.written_bytes;
        proc_.written_bytes = kproc.p_uru_oublock.saturating_mul(system_info.block_size);
    }

    if refresh_kind.cpu() {
        proc_.accumulated_cpu_time = get_accumulated_cpu_time(kproc);
    }

    let cmd_needs_update = refresh_kind.cmd().needs_update(|| proc_.cmd.is_empty());
    if proc_.name.is_empty() || cmd_needs_update {
        // The name is `p_comm`, the command `ps` and `top` show. Daemons often rewrite their
        // `argv[0]` (`setproctitle(3)`, "sshd: [listener] ..."), so it can't be taken from the
        // command line, except to complete a `p_comm` cut short at `KI_MAXCOMLEN - 1` bytes.
        let comm = c_buf_to_os_str(&kproc.p_comm);
        let comm_is_cut = comm.len() + 1 >= kproc.p_comm.len();
        let cmd = if cmd_needs_update || (proc_.name.is_empty() && comm_is_cut) {
            unsafe { get_proc_args(proc_.pid, libc::KERN_PROC_ARGV) }
        } else {
            Vec::new()
        };

        if proc_.name.is_empty() {
            proc_.name = cmd
                .first()
                .and_then(|arg0| Path::new(arg0).file_name())
                .filter(|name| comm_is_cut && name.as_bytes().starts_with(comm.as_bytes()))
                .unwrap_or(comm)
                .to_owned();
        }
        if cmd_needs_update && !cmd.is_empty() {
            proc_.cmd = cmd;
        }
    }

    if refresh_kind
        .environ()
        .needs_update(|| proc_.environ.is_empty())
    {
        proc_.environ = unsafe { get_proc_args(proc_.pid, libc::KERN_PROC_ENV) };
    }

    // We now get the values needed for both new and existing process.
    if refresh_kind.cpu() {
        // `p_pctcpu` is the decaying CPU usage summed over the process' threads, the value
        // `ps -o %cpu` shows.
        proc_.cpu_usage = (100 * kproc.p_pctcpu as u64) as f32 / system_info.fscale;
    }

    // Processes can be reparented apparently?
    proc_.parent = if kproc.p_ppid != 0 {
        Some(Pid(kproc.p_ppid))
    } else {
        None
    };

    proc_.status = get_status(kproc);

    if refresh_kind.memory() {
        // The virtual size `ps -o vsz` and `top` show: text, data and stack.
        let vm_pages = kproc.p_vm_tsize as u64 + kproc.p_vm_dsize as u64 + kproc.p_vm_ssize as u64;
        proc_.virtual_memory = vm_pages.saturating_mul(system_info.page_size);
        proc_.memory = (kproc.p_vm_rssize as u64).saturating_mul(system_info.page_size);
    }

    proc_.updated = true;
}

pub(crate) unsafe fn get_process_data(
    kproc: &libc::kinfo_proc,
    wrap: &WrapMap,
    now: u64,
    refresh_kind: ProcessRefreshKind,
    system_info: &super::system::SystemInfo,
) -> Result<Option<Process>, ()> {
    if kproc.p_psflags & ffi::PS_SYSTEM != 0 {
        // We filter out the kernel threads. `KERN_PROC_ALL` already leaves them out but
        // `KERN_PROC_PID` doesn't.
        return Err(());
    }

    let start_time = kproc.p_ustart_sec;

    if let Some(proc_) = unsafe { (*wrap.0.get()).get_mut(&Pid(kproc.p_pid)) } {
        let proc_ = &mut proc_.inner;
        proc_.updated = true;
        // If the `start_time` we just got is different from the one stored, it means it's not the
        // same process.
        if proc_.start_time == start_time {
            update_proc_info(kproc, system_info, now, refresh_kind, proc_);

            return Ok(None);
        }
    }

    // This is a new process, we need to get more information!

    let mut inner = ProcessInner {
        pid: Pid(kproc.p_pid),
        parent: None,
        user_id: Uid(kproc.p_ruid),
        effective_user_id: Uid(kproc.p_uid),
        group_id: Gid(kproc.p_rgid),
        effective_group_id: Gid(kproc.p_gid),
        start_time,
        run_time: 0,
        cpu_usage: 0.,
        virtual_memory: 0,
        memory: 0,
        cwd: None,
        exe: None,
        name: OsString::new(),
        cmd: Vec::new(),
        root: None,
        environ: Vec::new(),
        status: ProcessStatus::Unknown(0),
        read_bytes: 0,
        old_read_bytes: 0,
        written_bytes: 0,
        old_written_bytes: 0,
        accumulated_cpu_time: 0,
        updated: true,
        exists: true,
    };

    update_proc_info(kproc, system_info, now, refresh_kind, &mut inner);

    Ok(Some(Process { inner }))
}

/// `kern.proc_args.<pid>.<kind>`, where `kind` is `KERN_PROC_ARGV` or `KERN_PROC_ENV`. Fails
/// for kernel and exiting processes, and for another user's environment unless root.
unsafe fn get_proc_args(pid: Pid, kind: libc::c_int) -> Vec<OsString> {
    let mib = [libc::CTL_KERN, libc::KERN_PROC_ARGS, pid.0, kind];
    // Asked for its size, the kernel answers ARG_MAX: the most it could ever return.
    let mut max_len = 0;
    if unsafe { !get_sysctl_raw(&mib, std::ptr::null_mut(), &mut max_len) } {
        return Vec::new();
    }
    // Most command lines are short: start small and grow up to the kernel's maximum, as
    // `kvm_getargv` does. The kernel writes pointers into the buffer, so it is made of pointers
    // to be aligned for them.
    const PTR_SIZE: usize = std::mem::size_of::<*const libc::c_char>();
    let mut len = 4096.min(max_len);
    loop {
        let mut buf: Vec<*const libc::c_char> = vec![std::ptr::null(); len.div_ceil(PTR_SIZE)];
        let mut size = buf.len() * PTR_SIZE;
        unsafe {
            if get_sysctl_raw(&mib, buf.as_mut_ptr() as *mut _, &mut size) {
                if size == 0 {
                    return Vec::new();
                }
                return from_cstr_array(buf.as_ptr());
            }
            if last_errno() != libc::ENOMEM || len >= max_len {
                return Vec::new();
            }
        }
        len = (len * 2).min(max_len);
    }
}

/// `kern.proc_cwd.<pid>`. Fails for kernel and exiting processes, and for another user's process
/// unless root.
unsafe fn get_cwd(pid: Pid) -> Option<PathBuf> {
    let mib = [libc::CTL_KERN, libc::KERN_PROC_CWD, pid.0];
    // The kernel accepts at most `MAXPATHLEN * 4` bytes.
    let mut buf = vec![0u8; libc::MAXPATHLEN as usize * 4];
    let mut len = buf.len();
    unsafe {
        if !get_sysctl_raw(&mib, buf.as_mut_ptr() as *mut _, &mut len) || len == 0 {
            return None;
        }
    }
    // `len` counts the terminating NUL.
    let path = buf[..len].split(|c| *c == 0).next()?;
    if path.is_empty() {
        None
    } else {
        Some(PathBuf::from(OsStr::from_bytes(path)))
    }
}

fn last_errno() -> libc::c_int {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}
