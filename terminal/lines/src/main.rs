//! `yzkr-lines COMMAND [ARGS...]` runs a command on its own terminal, passes everything through
//! both ways and answers the shell's questions about how many lines were printed.
//!
//! The shell reads each answer, `ID LINES PARTIAL CLEARED`, from the file descriptor named by
//! `YZKR_LINES_FD`. Scrolling and the scrollback stay the outer terminal's own.

mod count;

use count::{Counter, Report};
use std::ffi::{CString, OsString};
use std::io;
use std::os::unix::ffi::OsStringExt;
use std::sync::atomic::{AtomicBool, Ordering};

/// High enough to stay clear of the descriptors scripts use.
const ANSWER_FD: i32 = 63;
/// Stop reading the keyboard while this much is still waiting for the command.
const BACKLOG: usize = 1 << 20;

static RESIZED: AtomicBool = AtomicBool::new(true);

extern "C" fn resized(_: libc::c_int) {
    RESIZED.store(true, Ordering::Relaxed);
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
    let status = relay(master, child, write_end);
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
fn relay(master: i32, child: libc::pid_t, answers: i32) -> io::Result<i32> {
    let mut counter = Counter::default();
    let mut reports = Vec::new();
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
        let ready = unsafe { libc::poll(fds.as_mut_ptr(), 2, 200) };
        if ready < 0 {
            let error = io::Error::last_os_error();
            if retry(&error) {
                continue;
            }
            return Err(error);
        }
        if fds[0].revents != 0 {
            match read(0, &mut buffer) {
                Ok(0) => keyboard = false,
                Ok(n) => typed.extend_from_slice(&buffer[..n]),
                Err(e) if retry(&e) => {}
                Err(_) => keyboard = false,
            }
        }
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
