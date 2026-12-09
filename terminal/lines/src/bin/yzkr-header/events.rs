//! Event-driven macOS `kqueue` loop wiring together:
//! - `EVFILT_PROC` (`NOTE_EXIT`) on the shell PID for instant shutdown
//! - `EVFILT_READ` on stdin (focus/EOF), SIGWINCH pipe, and background-worker wake pipe
//! - `EVFILT_VNODE` on `~/.kaika`, `~/.claude/sessions`, `~/.local/state/miru`, and the shared cache directory
//! - `notify_register_file_descriptor` on `com.apple.system.powersources.source`
//! - `PF_ROUTE` raw routing socket for instant VPN/network route change detection

use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::RawFd;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::Duration;

const TAG_STDIN: usize = 1;
const TAG_RESIZE: usize = 2;
const TAG_WORKER: usize = 3;
const TAG_SHELL_EXIT: usize = 4;
const TAG_POWER: usize = 5;
const TAG_ROUTE: usize = 6;
const TAG_DIR_KAIKA: usize = 7;
const TAG_DIR_CLAUDE: usize = 8;
const TAG_DIR_CACHE: usize = 9;
const TAG_DIR_MIRU: usize = 10;

const DIR_FLAGS: u32 = libc::NOTE_WRITE
    | libc::NOTE_RENAME
    | libc::NOTE_EXTEND
    | libc::NOTE_ATTRIB
    | libc::NOTE_LINK
    | libc::NOTE_DELETE;

const NOTIFY_STATUS_OK: u32 = 0;

unsafe extern "C" {
    fn notify_register_file_descriptor(
        name: *const libc::c_char,
        notify_fd: *mut libc::c_int,
        flags: libc::c_int,
        out_token: *mut libc::c_int,
    ) -> u32;
    fn notify_cancel(token: libc::c_int) -> u32;
}

/// Write end of the pipe that wakes `kqueue` on `SIGWINCH`.
static RESIZE_WAKE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_sigwinch(_: libc::c_int) {
    let fd = RESIZE_WAKE.load(Ordering::Relaxed);
    if fd >= 0 {
        // SAFETY: async-signal-safe 1-byte write to a non-blocking pipe.
        unsafe { libc::write(fd, [0u8].as_ptr().cast(), 1) };
    }
}

fn nonblocking_pipe() -> io::Result<(RawFd, RawFd)> {
    let mut ends = [0; 2];
    // SAFETY: creates a new pipe and marks both ends non-blocking and close-on-exec.
    unsafe {
        if libc::pipe(ends.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        for fd in ends {
            libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK);
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
    }
    Ok((ends[0], ends[1]))
}

fn drain_fd(fd: RawFd, buf: &mut [u8]) {
    // SAFETY: `fd` is a valid non-blocking descriptor and `buf` is writable.
    unsafe { while libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) > 0 {} }
}

fn register(
    kq: RawFd,
    ident: usize,
    filter: i16,
    flags: u16,
    fflags: u32,
    tag: usize,
) -> io::Result<()> {
    let change = libc::kevent {
        ident,
        filter,
        flags,
        fflags,
        data: 0,
        udata: tag as *mut libc::c_void,
    };
    // SAFETY: single valid kevent registration on `kq`.
    let rc = unsafe { libc::kevent(kq, &change, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn open_dir_evtonly(path: &Path) -> Option<RawFd> {
    let cpath = CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: `cpath` is a NUL-terminated path; O_EVTONLY opens for kqueue vnode watch only.
    let fd = unsafe { libc::open(cpath.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC) };
    (fd >= 0).then_some(fd)
}

fn open_power_notify() -> Option<(RawFd, i32)> {
    let mut fd: libc::c_int = -1;
    let mut token: libc::c_int = 0;
    let name: &CStr = c"com.apple.system.powersources.source";
    // SAFETY: valid C string and output pointers; flags=0 asks libSystem to create a pipe fd.
    let rc = unsafe { notify_register_file_descriptor(name.as_ptr(), &mut fd, 0, &mut token) };
    if rc != NOTIFY_STATUS_OK || fd < 0 {
        return None;
    }
    // SAFETY: configure the newly created notification fd as non-blocking + CLOEXEC.
    unsafe {
        libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK);
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
    }
    Some((fd, token))
}

fn open_route_socket() -> Option<RawFd> {
    // SAFETY: non-privileged PF_ROUTE raw socket receives kernel routing table events.
    let fd = unsafe { libc::socket(libc::PF_ROUTE, libc::SOCK_RAW, 0) };
    if fd < 0 {
        return None;
    }
    // SAFETY: mark non-blocking and close-on-exec.
    unsafe {
        libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK);
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
    }
    Some(fd)
}

struct DirWatch {
    path: PathBuf,
    tag: usize,
    fd: Option<RawFd>,
}

impl DirWatch {
    fn new(path: PathBuf, tag: usize) -> Self {
        DirWatch {
            path,
            tag,
            fd: None,
        }
    }

    fn ensure(&mut self, kq: RawFd) {
        if self.fd.is_some() {
            return;
        }
        if let Some(fd) = open_dir_evtonly(&self.path) {
            if register(
                kq,
                fd as usize,
                libc::EVFILT_VNODE,
                libc::EV_ADD | libc::EV_ENABLE | libc::EV_CLEAR,
                DIR_FLAGS,
                self.tag,
            )
            .is_ok()
            {
                self.fd = Some(fd);
            } else {
                // SAFETY: fd was opened above and not registered.
                unsafe { libc::close(fd) };
            }
        }
    }

    fn reopen(&mut self, kq: RawFd) {
        if let Some(fd) = self.fd.take() {
            // Closing the fd automatically removes its kqueue filter.
            // SAFETY: valid owned fd.
            unsafe { libc::close(fd) };
        }
        self.ensure(kq);
    }
}

impl Drop for DirWatch {
    fn drop(&mut self) {
        if let Some(fd) = self.fd.take() {
            // SAFETY: valid owned fd.
            unsafe { libc::close(fd) };
        }
    }
}

#[derive(Default)]
pub struct Batch {
    pub exit: bool,
    pub focused: bool,
    pub resized: bool,
    pub worker_done: bool,
    pub kaika_changed: bool,
    pub claude_changed: bool,
    pub cache_changed: bool,
    pub miru_changed: bool,
    pub power_changed: bool,
    pub route_changed: bool,
}

pub struct Events {
    kq: RawFd,
    sigwinch_rx: RawFd,
    sigwinch_tx: RawFd,
    worker_rx: RawFd,
    worker_tx: RawFd,
    shell_exited: bool,
    power_notify: Option<(RawFd, i32)>,
    route_fd: Option<RawFd>,
    kaika_dir: DirWatch,
    claude_dir: DirWatch,
    cache_dir: DirWatch,
    miru_dir: DirWatch,
}

impl Events {
    pub fn new(
        shell_pid: i32,
        watch_stdin: bool,
        kaika_dir: PathBuf,
        claude_dir: PathBuf,
        cache_dir: PathBuf,
        miru_dir: PathBuf,
    ) -> io::Result<Self> {
        // SAFETY: creates a kqueue descriptor.
        let kq = unsafe { libc::kqueue() };
        if kq < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: prevent child processes from inheriting `kq`.
        unsafe { libc::fcntl(kq, libc::F_SETFD, libc::FD_CLOEXEC) };

        let (sigwinch_rx, sigwinch_tx) = nonblocking_pipe()?;
        let (worker_rx, worker_tx) = nonblocking_pipe()?;

        let mut events = Events {
            kq,
            sigwinch_rx,
            sigwinch_tx,
            worker_rx,
            worker_tx,
            shell_exited: false,
            power_notify: None,
            route_fd: None,
            kaika_dir: DirWatch::new(kaika_dir, TAG_DIR_KAIKA),
            claude_dir: DirWatch::new(claude_dir, TAG_DIR_CLAUDE),
            cache_dir: DirWatch::new(cache_dir, TAG_DIR_CACHE),
            miru_dir: DirWatch::new(miru_dir, TAG_DIR_MIRU),
        };

        register(
            kq,
            sigwinch_rx as usize,
            libc::EVFILT_READ,
            libc::EV_ADD | libc::EV_ENABLE,
            0,
            TAG_RESIZE,
        )?;
        register(
            kq,
            worker_rx as usize,
            libc::EVFILT_READ,
            libc::EV_ADD | libc::EV_ENABLE,
            0,
            TAG_WORKER,
        )?;

        if watch_stdin {
            let _ = register(
                kq,
                libc::STDIN_FILENO as usize,
                libc::EVFILT_READ,
                libc::EV_ADD | libc::EV_ENABLE,
                0,
                TAG_STDIN,
            );
            RESIZE_WAKE.store(sigwinch_tx, Ordering::Relaxed);
            // SAFETY: installs async-signal-safe SIGWINCH handler writing to `RESIZE_WAKE`.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = on_sigwinch as *const () as usize;
                action.sa_flags = libc::SA_RESTART;
                libc::sigaction(libc::SIGWINCH, &action, std::ptr::null_mut());
            }
        }

        if shell_pid > 0 {
            match register(
                kq,
                shell_pid as usize,
                libc::EVFILT_PROC,
                libc::EV_ADD | libc::EV_ENABLE | libc::EV_ONESHOT,
                libc::NOTE_EXIT,
                TAG_SHELL_EXIT,
            ) {
                Ok(()) => {}
                Err(e) if e.raw_os_error() == Some(libc::ESRCH) => {
                    events.shell_exited = true;
                }
                Err(_) => {}
            }
        }

        if let Some((fd, token)) = open_power_notify() {
            if register(
                kq,
                fd as usize,
                libc::EVFILT_READ,
                libc::EV_ADD | libc::EV_ENABLE,
                0,
                TAG_POWER,
            )
            .is_ok()
            {
                events.power_notify = Some((fd, token));
            } else {
                // SAFETY: cancels token we just registered.
                unsafe { notify_cancel(token) };
            }
        }

        if let Some(fd) = open_route_socket() {
            if register(
                kq,
                fd as usize,
                libc::EVFILT_READ,
                libc::EV_ADD | libc::EV_ENABLE,
                0,
                TAG_ROUTE,
            )
            .is_ok()
            {
                events.route_fd = Some(fd);
            } else {
                // SAFETY: closes socket we just opened.
                unsafe { libc::close(fd) };
            }
        }

        events.ensure_dirs();
        Ok(events)
    }

    pub fn worker_wake_fd(&self) -> RawFd {
        self.worker_tx
    }

    pub fn has_power_events(&self) -> bool {
        self.power_notify.is_some()
    }

    pub fn has_route_events(&self) -> bool {
        self.route_fd.is_some()
    }

    pub fn shell_exited(&self) -> bool {
        self.shell_exited
    }

    /// Attempts to attach vnode watches for any directories that did not exist at startup.
    pub fn ensure_dirs(&mut self) {
        self.kaika_dir.ensure(self.kq);
        self.claude_dir.ensure(self.kq);
        self.cache_dir.ensure(self.kq);
        self.miru_dir.ensure(self.kq);
    }

    /// Blocks in `kevent` for up to `timeout` and returns all events that arrived.
    pub fn wait(&mut self, timeout: Duration) -> Batch {
        let mut batch = Batch::default();
        if self.shell_exited {
            batch.exit = true;
            return batch;
        }

        let ts = libc::timespec {
            tv_sec: timeout.as_secs() as libc::time_t,
            tv_nsec: timeout.subsec_nanos() as libc::c_long,
        };
        let mut ready = [libc::kevent {
            ident: 0,
            filter: 0,
            flags: 0,
            fflags: 0,
            data: 0,
            udata: std::ptr::null_mut(),
        }; 16];

        // SAFETY: valid kqueue descriptor, writable event buffer, valid timespec.
        let count = unsafe {
            libc::kevent(
                self.kq,
                std::ptr::null(),
                0,
                ready.as_mut_ptr(),
                ready.len() as i32,
                &ts,
            )
        };
        if count <= 0 {
            return batch;
        }

        let mut small = [0u8; 256];
        let mut route_buf = [0u8; 4096];

        for ev in &ready[..count as usize] {
            match ev.udata as usize {
                TAG_SHELL_EXIT => {
                    self.shell_exited = true;
                    batch.exit = true;
                }
                TAG_STDIN => {
                    if (ev.flags & libc::EV_EOF) != 0 && ev.data == 0 {
                        batch.exit = true;
                        continue;
                    }
                    // SAFETY: stdin is ready to read into `small`.
                    let n = unsafe {
                        libc::read(libc::STDIN_FILENO, small.as_mut_ptr().cast(), small.len())
                    };
                    if n == 0 {
                        batch.exit = true;
                    } else if n < 0 {
                        let err = io::Error::last_os_error();
                        if !matches!(
                            err.kind(),
                            io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                        ) {
                            batch.exit = true;
                        }
                    } else if small[..n as usize].windows(3).any(|w| w == b"\x1b[I") {
                        batch.focused = true;
                    }
                }
                TAG_RESIZE => {
                    drain_fd(self.sigwinch_rx, &mut small);
                    batch.resized = true;
                }
                TAG_WORKER => {
                    drain_fd(self.worker_rx, &mut small);
                    batch.worker_done = true;
                }
                TAG_POWER => {
                    if let Some((fd, _)) = self.power_notify {
                        drain_fd(fd, &mut small);
                    }
                    batch.power_changed = true;
                }
                TAG_ROUTE => {
                    if let Some(fd) = self.route_fd {
                        drain_fd(fd, &mut route_buf);
                    }
                    batch.route_changed = true;
                }
                TAG_DIR_KAIKA => {
                    batch.kaika_changed = true;
                    if (ev.fflags & (libc::NOTE_DELETE | libc::NOTE_RENAME)) != 0 {
                        self.kaika_dir.reopen(self.kq);
                    }
                }
                TAG_DIR_CLAUDE => {
                    batch.claude_changed = true;
                    if (ev.fflags & (libc::NOTE_DELETE | libc::NOTE_RENAME)) != 0 {
                        self.claude_dir.reopen(self.kq);
                    }
                }
                TAG_DIR_CACHE => {
                    batch.cache_changed = true;
                    if (ev.fflags & (libc::NOTE_DELETE | libc::NOTE_RENAME)) != 0 {
                        self.cache_dir.reopen(self.kq);
                    }
                }
                TAG_DIR_MIRU => {
                    batch.miru_changed = true;
                    if (ev.fflags & (libc::NOTE_DELETE | libc::NOTE_RENAME)) != 0 {
                        self.miru_dir.reopen(self.kq);
                    }
                }
                _ => {}
            }
        }
        batch
    }
}

impl Drop for Events {
    fn drop(&mut self) {
        if RESIZE_WAKE.load(Ordering::Relaxed) == self.sigwinch_tx {
            RESIZE_WAKE.store(-1, Ordering::Relaxed);
        }
        if let Some((_, token)) = self.power_notify.take() {
            // SAFETY: cancels our libSystem notification token (and closes its fd).
            unsafe { notify_cancel(token) };
        }
        if let Some(fd) = self.route_fd.take() {
            // SAFETY: closes owned PF_ROUTE socket.
            unsafe { libc::close(fd) };
        }
        // SAFETY: closes owned pipe and kqueue descriptors.
        unsafe {
            libc::close(self.sigwinch_rx);
            libc::close(self.sigwinch_tx);
            libc::close(self.worker_rx);
            libc::close(self.worker_tx);
            libc::close(self.kq);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn kqueue_wakes_on_worker_pipe_and_vnode_write() {
        let base = std::env::temp_dir().join(format!("yzkr-events-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let kaika = base.join("kaika");
        let claude = base.join("claude");
        let cache = base.join("cache");
        let miru = base.join("miru");
        fs::create_dir_all(&kaika).unwrap();
        fs::create_dir_all(&claude).unwrap();
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(&miru).unwrap();

        let mut events = Events::new(0, false, kaika.clone(), claude, cache, miru.clone()).unwrap();
        assert!(events.has_power_events());
        // PF_ROUTE may be blocked in restricted sandboxes; Events falls back cleanly either way.
        let _ = events.has_route_events();

        // Worker wake pipe triggers immediately.
        let tx = events.worker_wake_fd();
        unsafe { libc::write(tx, [1u8].as_ptr().cast(), 1) };
        let b = events.wait(Duration::from_millis(200));
        assert!(b.worker_done);

        // Writing a file inside `~/.kaika` triggers EVFILT_VNODE immediately.
        fs::write(kaika.join("status.json"), "{}").unwrap();
        let b = events.wait(Duration::from_millis(200));
        assert!(b.kaika_changed);

        // Writing a file inside `~/.local/state/miru` triggers EVFILT_VNODE immediately.
        fs::write(miru.join("status.json"), "{}").unwrap();
        let b = events.wait(Duration::from_millis(200));
        assert!(b.miru_changed);

        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn kqueue_detects_child_exit_via_evfilt_proc() {
        let base = std::env::temp_dir().join(format!("yzkr-proc-{}", std::process::id()));
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("0.05")
            .spawn()
            .unwrap();
        let pid = child.id() as i32;
        let mut events =
            Events::new(pid, false, base.clone(), base.clone(), base.clone(), base).unwrap();
        let b = events.wait(Duration::from_secs(2));
        let _ = child.wait();
        assert!(b.exit);
    }
}
