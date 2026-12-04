// Take a look at the license at the top of the repository in the LICENSE file.

use crate::sys::utils::{get_sys_value, get_sys_value_str};
use crate::{Cpu, CpuRefreshKind};

use super::ffi;

pub(crate) struct CpusWrapper {
    pub(crate) global_cpu_usage: f32,
    pub(crate) cpus: Vec<Cpu>,
    got_cpu_frequency: bool,
    // For the global CPU usage.
    global_cp_times: VecSwitcher,
    // For each CPU usage.
    cp_times: Vec<VecSwitcher>,
    // The kernel's number (`kern.cpustats.<n>`) of each CPU in `cpus`.
    cpu_ids: Vec<libc::c_int>,
}

impl CpusWrapper {
    pub(crate) fn new() -> Self {
        let cpu_ids = unsafe { online_cpu_ids() };
        Self {
            global_cpu_usage: 0.,
            cpus: Vec::with_capacity(cpu_ids.len()),
            got_cpu_frequency: false,
            global_cp_times: VecSwitcher::new(vec![0; ffi::CPUSTATES]),
            cp_times: std::iter::repeat_with(|| VecSwitcher::new(vec![0; ffi::CPUSTATES]))
                .take(cpu_ids.len())
                .collect(),
            cpu_ids,
        }
    }

    pub(crate) fn refresh(&mut self, refresh_kind: CpuRefreshKind) {
        if self.cpus.is_empty() {
            let vendor_id = get_vendor_id().unwrap_or_else(|| "<unknown>".to_owned());
            // `hw.model` is the CPU's model name, like "Intel(R) Xeon(R) CPU E5-2690 0 @ 2.90GHz".
            let brand = unsafe {
                get_sys_value_str(&[libc::CTL_HW, ffi::HW_MODEL])
                    .unwrap_or_else(|| "<unknown>".to_owned())
            };

            for id in &self.cpu_ids {
                self.cpus.push(Cpu {
                    inner: CpuInner::new(format!("cpu {id}"), vendor_id.clone(), brand.clone(), 0),
                });
            }
            if refresh_kind.frequency() {
                get_cpu_frequencies(&mut self.cpus);
                self.got_cpu_frequency = true;
            }
        } else if refresh_kind.frequency() && !self.got_cpu_frequency {
            get_cpu_frequencies(&mut self.cpus);
            self.got_cpu_frequency = true;
        }
        if refresh_kind.usage() {
            self.get_cpu_usage();
        }
    }

    fn get_cpu_usage(&mut self) {
        // The global usage is computed from the sum of all CPUs' counters.
        let global_cp_times = self.global_cp_times.get_mut();
        global_cp_times.fill(0);
        for ((cpu, cp_times), id) in self
            .cpus
            .iter_mut()
            .zip(self.cp_times.iter_mut())
            .zip(self.cpu_ids.iter())
        {
            let Some(stats) = (unsafe { get_cpu_stats(*id) }) else {
                sysinfo_debug!(
                    "wrong CPU time computation, skipping it. Likely invalid CPU usage result"
                );
                continue;
            };
            cp_times.get_mut().copy_from_slice(&stats.cs_time);

            cpu.inner.cpu_usage = cp_times.compute_cpu_usage();

            for (global, new) in global_cp_times.iter_mut().zip(cp_times.get_new()) {
                *global += new;
            }
        }
        self.global_cpu_usage = self.global_cp_times.compute_cpu_usage();
    }
}

/// `kern.cpustats.<id>`: the CPU's time counters and whether it is online.
unsafe fn get_cpu_stats(id: libc::c_int) -> Option<ffi::cpustats> {
    let mut stats = ffi::cpustats {
        cs_time: [0; ffi::CPUSTATES],
        cs_flags: 0,
    };
    unsafe {
        if get_sys_value(&[libc::CTL_KERN, libc::KERN_CPUSTATS, id], &mut stats) {
            Some(stats)
        } else {
            None
        }
    }
}

/// The kernel numbers of the CPUs in use, as `top(1)` finds them: every CPU in `hw.ncpu` whose
/// `kern.cpustats` is flagged online. CPUs left out by `hw.smt=0` are not online.
unsafe fn online_cpu_ids() -> Vec<libc::c_int> {
    let mut nb_cpus: libc::c_int = 0;
    unsafe {
        if !get_sys_value(&[libc::CTL_HW, libc::HW_NCPU], &mut nb_cpus) || nb_cpus < 1 {
            sysinfo_debug!("failed to get `hw.ncpu`");
            return Vec::new();
        }
        (0..nb_cpus)
            .filter(|id| {
                get_cpu_stats(*id).is_some_and(|stats| stats.cs_flags & ffi::CPUSTATS_ONLINE != 0)
            })
            .collect()
    }
}

/// `machdep.cpuvendor`, the cpuid vendor string such as "GenuineIntel". Only x86 has it.
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
fn get_vendor_id() -> Option<String> {
    unsafe { get_sys_value_str(&[libc::CTL_MACHDEP, ffi::CPU_CPUVENDOR]) }
}

#[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
fn get_vendor_id() -> Option<String> {
    None
}

pub(crate) struct CpuInner {
    pub(crate) cpu_usage: f32,
    name: String,
    pub(crate) vendor_id: String,
    pub(crate) brand: String,
    pub(crate) frequency: u64,
}

impl CpuInner {
    pub(crate) fn new(name: String, vendor_id: String, brand: String, frequency: u64) -> Self {
        Self {
            cpu_usage: 0.,
            name,
            vendor_id,
            frequency,
            brand,
        }
    }

    pub(crate) fn cpu_usage(&self) -> f32 {
        self.cpu_usage
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn frequency(&self) -> u64 {
        self.frequency
    }

    pub(crate) fn vendor_id(&self) -> &str {
        &self.vendor_id
    }

    pub(crate) fn brand(&self) -> &str {
        &self.brand
    }
}

/// `hw.cpuspeed`, in MHz. OpenBSD gives one speed for all CPUs; it fails when the kernel has no
/// way to read it, as in most virtual machines.
fn get_cpu_frequencies(cpus: &mut [Cpu]) {
    let mut freq: libc::c_int = 0;
    unsafe {
        if !get_sys_value(&[libc::CTL_HW, ffi::HW_CPUSPEED], &mut freq) || freq < 0 {
            sysinfo_debug!("failed to retrieve CPUs frequency");
            return;
        }
    }
    for cpu in cpus {
        cpu.inner.frequency = freq as u64;
    }
}

/// This struct is used to switch between the "old" and "new" every time you use "get_mut".
#[derive(Debug)]
pub(crate) struct VecSwitcher {
    v1: Vec<u64>,
    v2: Vec<u64>,
    total: u64,
    first: bool,
}

impl VecSwitcher {
    fn new(v1: Vec<u64>) -> Self {
        let v2 = v1.clone();

        Self {
            v1,
            v2,
            total: 0,
            first: true,
        }
    }

    fn get_mut(&mut self) -> &mut [u64] {
        self.first = !self.first;
        if self.first {
            // It means that `v2` will be the "new".
            &mut self.v2
        } else {
            // It means that `v1` will be the "new".
            &mut self.v1
        }
    }

    fn get_old(&self) -> &[u64] {
        if self.first { &self.v1 } else { &self.v2 }
    }

    fn get_new(&self) -> &[u64] {
        if self.first { &self.v2 } else { &self.v1 }
    }

    /// Share of the time since the last call spent outside of `CP_IDLE`.
    fn compute_cpu_usage(&mut self) -> f32 {
        let new_cp_times = self.get_new();
        let old_cp_times = self.get_old();
        let new_total: u64 = new_cp_times.iter().sum();
        let mut total_time = new_total.saturating_sub(self.total);
        if total_time < 1 {
            total_time = 1;
        }
        let total = total_time as f32;

        let busy: u64 = [
            ffi::CP_USER,
            ffi::CP_NICE,
            ffi::CP_SYS,
            ffi::CP_SPIN,
            ffi::CP_INTR,
        ]
        .iter()
        .map(|&state| new_cp_times[state].saturating_sub(old_cp_times[state]))
        .sum();

        self.total = new_total;

        busy as f32 / total * 100.
    }
}
