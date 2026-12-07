//! What macOS says about itself, read directly: no programs are started here.
#![allow(deprecated)] // libc points to the mach2 crate for the mach calls.

use std::collections::HashMap;
use std::ffi::CStr;
use std::mem;
use std::sync::OnceLock;

/// Busy and total ticks of one core since boot.
#[derive(Clone, Copy)]
pub struct Ticks {
    busy: u32,
    total: u32,
}

/// The share of time each core was busy between two readings, 0 to 1.
pub fn load(before: &[Ticks], after: &[Ticks]) -> Vec<f64> {
    before
        .iter()
        .zip(after)
        .map(|(a, b)| {
            let total = b.total.wrapping_sub(a.total);
            if total == 0 {
                0.0
            } else {
                f64::from(b.busy.wrapping_sub(a.busy)) / f64::from(total)
            }
        })
        .collect()
}

pub fn cores(host: libc::host_t) -> Vec<Ticks> {
    let mut count: libc::natural_t = 0;
    let mut info: libc::processor_info_array_t = std::ptr::null_mut();
    let mut len: libc::mach_msg_type_number_t = 0;
    // SAFETY: the kernel allocates `info` with `len` integers, four per core; it is freed below.
    unsafe {
        if libc::host_processor_info(
            host,
            libc::PROCESSOR_CPU_LOAD_INFO,
            &mut count,
            &mut info,
            &mut len,
        ) != 0
        {
            return Vec::new();
        }
        let ticks = std::slice::from_raw_parts(info.cast::<u32>(), len as usize)
            .as_chunks::<{ libc::CPU_STATE_MAX as usize }>()
            .0
            .iter()
            .map(|c| {
                let idle = c[libc::CPU_STATE_IDLE as usize];
                let total = c.iter().fold(0u32, |sum, n| sum.wrapping_add(*n));
                Ticks {
                    busy: total.wrapping_sub(idle),
                    total,
                }
            })
            .collect();
        libc::vm_deallocate(
            libc::mach_task_self(),
            info as libc::vm_address_t,
            len as usize * mem::size_of::<i32>(),
        );
        ticks
    }
}

pub fn host() -> libc::host_t {
    // SAFETY: no arguments. The port is asked for once and kept.
    unsafe { libc::mach_host_self() }
}

fn sysctl<T: Copy>(name: &CStr) -> Option<T> {
    let mut value = mem::MaybeUninit::<T>::zeroed();
    let mut size = mem::size_of::<T>();
    // SAFETY: `value` has room for `size` bytes; the kernel writes no more.
    unsafe {
        let ok = libc::sysctlbyname(
            name.as_ptr(),
            value.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        ) == 0;
        ok.then(|| value.assume_init())
    }
}

pub fn macos_version() -> String {
    sysctl::<[u8; 32]>(c"kern.osproductversion")
        .and_then(|b| {
            CStr::from_bytes_until_nul(&b)
                .ok()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .unwrap_or_default()
}

pub fn memory_total() -> u64 {
    static TOTAL: OnceLock<u64> = OnceLock::new();
    *TOTAL.get_or_init(|| sysctl::<u64>(c"hw.memsize").unwrap_or(0))
}

pub fn page_size() -> u64 {
    static PAGE_SIZE: OnceLock<u64> = OnceLock::new();
    *PAGE_SIZE.get_or_init(|| {
        // SAFETY: constant system query.
        let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        size.max(0) as u64
    })
}

pub fn timebase_scale() -> f64 {
    static SCALE: OnceLock<f64> = OnceLock::new();
    *SCALE.get_or_init(|| {
        let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: fills the two integers.
        unsafe { libc::mach_timebase_info(&mut base) };
        f64::from(base.numer) / f64::from(base.denom.max(1))
    })
}

/// Seconds since 1970 at which the Mac started.
pub fn boot_time() -> i64 {
    sysctl::<libc::timeval>(c"kern.boottime").map_or(0, |t| t.tv_sec)
}

/// Memory in use as Activity Monitor counts it: app, wired and compressed.
pub fn memory_used(host: libc::host_t, page_size: u64) -> u64 {
    // SAFETY: the structure is plain integers and `count` is its size in them.
    unsafe {
        let mut vm: libc::vm_statistics64 = mem::zeroed();
        let mut count = (mem::size_of::<libc::vm_statistics64>() / mem::size_of::<i32>()) as u32;
        if libc::host_statistics64(host, libc::HOST_VM_INFO64, (&raw mut vm).cast(), &mut count)
            != 0
        {
            return 0;
        }
        let pages = u64::from(vm.internal_page_count.saturating_sub(vm.purgeable_count))
            + u64::from(vm.wire_count)
            + u64::from(vm.compressor_page_count);
        pages * page_size
    }
}

/// Received and sent byte counters of each Ethernet or Wi-Fi interface. VPN
/// tunnels are left out, as their traffic also passes through one of these.
pub fn network() -> HashMap<String, (u32, u32)> {
    let mut found = HashMap::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: the list is walked as documented and freed once.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return found;
        }
        let mut next = list;
        while let Some(entry) = next.as_ref() {
            next = entry.ifa_next;
            if entry.ifa_addr.is_null()
                || entry.ifa_data.is_null()
                || i32::from((*entry.ifa_addr).sa_family) != libc::AF_LINK
            {
                continue;
            }
            let name = CStr::from_ptr(entry.ifa_name).to_string_lossy();
            if name.starts_with("en") {
                let data = &*entry.ifa_data.cast::<libc::if_data>();
                found.insert(name.into_owned(), (data.ifi_ibytes, data.ifi_obytes));
            }
        }
        libc::freeifaddrs(list);
    }
    found
}

/// Bytes received and sent between two readings.
pub fn traffic(
    before: &HashMap<String, (u32, u32)>,
    after: &HashMap<String, (u32, u32)>,
) -> (u64, u64) {
    after
        .iter()
        .fold((0, 0), |sum, (name, now)| match before.get(name) {
            Some(was) => (
                sum.0 + u64::from(now.0.wrapping_sub(was.0)),
                sum.1 + u64::from(now.1.wrapping_sub(was.1)),
            ),
            None => sum,
        })
}

/// Fills `buf` with all current PIDs, reusing its allocation across ticks.
pub fn fill_pids(buf: &mut Vec<i32>) {
    const MAX_PIDS: usize = 16384;
    buf.resize(MAX_PIDS, 0);
    // SAFETY: the size passed is the size of the buffer in bytes.
    let count = unsafe {
        libc::proc_listallpids(
            buf.as_mut_ptr().cast(),
            (buf.len() * mem::size_of::<i32>()) as i32,
        )
    };
    buf.truncate(count.max(0) as usize);
}

#[cfg(test)]
pub fn pids() -> Vec<i32> {
    let mut buf = Vec::new();
    fill_pids(&mut buf);
    buf
}

/// Processor time each process of yours has used so far, in nanoseconds.
pub fn process_times(pids: &[i32], scale: f64) -> HashMap<i32, u64> {
    pids.iter()
        .filter_map(|&pid| {
            // SAFETY: V2 asks for exactly this structure. Others' processes fail.
            unsafe {
                let mut usage: libc::rusage_info_v2 = mem::zeroed();
                let ok =
                    libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V2, (&raw mut usage).cast()) == 0;
                ok.then(|| {
                    let units = usage.ri_user_time + usage.ri_system_time;
                    (pid, (units as f64 * scale) as u64)
                })
            }
        })
        .collect()
}

pub fn process_name(pid: i32) -> String {
    let mut name = [0u8; 128];
    // SAFETY: the length passed is the length of the buffer.
    let len = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), name.len() as u32) };
    String::from_utf8_lossy(&name[..len.max(0) as usize]).into_owned()
}

/// The processes that used the most processor time, as (name, share of one core).
pub fn busiest(
    before: &HashMap<i32, u64>,
    after: &HashMap<i32, u64>,
    seconds: f64,
    count: usize,
) -> Vec<(String, f64)> {
    let mut used: Vec<(i32, u64)> = after
        .iter()
        .filter_map(|(pid, now)| Some((*pid, now.checked_sub(*before.get(pid)?)?)))
        .filter(|(_, nanos)| *nanos > 0)
        .collect();
    used.sort_by_key(|(_, nanos)| std::cmp::Reverse(*nanos));
    used.into_iter()
        .filter_map(|(pid, nanos)| {
            let name = process_name(pid);
            (!name.is_empty()).then_some((name, nanos as f64 / (seconds * 1e9)))
        })
        .take(count)
        .collect()
}

/// Free bytes on the disk that holds `path`.
pub fn disk_free(path: &CStr) -> u64 {
    // SAFETY: `path` is a C string and the structure is filled on success.
    unsafe {
        let mut fs: libc::statvfs = mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut fs) != 0 {
            return 0;
        }
        u64::from(fs.f_bavail) * fs.f_frsize as u64
    }
}

pub fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process is there.
    pid > 0 && unsafe { libc::kill(pid, 0) } == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_mac() {
        let host = host();
        let ps = page_size();
        assert!(!cores(host).is_empty());
        assert!(memory_used(host, ps) > 0 && memory_used(host, ps) < memory_total());
        assert!(boot_time() > 0);
        assert!(!macos_version().is_empty());
        assert!(pids().contains(&(std::process::id() as i32)));
        assert!(disk_free(c"/") > 0);
    }

    #[test]
    fn process_time_is_in_nanoseconds() {
        let me = [std::process::id() as i32];
        let scale = timebase_scale();
        let (before, start) = (process_times(&me, scale), std::time::Instant::now());
        while start.elapsed().as_millis() < 200 {
            std::hint::spin_loop();
        }
        let top = busiest(
            &before,
            &process_times(&me, scale),
            start.elapsed().as_secs_f64(),
            1,
        );
        assert!(top[0].1 > 0.5 && top[0].1 < 8.0, "{}", top[0].1);
    }

    #[test]
    fn busiest_skips_exited_unnamed_pids() {
        let before = HashMap::from([(999_999, 100)]);
        let after = HashMap::from([(999_999, 1_000_000_100)]);
        assert!(busiest(&before, &after, 1.0, 3).is_empty());
    }

    #[test]
    fn counters_may_wrap() {
        let before = HashMap::from([("en0".into(), (u32::MAX - 1, 5))]);
        let after = HashMap::from([("en0".into(), (3, 10)), ("en1".into(), (900, 900))]);
        assert_eq!(traffic(&before, &after), (5, 5));
    }
}
