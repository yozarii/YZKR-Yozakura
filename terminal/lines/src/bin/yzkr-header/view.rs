//! Draws one frame of the header.

use crate::claude::{Session, State};
use crate::status::Kaika;
use std::collections::VecDeque;
use std::fmt::Write;

/// Lines of the full header, and of the compact one for lower windows.
pub const FULL: u16 = 11;
pub const COMPACT: u16 = 8;
pub const TITLE: u16 = 2;
/// Readings kept for each graph.
pub const HISTORY: usize = 40;

type Rgb = (u8, u8, u8);
const PINK: Rgb = (0xff, 0x4f, 0xa3);
const YELLOW: Rgb = (0xff, 0xe6, 0x80);
const PURPLE: Rgb = (0xb5, 0x8c, 0xff);
const ORANGE: Rgb = (0xff, 0xa4, 0x5c);
const TEXT: Rgb = (0xf2, 0xdc, 0xff);
const MUTED: Rgb = (0x9c, 0x85, 0xb8);
const CYAN: Rgb = (0x7a, 0xd7, 0xff);

#[derive(Default)]
pub struct Data {
    pub clock: String,
    pub system: String,
    pub now: i64,
    pub uptime: i64,
    pub phase: u64,
    pub np: Option<String>,
    pub kaika: Option<Kaika>,
    pub vpn: Option<String>,
    pub apps: Option<String>,
    pub power: Option<String>,
    pub processes: usize,
    pub disk_free: u64,
    pub memory: (u64, u64),
    pub cores: Vec<f64>,
    pub cpu: VecDeque<f64>,
    pub down: VecDeque<f64>,
    pub up: VecDeque<f64>,
    pub busiest: Vec<(String, f64)>,
    pub sessions: Vec<Session>,
}

/// A line made of colored pieces that knows how wide it is.
#[derive(Default)]
struct Line {
    out: String,
    width: usize,
}

impl Line {
    fn add(&mut self, color: Rgb, text: &str) -> &mut Self {
        let (r, g, b) = color;
        let _ = write!(self.out, "\x1b[38;2;{r};{g};{b}m{text}");
        self.width += text.chars().count();
        self
    }

    /// Adds bold colored text without counting ANSI escape bytes in `self.width`.
    fn bold(&mut self, color: Rgb, text: &str) -> &mut Self {
        let (r, g, b) = color;
        let _ = write!(self.out, "\x1b[1;38;2;{r};{g};{b}m{text}\x1b[22m");
        self.width += text.chars().count();
        self
    }

    /// Fills with spaces up to `column`.
    fn to(&mut self, column: usize) -> &mut Self {
        if column > self.width {
            let _ = write!(self.out, "{:1$}", "", column - self.width);
            self.width = column;
        }
        self
    }

    fn label(&mut self, label: &str) -> &mut Self {
        self.add(PINK, &format!("{label:<9}"))
    }
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let m = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// A striped sun `rows` lines high and twice as wide. The stripes sink as
/// `phase` counts up.
fn sun(rows: u16, phase: u64) -> Vec<Line> {
    let size = i64::from(rows) * 2;
    let radius = size as f64 / 2.0;
    let filled = |x: i64, y: i64| {
        let (dx, dy) = (x as f64 + 0.5 - radius, y as f64 + 0.5 - radius);
        let step = (y - phase as i64).rem_euclid(4);
        let gap = y >= size / 2 && step < if y >= size * 3 / 4 { 2 } else { 1 };
        dx * dx + dy * dy <= radius * radius && !gap
    };
    (0..i64::from(rows))
        .map(|row| {
            let t = row as f64 / f64::from(rows.max(2) - 1) * 3.0;
            let color = match t {
                t if t < 1.0 => mix(YELLOW, ORANGE, t),
                t if t < 2.0 => mix(ORANGE, PINK, t - 1.0),
                t => mix(PINK, PURPLE, t - 2.0),
            };
            let cells: String = (0..size)
                .map(|x| match (filled(x, row * 2), filled(x, row * 2 + 1)) {
                    (true, true) => '█',
                    (true, false) => '▀',
                    (false, true) => '▄',
                    (false, false) => ' ',
                })
                .collect();
            let mut line = Line::default();
            line.add(color, &cells);
            line
        })
        .collect()
}

fn bar(share: f64) -> char {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    BARS[((share.clamp(0.0, 1.0) * 7.0).round()) as usize]
}

/// The newest readings at the right, `width` wide, scaled to `top`.
fn graph(values: &VecDeque<f64>, top: f64, width: usize) -> String {
    let shown = values.len().min(width);
    let mut out = " ".repeat(width - shown);
    out.extend(
        values
            .iter()
            .skip(values.len() - shown)
            .map(|v| bar(v / top)),
    );
    out
}

fn bytes(n: f64) -> String {
    match n {
        n if n >= 1e9 => format!("{:.1} GB", n / 1e9),
        n if n >= 1e6 => format!("{:.1} MB", n / 1e6),
        n => format!("{:.0} KB", n / 1e3),
    }
}

pub fn age(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m {:02}s", s / 60, s % 60),
        s if s < 86400 => format!("{}h {:02}m", s / 3600, s % 3600 / 60),
        s => format!("{}d {}h", s / 86400, s % 86400 / 3600),
    }
}

fn clip(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        text.to_owned()
    } else {
        text.chars()
            .take(width.saturating_sub(1))
            .chain(['…'])
            .collect()
    }
}

fn title(line: &mut Line, data: &Data, column: usize, cols: usize) {
    line.to(column)
        .bold(PINK, "YZKR / / home base")
        .add(YELLOW, "     ●     ")
        .add(PURPLE, "おかえり");
    // The greeting is twice as wide as it has characters.
    line.width += 4;
    let end = cols.saturating_sub(data.clock.chars().count() + 1);
    line.to(end.max(line.width + 2)).bold(YELLOW, &data.clock);
}

fn status(line: &mut Line, label: &str, value: Option<&str>, color: Rgb, max_width: usize) {
    line.label(label);
    match value {
        Some(v) => line.add(color, &clip(v, max_width)),
        None => line.add(MUTED, "—"),
    };
}

/// "2 outdated · 0 to adopt · 41 apps".
fn kaika(line: &mut Line, data: &Data, max_width: usize) {
    let Some(k) = &data.kaika else {
        // Without the watching job there is nothing to read.
        status(
            line,
            "kaika",
            Some("— (kaika schedule on)"),
            MUTED,
            max_width,
        );
        return;
    };
    let outdated = match k.outdated.as_deref().map(<[_]>::len) {
        None => "checking".to_owned(),
        Some(0) => "up to date".to_owned(),
        Some(n) => format!("{n} outdated"),
    };
    let waiting = k.outdated.as_ref().map_or(0, Vec::len) + k.to_adopt.len();
    let color = if waiting > 0 { ORANGE } else { TEXT };
    let value = format!(
        "{outdated} · {} to adopt · {} apps",
        k.to_adopt.len(),
        k.apps
    );
    status(line, "kaika", Some(&value), color, max_width);
}

/// Which packages those are: ↑ has an upgrade, + waits to be adopted.
fn kaika_names(line: &mut Line, data: &Data, width: usize) {
    let Some(k) = &data.kaika else {
        return;
    };
    let mut parts = Vec::new();
    for (mark, names) in [
        ("↑", k.outdated.as_deref().unwrap_or_default()),
        ("+", k.to_adopt.as_slice()),
    ] {
        if !names.is_empty() {
            parts.push(format!("{mark} {}", names.join(", ")));
        }
    }
    if !parts.is_empty() {
        line.add(ORANGE, &clip(&parts.join("  "), width));
    }
}

fn vpn(line: &mut Line, data: &Data, max_width: usize) {
    let color = if data.vpn.as_deref() == Some("connected") {
        CYAN
    } else {
        ORANGE
    };
    status(line, "vpn", data.vpn.as_deref(), color, max_width);
}

fn session(line: &mut Line, s: &Session, now: i64, room: usize) {
    let (color, word) = match s.state {
        State::NeedsYou => (YELLOW, "needs you"),
        State::Working => (CYAN, "working"),
        State::Idle => (MUTED, "idle"),
    };
    // The working dot pulses with the sun.
    let dot = if s.state == State::Working && now % 2 == 1 {
        "○"
    } else {
        "●"
    };
    line.add(color, &format!("{dot} {word:<11}"));
    if s.title.is_empty() {
        let name = if s.folder.is_empty() {
            "session"
        } else {
            &s.folder
        };
        line.add(TEXT, &clip(name, room.saturating_sub(24).clamp(12, 60)));
    } else {
        line.add(TEXT, &clip(&s.title, room.saturating_sub(40).clamp(12, 60)));
        if !s.folder.is_empty() && s.folder != s.title {
            line.add(PURPLE, &format!("  {}", clip(&s.folder, 18)));
        }
    }
    line.add(MUTED, &format!(" · {}", age(now - s.since)));
}

fn cpu_now(data: &Data) -> String {
    format!("{:>3.0}%", data.cpu.back().copied().unwrap_or(0.0) * 100.0)
}

fn memory(data: &Data) -> String {
    let gib = |n: u64| n as f64 / f64::from(1 << 30);
    format!("{:.1} of {:.0} GB", gib(data.memory.0), gib(data.memory.1))
}

fn full(data: &Data, cols: usize) -> Vec<Line> {
    const SUN: u16 = 9;
    const LEFT: usize = 22;
    let right: usize = if cols < 120 { 62 } else { 68 };
    let show_right = cols >= right + 38;
    let left_max = if show_right {
        right.saturating_sub(LEFT + 9 + 2)
    } else {
        cols.saturating_sub(LEFT + 9 + 1)
    };

    let mut lines: Vec<Line> = (0..FULL).map(|_| Line::default()).collect();
    for (i, mut part) in sun(SUN, data.phase).into_iter().enumerate() {
        part.out.insert(0, ' ');
        part.width += 1;
        lines[i + 2] = part;
    }
    title(&mut lines[1], data, LEFT, cols);
    let sys_text = format!("{} · up {}", data.system, age_short(data.uptime));
    lines[2]
        .to(LEFT)
        .add(PURPLE, &clip(&sys_text, cols.saturating_sub(LEFT + 1)));

    status(lines[3].to(LEFT), "np", data.np.as_deref(), TEXT, left_max);
    kaika(lines[4].to(LEFT), data, left_max);
    kaika_names(lines[5].to(LEFT + 9), data, left_max);
    vpn(lines[6].to(LEFT), data, left_max);
    let running = format!(
        "{} apps · {} procs",
        data.apps.as_deref().unwrap_or("—"),
        data.processes
    );
    status(lines[7].to(LEFT), "running", Some(&running), TEXT, left_max);
    let disk = format!("{} free", bytes(data.disk_free as f64));
    let power = match &data.power {
        Some(power) => format!("{power} · {disk}"),
        None => disk,
    };
    status(lines[8].to(LEFT), "power", Some(&power), TEXT, left_max);

    if show_right {
        let width = cols.saturating_sub(right + 9 + 18).clamp(10, HISTORY);
        lines[3]
            .to(right)
            .label("cpu")
            .add(CYAN, &graph(&data.cpu, 1.0, width))
            .add(TEXT, &format!(" {}", cpu_now(data)));
        let cores: String = data.cores.iter().map(|c| bar(*c)).collect();
        lines[4]
            .to(right)
            .label("cores")
            .add(PURPLE, &clip(&cores, width));
        let share = data.memory.0 as f64 / data.memory.1.max(1) as f64;
        let used = (share * width as f64).round() as usize;
        lines[5]
            .to(right)
            .label("memory")
            .add(PINK, &"█".repeat(used.min(width)))
            .add(MUTED, &"░".repeat(width.saturating_sub(used)))
            .add(TEXT, &format!(" {}", memory(data)));
        for (row, label, values, color) in
            [(6, "down", &data.down, ORANGE), (7, "up", &data.up, YELLOW)]
        {
            // Quiet traffic stays flat: the scale never drops below 100 KB/s.
            let top = values.iter().copied().fold(1e5, f64::max);
            lines[row]
                .to(right)
                .label(label)
                .add(color, &graph(values, top, width))
                .add(
                    TEXT,
                    &format!(" {}/s", bytes(values.back().copied().unwrap_or(0.0))),
                );
        }
        lines[8].to(right).label("busiest");
        for (name, share) in &data.busiest {
            let part = format!("{} {:.0}%   ", clip(name, 18), share * 100.0);
            if lines[8].width + part.chars().count() < cols {
                lines[8].add(TEXT, &part);
            }
        }
    }

    lines[9].to(LEFT).label("claude");
    if data.sessions.is_empty() {
        lines[9].add(MUTED, "no sessions");
    }
    // How many more there are goes under the label, left of the second session.
    if data.sessions.len() > 2 {
        let more = format!("+{} more", data.sessions.len() - 2);
        lines[10].to(LEFT).add(MUTED, &more);
    }
    for (i, s) in data.sessions.iter().take(2).enumerate() {
        session(
            lines[9 + i].to(LEFT + 9),
            s,
            data.now,
            cols.saturating_sub(LEFT + 9),
        );
    }
    lines
}

fn compact(data: &Data, cols: usize) -> Vec<Line> {
    const LEFT: usize = 17;
    let val_max = cols.saturating_sub(LEFT + 9 + 1);
    let mut lines: Vec<Line> = (0..COMPACT).map(|_| Line::default()).collect();
    for (i, mut part) in sun(6, data.phase).into_iter().enumerate() {
        part.out.insert(0, ' ');
        part.width += 1;
        lines[i + 1] = part;
    }
    title(&mut lines[1], data, LEFT, cols);
    status(lines[2].to(LEFT), "np", data.np.as_deref(), TEXT, val_max);
    kaika(lines[3].to(LEFT), data, val_max);
    vpn(lines[4].to(LEFT), data, val_max);
    let graph_width = cols.saturating_sub(LEFT + 9 + 24).clamp(8, 20);
    lines[5]
        .to(LEFT)
        .label("cpu")
        .add(CYAN, &graph(&data.cpu, 1.0, graph_width))
        .add(TEXT, &format!(" {}   {}", cpu_now(data), memory(data)));
    lines[6].to(LEFT).label("claude");
    match data.sessions.first() {
        Some(s) => session(&mut lines[6], s, data.now, cols.saturating_sub(LEFT + 9)),
        None => {
            lines[6].add(MUTED, "no sessions");
        }
    }
    lines
}

fn age_short(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86400 => format!("{}h {}m", s / 3600, s % 3600 / 60),
        s => format!("{}d {}h", s / 86400, s % 86400 / 3600),
    }
}

fn render_lines(data: &Data, rows: u16, cols: u16) -> Vec<String> {
    let cols = usize::from(cols);
    let lines = if rows >= FULL {
        full(data, cols)
    } else if rows >= COMPACT - 1 {
        compact(data, cols)
    } else {
        let mut line = Line::default();
        title(&mut line, data, 1, cols);
        vec![line]
    };
    let shown = lines.len().min(usize::from(rows));
    lines.into_iter().take(shown).map(|l| l.out).collect()
}

/// Remembers the previously drawn lines so unchanged rows are skipped.
#[derive(Default)]
pub struct Screen {
    rows: u16,
    cols: u16,
    lines: Vec<String>,
}

impl Screen {
    /// Emits a flicker-free DEC-synchronized update: a full redraw on the first
    /// call or whenever dimensions change, otherwise line-level diffs only.
    pub fn draw(&mut self, data: &Data, rows: u16, cols: u16) -> String {
        let next = render_lines(data, rows, cols);
        let full_redraw = self.rows != rows || self.cols != cols || self.lines.len() != next.len();
        if !full_redraw && self.lines == next {
            return String::new();
        }
        // Synchronized output, cursor and wrap off.
        let mut out = String::from("\x1b[?2026h\x1b[?25l\x1b[?7l");
        if full_redraw {
            out.push_str("\x1b[3J\x1b[H");
            for (i, line) in next.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(line);
                out.push_str("\x1b[0m\x1b[K");
            }
            out.push_str("\x1b[J");
        } else {
            for (i, (prev, cur)) in self.lines.iter().zip(&next).enumerate() {
                if prev != cur {
                    let _ = write!(out, "\x1b[{};1H{cur}\x1b[0m\x1b[K", i + 1);
                }
            }
        }
        out.push_str("\x1b[?2026l");
        self.rows = rows;
        self.cols = cols;
        self.lines = next;
        out
    }
}

/// The whole frame for a header of this size, ready to write in one go.
#[cfg(test)]
pub fn frame(data: &Data, rows: u16, cols: u16) -> String {
    Screen::default().draw(data, rows, cols)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> Data {
        Data {
            clock: "9:41:00 PM".into(),
            np: Some("unlocked".into()),
            kaika: Some(Kaika {
                apps: 41,
                outdated: Some(vec!["one".into(), "two".into()]),
                to_adopt: vec!["Three".into()],
            }),
            cpu: VecDeque::from([0.5; 3]),
            sessions: (0..5)
                .map(|_| Session {
                    state: State::Working,
                    title: "A title".into(),
                    folder: "YZKR".into(),
                    since: 0,
                })
                .collect(),
            ..Data::default()
        }
    }

    #[test]
    fn every_size_fits_its_height() {
        for rows in 1..=20 {
            for cols in [20, 80, 167] {
                let out = frame(&data(), rows, cols);
                assert!(
                    out.matches('\n').count() < usize::from(rows),
                    "{rows}x{cols}"
                );
            }
        }
        let full = frame(&data(), FULL, 167);
        assert!(full.contains("2 outdated · 1 to adopt · 41 apps"));
        assert!(full.contains("↑ one, two  + Three"));
        // The count of further sessions comes before the second one.
        let last = full.lines().last().unwrap();
        assert!(last.find("+3 more").unwrap() < last.find("A title").unwrap());
        assert!(frame(&data(), COMPACT, 167).contains("unlocked"));
    }

    #[test]
    fn graphs_and_ages() {
        assert_eq!(graph(&VecDeque::from([0.0, 1.0]), 1.0, 3), " ▁█");
        assert_eq!(age(75), "1m 15s");
        assert_eq!(bytes(2.5e6), "2.5 MB");
    }

    fn strip_ansi(s: &str) -> String {
        let mut out = String::new();
        let mut chars = s.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                for ch in chars.by_ref() {
                    if ('@'..='~').contains(&ch) {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn title_clock_is_right_aligned_without_ansi_width_shift() {
        let d = data();
        let cols = 152;
        let mut line = Line::default();
        title(&mut line, &d, 22, cols);
        // Clock should end at column `cols - 1` (1 space of right margin).
        assert_eq!(line.width, cols - 1);
    }

    #[test]
    fn empty_session_title_does_not_duplicate_folder() {
        let s = Session {
            state: State::Working,
            title: String::new(),
            folder: "YZKR".into(),
            since: 0,
        };
        let mut line = Line::default();
        session(&mut line, &s, 10, 80);
        let plain = strip_ansi(&line.out);
        assert_eq!(plain.matches("YZKR").count(), 1, "{plain:?}");
    }

    #[test]
    fn left_column_clips_cleanly_before_right_column() {
        let mut d = data();
        d.power = Some("100% · plugged in · super long status text".into());
        d.np = Some("very long unexpected status string that must clip".into());
        for (cols, expected_right) in [(110, 62), (152, 68)] {
            let lines = full(&d, cols);
            for (row, label) in [
                (3, "cpu"),
                (4, "cores"),
                (5, "memory"),
                (6, "down"),
                (7, "up"),
                (8, "busiest"),
            ] {
                let plain = strip_ansi(&lines[row].out);
                let col = plain.find(label).expect(label);
                assert_eq!(
                    plain[..col].chars().count(),
                    expected_right,
                    "row {row} ({label}) at {cols} cols shifted: {plain:?}"
                );
            }
        }
    }

    #[test]
    fn screen_diffs_changed_lines_only() {
        let mut d = data();
        let mut screen = Screen::default();
        let first = screen.draw(&d, FULL, 152);
        assert!(first.contains("\x1b[?2026h"));
        assert!(first.contains("\x1b[3J\x1b[H"));
        assert!(first.ends_with("\x1b[?2026l"));

        // Identical frame emits nothing.
        assert!(screen.draw(&d, FULL, 152).is_empty());

        // Changing only the clock updates only row 2 (1-based).
        d.clock = "9:41:01 PM".into();
        let diff = screen.draw(&d, FULL, 152);
        assert!(diff.starts_with("\x1b[?2026h"));
        assert!(!diff.contains("\x1b[3J"));
        assert!(diff.contains("\x1b[2;1H"));
        assert!(!diff.contains("\x1b[4;1H"));

        // Resize triggers a full redraw.
        let resized = screen.draw(&d, FULL, 120);
        assert!(resized.contains("\x1b[3J\x1b[H"));
    }
}
