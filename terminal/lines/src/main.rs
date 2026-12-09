//! `yzkr-lines COMMAND [ARGS...]` runs a command on its own terminal, passes everything through
//! both ways and answers the shell's questions about how many lines were printed.
//!
//! The shell reads each answer, `ID LINES PARTIAL CLEARED`, from the file descriptor named by
//! `YZKR_LINES_FD`. Scrolling and the scrollback stay the outer terminal's own.
//!
//! Private keybind sequences (`ESC [ 7771 ; N ~`) sent by Ghostty for header height shortcuts are
//! intercepted on the stdin → child-PTY stream, swallowed cleanly, and written atomically to
//! `$cache/mode-<YZKR_SHELL_PID>`.

mod count;

use count::{Counter, Report};
use std::ffi::{CString, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// High enough to stay clear of the descriptors scripts use.
const ANSWER_FD: i32 = 63;
/// Stop reading the keyboard while this much is still waiting for the command.
const BACKLOG: usize = 1 << 20;
/// Maximum time a lone Escape or partial prefix waits before flushing to the child PTY.
const PENDING_TIMEOUT: Duration = Duration::from_millis(25);

const MODE_SEQUENCES: [(&[u8], &str); 4] = [
    (b"\x1b[7771;0~", "toggle"),
    (b"\x1b[7771;1~", "strip"),
    (b"\x1b[7771;2~", "default"),
    (b"\x1b[7771;3~", "expanded"),
];

static RESIZED: AtomicBool = AtomicBool::new(true);

extern "C" fn resized(_: libc::c_int) {
    RESIZED.store(true, Ordering::Relaxed);
}

/// Intercepts Ghostty's private header-mode CSI sequences on the stdin → child-PTY byte stream
/// without delaying normal keys, arrow keys, or bare Escape presses.
#[derive(Default)]
struct ModeFilter {
    pending: Vec<u8>,
    pending_since: Option<Instant>,
}

impl ModeFilter {
    fn feed(
        &mut self,
        bytes: &[u8],
        now: Instant,
        pass: &mut Vec<u8>,
        modes: &mut Vec<&'static str>,
    ) {
        for &b in bytes {
            if self.pending.is_empty() {
                if b == 0x1b {
                    self.pending.push(b);
                    self.pending_since = Some(now);
                } else {
                    pass.push(b);
                }
                continue;
            }

            self.pending.push(b);
            if let Some((_, mode)) = MODE_SEQUENCES
                .iter()
                .find(|(seq, _)| *seq == self.pending.as_slice())
            {
                modes.push(mode);
                self.pending.clear();
                self.pending_since = None;
            } else if MODE_SEQUENCES
                .iter()
                .any(|(seq, _)| seq.starts_with(&self.pending))
            {
                // Still a valid prefix; keep waiting.
            } else if b == 0x1b {
                // Flush the earlier non-matching bytes, then start matching anew at this ESC.
                let prior = self.pending.len() - 1;
                pass.extend_from_slice(&self.pending[..prior]);
                self.pending.clear();
                self.pending.push(0x1b);
                self.pending_since = Some(now);
            } else {
                pass.extend_from_slice(&self.pending);
                self.pending.clear();
                self.pending_since = None;
            }
        }
    }

    fn flush_if_expired(&mut self, now: Instant, pass: &mut Vec<u8>) {
        if self
            .pending_since
            .is_some_and(|since| now.saturating_duration_since(since) >= PENDING_TIMEOUT)
        {
            self.flush_all(pass);
        }
    }

    fn flush_all(&mut self, pass: &mut Vec<u8>) {
        if !self.pending.is_empty() {
            pass.extend_from_slice(&self.pending);
            self.pending.clear();
            self.pending_since = None;
        }
    }

    fn poll_timeout(&self, now: Instant, default_ms: i32) -> i32 {
        let Some(since) = self.pending_since else {
            return default_ms;
        };
        let elapsed = now.saturating_duration_since(since);
        let remaining = PENDING_TIMEOUT.saturating_sub(elapsed);
        let ms = remaining.as_millis().min(default_ms as u128) as i32;
        ms.max(1)
    }
}

fn resolve_mode_path() -> Option<PathBuf> {
    let shell_pid = std::env::var("YZKR_SHELL_PID")
        .ok()
        .filter(|v| !v.is_empty())?;
    let cache = std::env::var("YZKR_CACHE")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|v| !v.is_empty())
                .map(|h| PathBuf::from(h).join("Library/Caches/yzkr-terminal"))
        })?;
    Some(cache.join(format!("mode-{shell_pid}")))
}

fn write_mode(path: &Path, mode: &str, seq: u64) {
    let Some(dir) = path.parent() else {
        return;
    };
    if !dir.exists() && fs::create_dir_all(dir).is_err() {
        return;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return;
    };
    let tmp = dir.join(format!("{name}.tmp.{}", std::process::id()));
    let body = format!("{mode} {seq}\n");
    if fs::write(&tmp, body).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: yzkr-lines COMMAND [ARGS...]");
        std::process::exit(2);
    }
    match run(args) {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("yzkr-lines: {error}");
            std::process::exit(1);
        }
    }
}

fn check(result: libc::c_int) -> io::Result<libc::c_int> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

fn window_size() -> Option<libc::winsize> {
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    (unsafe { libc::ioctl(0, libc::TIOCGWINSZ, &mut size) } == 0).then_some(size)
}

fn run(args: Vec<OsString>) -> io::Result<i32> {
    let mode_path = resolve_mode_path();
    let args: Vec<CString> = args
        .into_iter()
        .map(|a| CString::new(a.into_vec()).map_err(io::Error::other))
        .collect::<io::Result<_>>()?;
    let mut argv: Vec<*const libc::c_char> = args.iter().map(|a| a.as_ptr()).collect();
    argv.push(std::ptr::null());

    let mut original: libc::termios = unsafe { std::mem::zeroed() };
    check(unsafe { libc::tcgetattr(0, &mut original) })?;
    let mut size = window_size().ok_or_else(io::Error::last_os_error)?;

    let mut pipe = [0; 2];
    check(unsafe { libc::pipe(pipe.as_mut_ptr()) })?;
    let [read_end, write_end] = pipe;
    // An unread answer must never stall the terminal.
    unsafe {
        libc::fcntl(write_end, libc::F_SETFL, libc::O_NONBLOCK);
        libc::fcntl(write_end, libc::F_SETFD, libc::FD_CLOEXEC);
    }
    check(unsafe { libc::dup2(read_end, ANSWER_FD) })?;
    if read_end != ANSWER_FD {
        unsafe { libc::close(read_end) };
    }
    // SAFETY: the program has a single thread.
    unsafe { std::env::set_var("YZKR_LINES_FD", ANSWER_FD.to_string()) };

    let mut master = -1;
    let child = check(unsafe {
        libc::forkpty(&mut master, std::ptr::null_mut(), &mut original, &mut size)
    })?;
    if child == 0 {
        unsafe {
            // Rust ignores SIGPIPE; commands expect the default.
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            libc::execvp(argv[0], argv.as_ptr());
            libc::_exit(127);
        }
    }
    unsafe {
        libc::close(ANSWER_FD);
        libc::fcntl(master, libc::F_SETFL, libc::O_NONBLOCK);
        libc::signal(
            libc::SIGWINCH,
            resized as extern "C" fn(libc::c_int) as libc::sighandler_t,
        );
    }
    let mut raw = original;
    unsafe { libc::cfmakeraw(&mut raw) };
    check(unsafe { libc::tcsetattr(0, libc::TCSANOW, &raw) })?;
    let status = relay(master, child, write_end, mode_path.as_deref());
    unsafe { libc::tcsetattr(0, libc::TCSADRAIN, &original) };
    status
}

fn read(fd: i32, buffer: &mut [u8]) -> io::Result<usize> {
    let n = unsafe { libc::read(fd, buffer.as_mut_ptr().cast(), buffer.len()) };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

fn write(fd: i32, bytes: &[u8]) -> io::Result<usize> {
    let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

fn retry(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    )
}

fn write_all(fd: i32, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match write(fd, bytes) {
            Ok(n) => bytes = &bytes[n..],
            Err(e) if retry(&e) => {
                let mut wait = libc::pollfd {
                    fd,
                    events: libc::POLLOUT,
                    revents: 0,
                };
                unsafe { libc::poll(&mut wait, 1, 200) };
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Passes bytes both ways until the command ends; returns its exit status.
fn relay(
    master: i32,
    child: libc::pid_t,
    answers: i32,
    mode_path: Option<&Path>,
) -> io::Result<i32> {
    let mut counter = Counter::default();
    let mut reports = Vec::new();
    let mut filter = ModeFilter::default();
    let mut modes = Vec::new();
    let mut mode_seq: u64 = 0;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut typed: Vec<u8> = Vec::new();
    let mut keyboard = true;
    let mut status = None;
    loop {
        if RESIZED.swap(false, Ordering::Relaxed)
            && let Some(size) = window_size()
        {
            unsafe { libc::ioctl(master, libc::TIOCSWINSZ, &size) };
        }
        let now = Instant::now();
        filter.flush_if_expired(now, &mut typed);
        let timeout_ms = filter.poll_timeout(now, 200);
        let mut fds = [
            libc::pollfd {
                fd: if keyboard && typed.len() < BACKLOG {
                    0
                } else {
                    -1
                },
                events: libc::POLLIN,
                revents: 0,
            },
            libc::pollfd {
                fd: master,
                events: libc::POLLIN | if typed.is_empty() { 0 } else { libc::POLLOUT },
                revents: 0,
            },
        ];
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout_ms) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if retry(&error) {
                continue;
            }
            return Err(error);
        }
        let now = Instant::now();
        if fds[0].revents != 0 {
            match read(0, &mut buffer) {
                Ok(0) => {
                    keyboard = false;
                    filter.flush_all(&mut typed);
                }
                Ok(n) => {
                    filter.feed(&buffer[..n], now, &mut typed, &mut modes);
                    for mode in modes.drain(..) {
                        if let Some(path) = mode_path {
                            mode_seq += 1;
                            write_mode(path, mode, mode_seq);
                        }
                    }
                }
                Err(e) if retry(&e) => {}
                Err(_) => {
                    keyboard = false;
                    filter.flush_all(&mut typed);
                }
            }
        }
        filter.flush_if_expired(now, &mut typed);
        if !typed.is_empty() {
            match write(master, &typed) {
                Ok(n) => drop(typed.drain(..n)),
                Err(e) if retry(&e) => {}
                Err(_) => typed.clear(),
            }
        }
        if fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
            match read(master, &mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    write_all(1, &buffer[..n])?;
                    counter.feed(&buffer[..n], &mut reports);
                    for Report {
                        id,
                        lines,
                        partial,
                        cleared,
                    } in reports.drain(..)
                    {
                        let line =
                            format!("{id} {lines} {} {}\n", u8::from(partial), u8::from(cleared));
                        let _ = write(answers, line.as_bytes());
                    }
                }
                Err(e) if retry(&e) => {}
                // The terminal closes with its last process.
                Err(_) => break,
            }
        } else if status.is_some() {
            // The command ended and its output is drained; others may still hold the terminal.
            break;
        }
        if status.is_none() {
            let mut code = 0;
            if unsafe { libc::waitpid(child, &mut code, libc::WNOHANG) } == child {
                status = Some(code);
            }
        }
    }
    unsafe { libc::close(master) };
    let status = match status {
        Some(code) => code,
        None => {
            let mut code = 0;
            check(unsafe { libc::waitpid(child, &mut code, 0) })?;
            code
        }
    };
    Ok(if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else {
        128 + libc::WTERMSIG(status)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intercepts_all_exact_mode_sequences() {
        let mut filter = ModeFilter::default();
        let mut pass = Vec::new();
        let mut modes = Vec::new();
        let t0 = Instant::now();

        filter.feed(
            b"\x1b[7771;0~\x1b[7771;1~\x1b[7771;2~\x1b[7771;3~",
            t0,
            &mut pass,
            &mut modes,
        );
        assert!(pass.is_empty());
        assert_eq!(modes, vec!["toggle", "strip", "default", "expanded"]);
        assert_eq!(filter.poll_timeout(t0, 200), 200);
    }

    #[test]
    fn intercepts_split_chunk_delivery() {
        let mut filter = ModeFilter::default();
        let mut pass = Vec::new();
        let mut modes = Vec::new();
        let t0 = Instant::now();

        for (i, chunk) in [b"hi".as_slice(), b"\x1b", b"[77", b"71;", b"3~", b"ok"]
            .into_iter()
            .enumerate()
        {
            filter.feed(
                chunk,
                t0 + Duration::from_millis(i as u64 * 2),
                &mut pass,
                &mut modes,
            );
        }
        assert_eq!(pass, b"hiok");
        assert_eq!(modes, vec!["expanded"]);
    }

    #[test]
    fn passes_arrow_keys_and_non_matching_csi_immediately() {
        let mut filter = ModeFilter::default();
        let mut pass = Vec::new();
        let mut modes = Vec::new();
        let t0 = Instant::now();

        filter.feed(
            b"\x1b[A\x1b[B\x1b[1;5C\x1b[7771;9~\x1b[7772~",
            t0,
            &mut pass,
            &mut modes,
        );
        assert_eq!(pass, b"\x1b[A\x1b[B\x1b[1;5C\x1b[7771;9~\x1b[7772~");
        assert!(modes.is_empty());
    }

    #[test]
    fn flushes_bare_escape_after_timeout() {
        let mut filter = ModeFilter::default();
        let mut pass = Vec::new();
        let mut modes = Vec::new();
        let t0 = Instant::now();

        filter.feed(b"\x1b", t0, &mut pass, &mut modes);
        assert!(pass.is_empty());
        assert!(filter.poll_timeout(t0, 200) <= 25);

        // Before timeout: still held.
        filter.flush_if_expired(t0 + Duration::from_millis(10), &mut pass);
        assert!(pass.is_empty());

        // At timeout: flushed immediately for Vim/Neovim.
        filter.flush_if_expired(t0 + PENDING_TIMEOUT, &mut pass);
        assert_eq!(pass, b"\x1b");
        assert!(modes.is_empty());
        assert_eq!(filter.poll_timeout(t0 + PENDING_TIMEOUT, 200), 200);
    }

    #[test]
    fn bare_escape_followed_by_mode_sequence_preserves_escape_and_intercepts_mode() {
        let mut filter = ModeFilter::default();
        let mut pass = Vec::new();
        let mut modes = Vec::new();
        let t0 = Instant::now();

        filter.feed(b"\x1b\x1b[7771;0~", t0, &mut pass, &mut modes);
        assert_eq!(pass, b"\x1b");
        assert_eq!(modes, vec!["toggle"]);
    }

    #[test]
    fn ordinary_typing_passes_through_unchanged() {
        let mut filter = ModeFilter::default();
        let mut pass = Vec::new();
        let mut modes = Vec::new();
        let t0 = Instant::now();

        let input = b"cargo test --locked\r\n";
        filter.feed(input, t0, &mut pass, &mut modes);
        assert_eq!(pass, input);
        assert!(modes.is_empty());
    }

    #[test]
    fn write_mode_atomically_updates_file() {
        let dir = std::env::temp_dir().join(format!("yzkr-mode-writer-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("mode-42");

        write_mode(&path, "expanded", 1);
        assert_eq!(fs::read_to_string(&path).unwrap(), "expanded 1\n");

        write_mode(&path, "toggle", 2);
        assert_eq!(fs::read_to_string(&path).unwrap(), "toggle 2\n");

        fs::remove_dir_all(&dir).unwrap();
    }
}
