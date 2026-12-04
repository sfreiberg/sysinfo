// Take a look at the license at the top of the repository in the LICENSE file.

// What `libc` doesn't provide for OpenBSD, copied from the OpenBSD headers named above each item.

#![allow(non_camel_case_types, dead_code)]

use libc::{c_char, c_int, c_void, dev_t};

// sys/sys/sysctl.h: CTL_HW identifiers.
pub(crate) const HW_MACHINE: c_int = 1;
pub(crate) const HW_MODEL: c_int = 2;
pub(crate) const HW_DISKSTATS: c_int = 9;
pub(crate) const HW_SENSORS: c_int = 11;
pub(crate) const HW_CPUSPEED: c_int = 12;
pub(crate) const HW_VENDOR: c_int = 14;
pub(crate) const HW_PRODUCT: c_int = 15;
pub(crate) const HW_VERSION: c_int = 16;
pub(crate) const HW_SERIALNO: c_int = 17;
pub(crate) const HW_UUID: c_int = 18;
pub(crate) const HW_PHYSMEM64: c_int = 19;
pub(crate) const HW_NCPUONLINE: c_int = 25;

// sys/arch/{amd64,i386}/include/cpu.h: CTL_MACHDEP identifier for the cpuid vendor string.
#[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
pub(crate) const CPU_CPUVENDOR: c_int = 6;

// sys/sys/disk.h
pub(crate) const DS_DISKNAMELEN: usize = 16;

// sys/sys/disk.h: `hw.diskstats` (HW_DISKSTATS) returns one per drive.
#[repr(C)]
pub(crate) struct diskstats {
    pub(crate) ds_name: [c_char; DS_DISKNAMELEN],
    pub(crate) ds_busy: c_int,
    pub(crate) ds_rxfer: u64,
    pub(crate) ds_wxfer: u64,
    pub(crate) ds_seek: u64,
    pub(crate) ds_rbytes: u64,
    pub(crate) ds_wbytes: u64,
    pub(crate) ds_attachtime: libc::timeval,
    pub(crate) ds_timestamp: libc::timeval,
    pub(crate) ds_time: libc::timeval,
}

// sys/uvm/uvmexp.h: CTL_VM identifier.
pub(crate) const VM_UVMEXP: c_int = 4;

// sys/sys/mount.h: CTL_VFS identifiers.
pub(crate) const VFS_GENERIC: c_int = 0;
pub(crate) const VFS_BCACHESTAT: c_int = 3;

// sys/sys/mount.h: returned by `vfs.generic.bcachestat` (VFS_BCACHESTAT).
#[repr(C)]
pub(crate) struct bcachestats {
    pub(crate) numbufs: i64,
    pub(crate) numbufpages: i64,
    pub(crate) numdirtypages: i64,
    pub(crate) numcleanpages: i64,
    pub(crate) pendingwrites: i64,
    pub(crate) pendingreads: i64,
    pub(crate) numwrites: i64,
    pub(crate) numreads: i64,
    pub(crate) cachehits: i64,
    pub(crate) busymapped: i64,
    pub(crate) delwribufs: i64,
    pub(crate) kvaslots: i64,
    pub(crate) kvaslots_avail: i64,
}

// sys/sys/sched.h
pub(crate) const CP_USER: usize = 0;
pub(crate) const CP_NICE: usize = 1;
pub(crate) const CP_SYS: usize = 2;
pub(crate) const CP_SPIN: usize = 3;
pub(crate) const CP_INTR: usize = 4;
pub(crate) const CP_IDLE: usize = 5;
pub(crate) const CPUSTATES: usize = 6;

pub(crate) const CPUSTATS_ONLINE: u64 = 0x0001;

// sys/sys/sched.h: returned by `kern.cpustats.<cpu>` (KERN_CPUSTATS).
#[repr(C)]
pub(crate) struct cpustats {
    pub(crate) cs_time: [u64; CPUSTATES],
    pub(crate) cs_flags: u64,
}

// sys/sys/proc.h: thread states, found in `kinfo_proc::p_stat`.
pub(crate) const SIDL: i8 = 1;
pub(crate) const SRUN: i8 = 2;
pub(crate) const SSLEEP: i8 = 3;
pub(crate) const SSTOP: i8 = 4;
pub(crate) const SZOMB: i8 = 5;
pub(crate) const SDEAD: i8 = 6;
pub(crate) const SONPROC: i8 = 7;

// sys/sys/proc.h: process flags, found in `kinfo_proc::p_psflags`.
pub(crate) const PS_ZOMBIE: u32 = 0x00040000;
pub(crate) const PS_SYSTEM: u32 = 0x00010000;

// sys/sys/sensors.h: `enum sensor_type`. Temperatures are in micro-kelvins.
pub(crate) const SENSOR_TEMP: c_int = 0;
pub(crate) const SENSOR_MAX_TYPES: usize = 23;

pub(crate) const SENSOR_FINVALID: c_int = 0x0001;
pub(crate) const SENSOR_FUNKNOWN: c_int = 0x0002;

// sys/sys/sensors.h: `hw.sensors.<dev>.<type>.<numt>` (HW_SENSORS) returns one. `type` and
// `status` are C enums.
#[repr(C)]
pub(crate) struct sensor {
    pub(crate) desc: [c_char; 32],
    pub(crate) tv: libc::timeval,
    pub(crate) value: i64,
    pub(crate) type_: c_int,
    pub(crate) status: c_int,
    pub(crate) numt: c_int,
    pub(crate) flags: c_int,
}

// sys/sys/sensors.h: `hw.sensors.<dev>` (HW_SENSORS) returns one.
#[repr(C)]
pub(crate) struct sensordev {
    pub(crate) num: c_int,
    pub(crate) xname: [c_char; 16],
    pub(crate) maxnumt: [c_int; SENSOR_MAX_TYPES],
    pub(crate) sensors_count: c_int,
}

// sys/sys/swap.h
pub(crate) const SWAP_NSWAP: c_int = 3;
pub(crate) const SWAP_STATS: c_int = 4;
pub(crate) const SWF_ENABLE: c_int = 0x00000002;

// sys/sys/swap.h. `se_nblks` and `se_inuse` count DEV_BSIZE (512 bytes) blocks.
#[repr(C)]
pub(crate) struct swapent {
    pub(crate) se_dev: dev_t,
    pub(crate) se_flags: c_int,
    pub(crate) se_nblks: c_int,
    pub(crate) se_inuse: c_int,
    pub(crate) se_priority: c_int,
    pub(crate) se_path: [c_char; libc::PATH_MAX as usize],
}

// sys/sys/param.h
pub(crate) const DEV_BSIZE: u64 = 512;

// sys/uvm/uvmexp.h: returned by `vm.uvmexp` (VM_UVMEXP). Every field is a C `int`.
#[repr(C)]
pub(crate) struct uvmexp {
    // vm_page constants
    pub(crate) pagesize: c_int,
    pub(crate) pagemask: c_int,
    pub(crate) pageshift: c_int,

    // vm_page counters
    pub(crate) npages: c_int,
    pub(crate) free: c_int,
    pub(crate) active: c_int,
    pub(crate) inactive: c_int,
    pub(crate) paging: c_int,
    pub(crate) wired: c_int,

    pub(crate) zeropages: c_int,
    pub(crate) reserve_pagedaemon: c_int,
    pub(crate) reserve_kernel: c_int,
    pub(crate) percpucaches: c_int,
    pub(crate) vnodepages: c_int,
    pub(crate) vtextpages: c_int,

    // pageout params
    pub(crate) freemin: c_int,
    pub(crate) freetarg: c_int,
    pub(crate) inactarg: c_int,
    pub(crate) wiredmax: c_int,
    pub(crate) anonmin: c_int,
    pub(crate) vtextmin: c_int,
    pub(crate) vnodemin: c_int,
    pub(crate) anonminpct: c_int,
    pub(crate) vtextminpct: c_int,
    pub(crate) vnodeminpct: c_int,

    // swap
    pub(crate) nswapdev: c_int,
    pub(crate) swpages: c_int,
    pub(crate) swpginuse: c_int,
    pub(crate) swpgonly: c_int,
    pub(crate) nswget: c_int,
    pub(crate) nanon: c_int,
    pub(crate) unused05: c_int,
    pub(crate) unused06: c_int,

    // stat counters
    pub(crate) faults: c_int,
    pub(crate) traps: c_int,
    pub(crate) intrs: c_int,
    pub(crate) swtch: c_int,
    pub(crate) softs: c_int,
    pub(crate) syscalls: c_int,
    pub(crate) pageins: c_int,
    pub(crate) pcphit: c_int,
    pub(crate) pcpmiss: c_int,
    pub(crate) pgswapin: c_int,
    pub(crate) pgswapout: c_int,
    pub(crate) forks: c_int,
    pub(crate) forks_ppwait: c_int,
    pub(crate) forks_sharevm: c_int,
    pub(crate) pga_zerohit: c_int,
    pub(crate) pga_zeromiss: c_int,
    pub(crate) unused09: c_int,

    // fault subcounters
    pub(crate) fltnoram: c_int,
    pub(crate) fltnoanon: c_int,
    pub(crate) fltnoamap: c_int,
    pub(crate) fltpgwait: c_int,
    pub(crate) fltpgrele: c_int,
    pub(crate) fltrelck: c_int,
    pub(crate) fltnorelck: c_int,
    pub(crate) fltanget: c_int,
    pub(crate) fltanretry: c_int,
    pub(crate) fltamcopy: c_int,
    pub(crate) fltnamap: c_int,
    pub(crate) fltnomap: c_int,
    pub(crate) fltlget: c_int,
    pub(crate) fltget: c_int,
    pub(crate) flt_anon: c_int,
    pub(crate) flt_acow: c_int,
    pub(crate) flt_obj: c_int,
    pub(crate) flt_prcopy: c_int,
    pub(crate) flt_przero: c_int,
    pub(crate) fltup: c_int,
    pub(crate) fltnoup: c_int,

    // daemon counters
    pub(crate) pdwoke: c_int,
    pub(crate) pdrevs: c_int,
    pub(crate) pdswout: c_int,
    pub(crate) pdfreed: c_int,
    pub(crate) pdscans: c_int,
    pub(crate) pdanscan: c_int,
    pub(crate) pdobscan: c_int,
    pub(crate) pdreact: c_int,
    pub(crate) pdbusy: c_int,
    pub(crate) pdpageouts: c_int,
    pub(crate) pdpending: c_int,
    pub(crate) pddeact: c_int,
    pub(crate) swpskip: c_int,

    pub(crate) fpswtch: c_int,
    pub(crate) kmapent: c_int,
}

unsafe extern "C" {
    // unistd.h, swapctl(2)
    pub(crate) fn swapctl(cmd: c_int, arg: *const c_void, misc: c_int) -> c_int;

    // stdlib.h, getbsize(3): the user-preferred display block size (BLOCKSIZE env var, or 512).
    pub(crate) fn getbsize(headerlenp: *mut c_int, blocksizep: *mut libc::c_long) -> *mut c_char;
}
