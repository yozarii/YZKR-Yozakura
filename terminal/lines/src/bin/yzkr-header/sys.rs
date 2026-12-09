//! What macOS says about itself, read directly: no programs are started here.
#![allow(deprecated)] // libc points to the mach2 crate for the mach calls.

use std::collections::HashMap;
use std::ffi::CStr;
use std::fs;
use std::mem;
use std::path::Path;
use std::sync::OnceLock;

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

/// Immediate child counts of a directory (non-recursive, skipping `.git`).
#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub struct DirCounts {
    pub files: usize,
    pub dirs: usize,
}

/// Counts immediate files and subdirectories in `path`, skipping `.git`.
/// Uses `DirEntry::file_type()` so macOS `readdir` avoids per-entry `stat` calls.
pub fn dir_counts(path: &Path) -> Option<DirCounts> {
    let entries = fs::read_dir(path).ok()?;
    let mut counts = DirCounts::default();
    for entry in entries.flatten() {
        if entry.file_name() == ".git" {
            continue;
        }
        if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            counts.dirs += 1;
        } else {
            counts.files += 1;
        }
    }
    Some(counts)
}

/// Counts visible (non-dotfile) immediate entries in `path`.
pub fn visible_count(path: &Path) -> Option<usize> {
    use std::os::unix::ffi::OsStrExt;
    let entries = fs::read_dir(path).ok()?;
    let count = entries
        .flatten()
        .filter(|entry| entry.file_name().as_bytes().first() != Some(&b'.'))
        .count();
    Some(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_this_mac() {
        let host = host();
        let ps = page_size();
        assert!(memory_used(host, ps) > 0 && memory_used(host, ps) < memory_total());
        assert!(boot_time() > 0);
        assert!(!macos_version().is_empty());
        assert!(pids().contains(&(std::process::id() as i32)));
        assert!(disk_free(c"/") > 0);
    }

    #[test]
    fn counters_may_wrap() {
        let before = HashMap::from([("en0".into(), (u32::MAX - 1, 5))]);
        let after = HashMap::from([("en0".into(), (3, 10)), ("en1".into(), (900, 900))]);
        assert_eq!(traffic(&before, &after), (5, 5));
    }

    #[test]
    fn dir_and_visible_counts() {
        let dir = std::env::temp_dir().join(format!("yzkr-sys-dir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(".git")).unwrap();
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::create_dir_all(dir.join(".hidden_dir")).unwrap();
        fs::write(dir.join("README.md"), "").unwrap();
        fs::write(dir.join(".DS_Store"), "").unwrap();

        assert_eq!(
            dir_counts(&dir),
            Some(DirCounts { files: 2, dirs: 2 }) // skips .git, counts src/.hidden_dir and README/.DS_Store
        );
        assert_eq!(visible_count(&dir), Some(2)); // src + README.md only
        assert_eq!(dir_counts(&dir.join("missing")), None);
        assert_eq!(visible_count(&dir.join("missing")), None);

        fs::remove_dir_all(&dir).unwrap();
    }
}
