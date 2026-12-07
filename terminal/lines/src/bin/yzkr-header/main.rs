//! The pinned header, a Ghostty split above the shell: a live view of the Mac.
//! Driven by macOS `kqueue` for instant state updates, smooth 3 Hz sparklines,
//! and flicker-free line-diffed rendering. Keeps its height and never keeps the keyboard.
//!
//!   yzkr-header SHELL_PID SHELL_TTY [READY_FILE]

mod claude;
mod events;
mod status;
mod sys;
mod view;

use claude::SessionCache;
use events::Events;
use status::{KaikaFile, Kind, Status};
use std::collections::{HashMap, VecDeque};
use std::ffi::{CStr, CString};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SECOND: Duration = Duration::from_secs(1);
const FAST_TICK: Duration = Duration::from_millis(333);
const BUSIEST_EVERY: Duration = Duration::from_secs(3);
const DISK_EVERY: Duration = Duration::from_secs(15);
const DIR_RETRY_EVERY: Duration = Duration::from_secs(10);
const REFIT_DEBOUNCE: Duration = Duration::from_millis(300);
const ROUTE_DEBOUNCE: Duration = Duration::from_millis(150);
/// Gentle EMA factor for 3 Hz sparkline smoothing (0 < alpha <= 1).
const EMA_ALPHA: f64 = 0.45;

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
    giving_back: Arc<AtomicBool>,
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
    /// Guarded so rapid focus events never pile up `osascript` threads.
    fn give_back(&self) {
        if self.giving_back.swap(true, Ordering::AcqRel) {
            return;
        }
        let flag = self.giving_back.clone();
        match self.command("do", Some("goto_split:down")).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                    flag.store(false, Ordering::Release);
                });
            }
            Err(_) => {
                flag.store(false, Ordering::Release);
            }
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

fn next_second() -> Instant {
    let past = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_millis());
    Instant::now() + Duration::from_millis(u64::from(1000 - past.min(999)))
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

fn ema(prev: Option<f64>, raw: f64) -> f64 {
    match prev {
        Some(p) => p + EMA_ALPHA * (raw - p),
        None => raw,
    }
}

/// The readings that are compared with the ones before, split across fast (Mach-only)
/// and slow (process table / disk) cadences.
struct Sampler {
    host: libc::host_t,
    mem_total: u64,
    page_size: u64,
    timebase_scale: f64,
    home: CString,
    sessions: SessionCache,
    boot: i64,
    fast_at: Instant,
    cores: Vec<sys::Ticks>,
    smoothed_cores: Vec<f64>,
    smoothed_cpu: Option<f64>,
    network: HashMap<String, (u32, u32)>,
    smoothed_down: Option<f64>,
    smoothed_up: Option<f64>,
    pids_buf: Vec<i32>,
    times: HashMap<i32, u64>,
    times_at: Instant,
    disk_at: Instant,
}

impl Sampler {
    fn new(home: &str) -> Self {
        let host = sys::host();
        let mem_total = sys::memory_total();
        let page_size = sys::page_size();
        let timebase_scale = sys::timebase_scale();
        let mut pids_buf = Vec::new();
        sys::fill_pids(&mut pids_buf);
        let times = sys::process_times(&pids_buf, timebase_scale);
        let now_inst = Instant::now();
        Sampler {
            host,
            mem_total,
            page_size,
            timebase_scale,
            home: CString::new(home).unwrap_or_default(),
            sessions: SessionCache::new(PathBuf::from(home).join(".claude/sessions")),
            boot: sys::boot_time(),
            fast_at: now_inst,
            cores: sys::cores(host),
            smoothed_cores: Vec::new(),
            smoothed_cpu: None,
            network: sys::network(),
            smoothed_down: None,
            smoothed_up: None,
            pids_buf,
            times,
            times_at: now_inst,
            disk_at: now_inst,
        }
    }

    fn seed(&mut self, data: &mut view::Data) {
        data.sessions = self.sessions.sessions(true, sys::alive);
        data.memory = (sys::memory_used(self.host, self.page_size), self.mem_total);
        data.disk_free = sys::disk_free(&self.home);
        data.processes = self.pids_buf.len();
        data.uptime = now() - self.boot;
    }

    /// Cheap Mach-only readings (~333 ms): CPU, per-core load, network, and RAM.
    fn sample_fast(&mut self, data: &mut view::Data) {
        let seconds = self.fast_at.elapsed().as_secs_f64().max(0.05);
        self.fast_at = Instant::now();

        let cores = sys::cores(self.host);
        let raw_cores = sys::load(&self.cores, &cores);
        self.cores = cores;
        if self.smoothed_cores.len() != raw_cores.len() {
            self.smoothed_cores = raw_cores;
        } else {
            for (s, raw) in self.smoothed_cores.iter_mut().zip(raw_cores) {
                *s = ema(Some(*s), raw);
            }
        }
        data.cores = self.smoothed_cores.clone();
        let raw_cpu = data.cores.iter().sum::<f64>() / data.cores.len().max(1) as f64;
        let cpu = ema(self.smoothed_cpu, raw_cpu);
        self.smoothed_cpu = Some(cpu);
        push(&mut data.cpu, cpu);

        let network = sys::network();
        let (down, up) = sys::traffic(&self.network, &network);
        self.network = network;
        let down_rate = ema(self.smoothed_down, down as f64 / seconds);
        let up_rate = ema(self.smoothed_up, up as f64 / seconds);
        self.smoothed_down = Some(down_rate);
        self.smoothed_up = Some(up_rate);
        push(&mut data.down, down_rate);
        push(&mut data.up, up_rate);

        data.memory = (sys::memory_used(self.host, self.page_size), self.mem_total);
    }

    /// Slower readings: Claude sessions (1 s / event), top-CPU processes (3 s), disk free (15 s).
    fn sample_slow(&mut self, data: &mut view::Data, force_claude_scan: bool) {
        let since_times = self.times_at.elapsed();
        if since_times >= BUSIEST_EVERY || (data.busiest.is_empty() && since_times >= SECOND) {
            sys::fill_pids(&mut self.pids_buf);
            data.processes = self.pids_buf.len();
            let times = sys::process_times(&self.pids_buf, self.timebase_scale);
            data.busiest = sys::busiest(&self.times, &times, since_times.as_secs_f64(), 3);
            self.times = times;
            self.times_at = Instant::now();
        }
        if self.disk_at.elapsed() >= DISK_EVERY {
            data.disk_free = sys::disk_free(&self.home);
            self.disk_at = Instant::now();
        }
        data.sessions = self.sessions.sessions(force_claude_scan, sys::alive);
    }

    fn refresh_claude(&mut self, data: &mut view::Data, force_scan: bool) {
        data.sessions = self.sessions.sessions(force_scan, sys::alive);
    }
}

fn update_clock(data: &mut view::Data, boot: i64) {
    data.now = now();
    data.clock = clock(data.now);
    data.phase = data.now as u64;
    data.uptime = data.now - boot;
}

fn update_status(data: &mut view::Data, status: &mut Status) {
    data.np = status.value(Kind::Np);
    data.vpn = status.value(Kind::Vpn);
    data.apps = status.value(Kind::Apps);
    data.power = status.value(Kind::Power);
}

fn draw(screen: &mut view::Screen, data: &view::Data) {
    let (rows, cols) = size(0);
    let diff = screen.draw(data, rows, cols);
    if diff.is_empty() {
        return;
    }
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(diff.as_bytes()).and_then(|()| out.flush());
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
    // Ghostty starts the header with the system PATH only; np is in Homebrew's.
    let path = format!("/opt/homebrew/bin:{}", var("PATH").unwrap_or_default());
    // SAFETY: no other thread runs yet.
    unsafe { std::env::set_var("PATH", path) };
    let cache = var("YZKR_CACHE").map_or_else(
        || PathBuf::from(&home).join("Library/Caches/yzkr-terminal"),
        PathBuf::from,
    );
    let _ = std::fs::create_dir_all(&cache);
    let kaika_home =
        var("KAIKA_HOME").map_or_else(|| PathBuf::from(&home).join(".kaika"), PathBuf::from);
    let sessions_dir = PathBuf::from(&home).join(".claude/sessions");
    let mut kaika = KaikaFile::new(kaika_home.join("status.json"));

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
        giving_back: Arc::default(),
    };
    // Open without taking it over: it only tells the shell's height.
    let shell = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOCTTY)
        .open(shell_tty)
        .ok();

    let mut events = match Events::new(shell_pid, true, kaika_home, sessions_dir, cache.clone()) {
        Ok(e) => e,
        Err(err) => {
            eprintln!("yzkr-header: kqueue setup failed: {err}");
            std::process::exit(1);
        }
    };
    let mut status = Status::new(
        cache,
        Some(events.worker_wake_fd()),
        events.has_route_events(),
        events.has_power_events(),
    );

    quiet_input();
    // 1004 reports when the header gets focus.
    print!("\x1b[?1004h");
    let mut screen = view::Screen::default();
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
    sampler.seed(&mut data);
    update_clock(&mut data, sampler.boot);
    update_status(&mut data, &mut status);
    data.kaika = kaika.read();
    draw(&mut screen, &data);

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
    draw(&mut screen, &data);

    // First fast reading comes early so sparklines start moving right away.
    let mut fast_tick = Instant::now() + Duration::from_millis(200);
    let mut sec_tick = next_second();
    let mut dir_retry = Instant::now() + DIR_RETRY_EVERY;
    let mut refit: Option<Instant> = None;
    let mut vpn_debounce: Option<Instant> = None;

    while !events.shell_exited() {
        let now_inst = Instant::now();
        let mut dirty = false;

        if now_inst >= fast_tick {
            sampler.sample_fast(&mut data);
            fast_tick = Instant::now() + FAST_TICK;
            dirty = true;
        }
        if now_inst >= sec_tick {
            if !sys::alive(shell_pid) {
                break;
            }
            update_clock(&mut data, sampler.boot);
            sampler.sample_slow(&mut data, false);
            status.refresh();
            update_status(&mut data, &mut status);
            data.kaika = kaika.read();
            sec_tick = next_second();
            dirty = true;
        }
        if now_inst >= dir_retry {
            events.ensure_dirs();
            dir_retry = Instant::now() + DIR_RETRY_EVERY;
        }
        if vpn_debounce.is_some_and(|t| now_inst >= t) {
            vpn_debounce = None;
            status.trigger(Kind::Vpn);
        }
        if refit.is_some_and(|t| now_inst >= t) {
            refit = None;
            let have = size(0).0;
            let shell_rows = shell
                .as_ref()
                .map_or(u16::MAX / 2, |f| size(f.as_raw_fd()).0);
            if have != Ghostty::wanted(have, shell_rows) {
                ghostty.fit(shell.as_ref());
                dirty = true;
            }
        }
        if dirty {
            draw(&mut screen, &data);
        }

        let mut until = fast_tick.min(sec_tick).min(dir_retry);
        if let Some(t) = refit {
            until = until.min(t);
        }
        if let Some(t) = vpn_debounce {
            until = until.min(t);
        }

        let batch = events.wait(until.saturating_duration_since(Instant::now()));
        if batch.exit {
            break;
        }
        if batch.focused {
            ghostty.give_back();
        }
        let mut immediate_redraw = false;
        if batch.resized {
            immediate_redraw = true;
            // A moved divider or resized window: act once it has stopped changing.
            refit = Some(Instant::now() + REFIT_DEBOUNCE);
        }
        if batch.kaika_changed {
            data.kaika = kaika.read();
            immediate_redraw = true;
        }
        if batch.claude_changed {
            sampler.refresh_claude(&mut data, true);
            immediate_redraw = true;
        }
        if batch.cache_changed {
            status.refresh();
            update_status(&mut data, &mut status);
            immediate_redraw = true;
        }
        if batch.worker_done {
            update_status(&mut data, &mut status);
            immediate_redraw = true;
        }
        if batch.power_changed {
            status.trigger(Kind::Power);
        }
        if batch.route_changed {
            vpn_debounce = Some(Instant::now() + ROUTE_DEBOUNCE);
        }
        if immediate_redraw {
            draw(&mut screen, &data);
        }
    }
    // The shell is gone. Ghostty would keep this split open, so ask for it to close.
    let _ = ghostty.command("close", None).status();
}
