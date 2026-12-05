//! The pinned header, a Ghostty split above the shell: a live view of the Mac.
//! It redraws each second and at once when the window changes size, keeps its
//! height and never keeps the keyboard.
//!
//!   yzkr-header SHELL_PID SHELL_TTY [READY_FILE]

mod claude;
mod status;
mod sys;
mod view;

use status::{Kind, Status};
use std::collections::{HashMap, VecDeque};
use std::ffi::{CStr, CString};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SECOND: Duration = Duration::from_secs(1);

/// The write end of the pipe that wakes the loop when the size changes.
static WAKE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn resized(_: libc::c_int) {
    // SAFETY: write is allowed in a signal handler; a full pipe is fine to miss.
    unsafe { libc::write(WAKE.load(Ordering::Relaxed), [0u8].as_ptr().cast(), 1) };
}

fn watch_size() -> RawFd {
    let mut ends = [0; 2];
    // SAFETY: plain calls on a new pipe; the handler only writes to it.
    unsafe {
        if libc::pipe(ends.as_mut_ptr()) != 0 {
            return -1;
        }
        for fd in ends {
            libc::fcntl(fd, libc::F_SETFL, libc::O_NONBLOCK);
            libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        WAKE.store(ends[1], Ordering::Relaxed);
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = resized as extern "C" fn(libc::c_int) as usize;
        action.sa_flags = libc::SA_RESTART;
        libc::sigaction(libc::SIGWINCH, &action, std::ptr::null_mut());
    }
    ends[0]
}

fn size(fd: RawFd) -> (u16, u16) {
    // SAFETY: TIOCGWINSZ fills a winsize.
    unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        libc::ioctl(fd, libc::TIOCGWINSZ, &mut size);
        (size.ws_row, size.ws_col)
    }
}

/// No echo and no line editing: only focus reports are read.
fn quiet_input() {
    // SAFETY: reads and writes the terminal settings of stdin.
    unsafe {
        let mut settings: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(0, &mut settings) == 0 {
            settings.c_lflag &= !(libc::ECHO | libc::ICANON);
            libc::tcsetattr(0, libc::TCSANOW, &settings);
        }
    }
}

struct Ghostty {
    script: PathBuf,
    tty: String,
}

impl Ghostty {
    fn command(&self, verb: &str, action: Option<&str>) -> Command {
        let mut command = Command::new("osascript");
        command
            .args(["-l", "JavaScript"])
            .arg(&self.script)
            .arg(verb)
            .arg(&self.tty)
            .args(action)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Hands the keyboard back to the shell below, without waiting.
    fn give_back(&self) {
        if let Ok(mut child) = self.command("do", Some("goto_split:down")).spawn() {
            std::thread::spawn(move || child.wait());
        }
    }

    /// The header's height for a window with `shell` rows below it.
    fn wanted(rows: u16, shell: u16) -> u16 {
        match u32::from(rows) + u32::from(shell) {
            0..20 => view::TITLE,
            20..28 => view::COMPACT,
            _ => view::FULL,
        }
    }

    /// Moves the divider until the header has its height. Ghostty resizes in
    /// screen units, so learn how many make a row from what each step did.
    fn fit(&self, shell: Option<&File>) {
        let mut per = 20.0_f64;
        for _ in 0..6 {
            let have = size(0).0;
            let want = Self::wanted(have, shell.map_or(u16::MAX / 2, |f| size(f.as_raw_fd()).0));
            if have == want {
                return;
            }
            let off = f64::from(have.abs_diff(want));
            let way = if have > want { "up" } else { "down" };
            let action = format!("resize_split:{way},{}", (off * per).round());
            let _ = self.command("do", Some(&action)).status();
            sleep(Duration::from_millis(150));
            let after = size(0).0;
            if after == have {
                per *= 1.5;
            } else {
                per *= off / f64::from(have.abs_diff(after));
            }
        }
    }
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn clock(now: i64) -> String {
    let mut out = [0u8; 32];
    // SAFETY: localtime_r fills `parts`; strftime writes at most `out.len()`.
    let len = unsafe {
        let time = now as libc::time_t;
        let mut parts: libc::tm = std::mem::zeroed();
        libc::localtime_r(&time, &mut parts);
        libc::strftime(
            out.as_mut_ptr().cast(),
            out.len(),
            c"%l:%M:%S %p".as_ptr(),
            &parts,
        )
    };
    String::from_utf8_lossy(&out[..len]).trim_start().to_owned()
}

fn push(history: &mut VecDeque<f64>, value: f64) {
    if history.len() == view::HISTORY {
        history.pop_front();
    }
    history.push_back(value);
}

/// The readings that are compared with the ones before.
struct Sampler {
    host: libc::host_t,
    home: CString,
    sessions: PathBuf,
    boot: i64,
    at: Instant,
    cores: Vec<sys::Ticks>,
    network: HashMap<String, (u32, u32)>,
    times: HashMap<i32, u64>,
    times_at: Instant,
}

impl Sampler {
    fn new(home: &str) -> Self {
        let host = sys::host();
        Sampler {
            host,
            home: CString::new(home).unwrap_or_default(),
            sessions: PathBuf::from(home).join(".claude/sessions"),
            boot: sys::boot_time(),
            at: Instant::now(),
            cores: sys::cores(host),
            network: sys::network(),
            times: sys::process_times(&sys::pids()),
            times_at: Instant::now(),
        }
    }

    fn sample(&mut self, data: &mut view::Data) {
        let seconds = self.at.elapsed().as_secs_f64();
        self.at = Instant::now();

        let cores = sys::cores(self.host);
        data.cores = sys::load(&self.cores, &cores);
        self.cores = cores;
        let total: f64 = data.cores.iter().sum();
        push(&mut data.cpu, total / data.cores.len().max(1) as f64);

        let network = sys::network();
        let (down, up) = sys::traffic(&self.network, &network);
        self.network = network;
        push(&mut data.down, down as f64 / seconds.max(0.1));
        push(&mut data.up, up as f64 / seconds.max(0.1));

        data.memory = (sys::memory_used(self.host), sys::memory_total());
        data.disk_free = sys::disk_free(&self.home);
        let pids = sys::pids();
        data.processes = pids.len();
        let since = self.times_at.elapsed();
        if since >= 3 * SECOND || data.busiest.is_empty() && since >= SECOND {
            let times = sys::process_times(&pids);
            data.busiest = sys::busiest(&self.times, &times, since.as_secs_f64(), 3);
            self.times = times;
            self.times_at = Instant::now();
        }
        data.sessions = claude::sessions(&self.sessions, sys::alive);
        data.uptime = now() - self.boot;
    }
}

/// The latest looked-up values and the time.
fn update(data: &mut view::Data, status: &Status) {
    data.now = now();
    data.clock = clock(data.now);
    data.phase = data.now as u64;
    data.np = status.value(Kind::Np);
    data.kaika = status.value(Kind::Kaika);
    data.vpn = status.value(Kind::Vpn);
    data.apps = status.value(Kind::Apps);
    data.power = status.value(Kind::Power);
}

fn draw(data: &view::Data) {
    let (rows, cols) = size(0);
    let mut out = std::io::stdout().lock();
    let _ = out
        .write_all(view::frame(data, rows, cols).as_bytes())
        .and_then(|()| out.flush());
}

/// Waits for typing, a focus report or a new size.
fn wait(wake: RawFd, limit: Duration) -> (bool, bool) {
    let ready = |fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let mut fds = [ready(0), ready(wake)];
    let mut buffer = [0u8; 256];
    let (mut focused, mut resized) = (false, false);
    // SAFETY: two valid entries, and reads into a buffer of the given length.
    unsafe {
        if libc::poll(fds.as_mut_ptr(), 2, limit.as_millis() as i32 + 1) <= 0 {
            return (false, false);
        }
        if fds[0].revents != 0 {
            let n = libc::read(0, buffer.as_mut_ptr().cast(), buffer.len());
            if n <= 0 {
                // The terminal is gone.
                std::process::exit(0);
            }
            focused = buffer[..n as usize].windows(3).any(|w| w == b"\x1b[I");
        }
        if fds[1].revents != 0 {
            while libc::read(wake, buffer.as_mut_ptr().cast(), buffer.len()) > 0 {}
            resized = true;
        }
    }
    (focused, resized)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(shell_pid), Some(shell_tty)) = (
        args.first().and_then(|p| p.parse::<i32>().ok()),
        args.get(1),
    ) else {
        eprintln!("usage: yzkr-header SHELL_PID SHELL_TTY [READY_FILE]");
        std::process::exit(2);
    };
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let home = var("HOME").unwrap_or_default();
    let terminal = var("YZKR_TERMINAL").map_or_else(
        || {
            // terminal/lines/target/release/yzkr-header
            let exe = std::env::current_exe().unwrap_or_default();
            exe.ancestors()
                .nth(4)
                .map(PathBuf::from)
                .unwrap_or_default()
        },
        PathBuf::from,
    );
    // Ghostty starts the header with the system PATH only; np and what kaika
    // calls are in Homebrew's.
    let path = format!("/opt/homebrew/bin:{}", var("PATH").unwrap_or_default());
    // SAFETY: no other thread runs yet.
    unsafe { std::env::set_var("PATH", path) };
    let kaika = [
        terminal.join("../bin/kaika"),
        PathBuf::from(&home).join("YZKR/bin/kaika"),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .unwrap_or_else(|| "kaika".into());
    let cache = var("YZKR_CACHE").map_or_else(
        || PathBuf::from(&home).join("Library/Caches/yzkr-terminal"),
        PathBuf::from,
    );
    let status = Status::new(
        cache,
        kaika,
        var("KAIKA_HOME").map_or_else(|| PathBuf::from(&home).join(".kaika"), PathBuf::from),
    );
    // SAFETY: ttyname returns a string that is copied at once.
    let own_tty = unsafe {
        let name = libc::ttyname(0);
        if name.is_null() {
            eprintln!("yzkr-header: not run in a terminal");
            std::process::exit(1);
        }
        CStr::from_ptr(name).to_string_lossy().into_owned()
    };
    let ghostty = Ghostty {
        script: terminal.join("ghostty.js"),
        tty: own_tty,
    };
    // Open without taking it over: it only tells the shell's height.
    let shell = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOCTTY)
        .open(shell_tty)
        .ok();

    let wake = watch_size();
    quiet_input();
    // 1004 reports when the header gets focus.
    print!("\x1b[?1004h");
    let mut data = view::Data {
        system: format!(
            "macOS {} · zsh · {}",
            sys::macos_version(),
            if cfg!(target_arch = "aarch64") {
                "Apple silicon"
            } else {
                "Intel"
            }
        ),
        ..view::Data::default()
    };
    let mut sampler = Sampler::new(&home);
    status.refresh();
    data.sessions = claude::sessions(&sampler.sessions, sys::alive);
    data.memory = (sys::memory_used(sampler.host), sys::memory_total());
    data.disk_free = sys::disk_free(&sampler.home);
    data.processes = sys::pids().len();
    data.uptime = now() - sampler.boot;
    update(&mut data, &status);
    draw(&data);

    // session.zsh sizes the split; wait until it is done.
    if let Some(ready) = args.get(2).map(PathBuf::from) {
        for _ in 0..150 {
            if ready.exists() {
                break;
            }
            sleep(Duration::from_millis(20));
        }
        let _ = std::fs::remove_file(ready);
    }
    ghostty.fit(shell.as_ref());
    let mut settled = size(0).0;
    draw(&data);

    // The first reading comes early so the graphs start moving at once.
    let mut tick = Instant::now() + Duration::from_millis(250);
    let mut refit: Option<Instant> = None;
    while sys::alive(shell_pid) {
        if Instant::now() >= tick {
            // Ticks follow the clock's seconds.
            let past = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.subsec_millis());
            tick = Instant::now() + Duration::from_millis(u64::from(1000 - past.min(999)));
            sampler.sample(&mut data);
            status.refresh();
            update(&mut data, &status);
            draw(&data);
        }
        let until = refit.map_or(tick, |r| r.min(tick));
        let (focused, resized) = wait(wake, until.saturating_duration_since(Instant::now()));
        if focused {
            ghostty.give_back();
        }
        if resized {
            draw(&data);
            // A moved divider or resized window: act once it has stopped changing.
            refit = Some(Instant::now() + Duration::from_millis(300));
        }
        if refit.is_some_and(|r| Instant::now() >= r) {
            refit = None;
            if size(0).0 != settled {
                ghostty.fit(shell.as_ref());
                settled = size(0).0;
                draw(&data);
            }
        }
    }
    // The shell is gone. Ghostty would keep this split open, so ask for it to close.
    let _ = ghostty.command("close", None).status();
}
