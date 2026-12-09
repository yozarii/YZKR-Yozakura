//! Draws one frame of the calm single-column Home Base v3 dashboard header.

use crate::agents::{AgentSession, State};
use crate::status::{Kaika, Miru, Workspace};
use crate::sys::DirCounts;
use std::fmt::Write;

/// Header heights for the three modes: expanded drawer, calm default, and pulse strip.
pub const EXPANDED: u16 = 15;
pub const DEFAULT: u16 = 8;
pub const STRIP: u16 = 2;

const LEFT: usize = 18;
const LABEL_WIDTH: usize = 10;
const HINT: &str = "⌥⌘1·2·3 / H";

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
    pub home: String,
    pub clock: String,
    pub system: String,
    pub now: i64,
    pub uptime: i64,
    pub phase: u64,
    pub np: Option<String>,
    pub kaika: Option<Kaika>,
    pub workspace: Option<Workspace>,
    pub cwd_counts: Option<DirCounts>,
    pub downloads: Option<usize>,
    pub desktop: Option<usize>,
    pub miru: Option<Miru>,
    pub vpn: Option<String>,
    pub apps: Option<String>,
    pub power: Option<String>,
    pub processes: usize,
    pub disk_free: u64,
    pub memory: (u64, u64),
    pub down_rate: f64,
    pub up_rate: f64,
    pub sessions: Vec<AgentSession>,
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

    /// Appends colored text within a remaining character `budget`, clipping cleanly with `…`.
    fn add_clipped(&mut self, color: Rgb, text: &str, budget: &mut usize) -> &mut Self {
        if *budget == 0 || text.is_empty() {
            return self;
        }
        let len = text.chars().count();
        if len <= *budget {
            self.add(color, text);
            *budget -= len;
        } else {
            let clipped = clip(text, *budget);
            let used = clipped.chars().count();
            self.add(color, &clipped);
            *budget = budget.saturating_sub(used);
        }
        self
    }

    fn label(&mut self, label: &str) -> &mut Self {
        self.add(PINK, &format!("{label:<LABEL_WIDTH$}"))
    }
}

fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let m = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// A striped sun `rows` lines high and twice as wide. The stripes sink as `phase` counts up.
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

fn plural<'a>(n: usize, singular: &'a str, plural: &'a str) -> &'a str {
    if n == 1 { singular } else { plural }
}

fn bytes(n: f64) -> String {
    match n {
        n if n >= 1e9 => format!("{:.1} GB", n / 1e9),
        n if n >= 1e6 => format!("{:.1} MB", n / 1e6),
        n => format!("{:.0} KB", n / 1e3),
    }
}

fn age_compact(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86400 => format!("{}h {}m", s / 3600, s % 3600 / 60),
        s => format!("{}d {}h", s / 86400, s % 86400 / 3600),
    }
}

fn age_short(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 3600 => format!("{}m", s / 60),
        s if s < 86400 => format!("{}h {}m", s / 3600, s % 3600 / 60),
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

/// Replaces `$HOME` with `~` and compacts deep middle segments when wider than `max_len`.
fn short_cwd(cwd: &str, home: &str, max_len: usize) -> String {
    let tilde = if !home.is_empty() && cwd == home {
        "~".to_owned()
    } else if !home.is_empty()
        && let Some(rest) = cwd.strip_prefix(home)
        && rest.starts_with('/')
    {
        format!("~{rest}")
    } else {
        cwd.to_owned()
    };
    if tilde.chars().count() <= max_len {
        return tilde;
    }
    let (prefix, tail) = if let Some(rest) = tilde.strip_prefix("~/") {
        ("~/", rest)
    } else if let Some(rest) = tilde.strip_prefix('/') {
        ("/", rest)
    } else {
        ("", tilde.as_str())
    };
    let parts: Vec<&str> = tail.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() > 2 {
        let two = format!(
            "{prefix}…/{}/{}",
            parts[parts.len() - 2],
            parts[parts.len() - 1]
        );
        if two.chars().count() <= max_len {
            return two;
        }
    }
    if parts.len() > 1 {
        let one = format!("{prefix}…/{}", parts[parts.len() - 1]);
        if one.chars().count() <= max_len {
            return one;
        }
    }
    clip(&tilde, max_len)
}

#[derive(Default)]
struct AgentCounts {
    needs_you: usize,
    working: usize,
    idle: usize,
    subagents: usize,
}

fn agent_counts(data: &Data) -> AgentCounts {
    let mut c = AgentCounts::default();
    for s in &data.sessions {
        match s.state {
            State::NeedsYou => c.needs_you += 1,
            State::Working => c.working += 1,
            State::Idle => c.idle += 1,
        }
        c.subagents += s.subagents;
    }
    if let Some(ma) = data.miru.as_ref().and_then(|m| m.agents.as_ref()) {
        c.needs_you = c.needs_you.max(ma.needs_you);
        c.working = c.working.max(ma.working);
        c.idle = c.idle.max(ma.idle);
        c.subagents = c.subagents.max(ma.subagents);
    }
    c
}

fn vpn_display(vpn: Option<&str>) -> (String, Rgb) {
    match vpn {
        Some("connected") => ("vpn connected".into(), CYAN),
        Some("off") => ("vpn disconnected".into(), ORANGE),
        Some(other) => (format!("vpn {other}"), ORANGE),
        None => ("vpn —".into(), MUTED),
    }
}

/// Row 1: `work      ~/YZKR  ·  main (2M ↑1)  ·  7 files, 5 dirs`
fn work_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("work");
    let Some(ws) = &data.workspace else {
        line.add(MUTED, "—");
        return;
    };
    let mut budget = max_width;
    let has_extra = !ws.git_branch.is_empty() || data.cwd_counts.is_some() || ws.last_exit != 0;
    let cwd_cap = if has_extra {
        max_width.saturating_sub(24).clamp(12, 36)
    } else {
        max_width
    };
    line.add_clipped(TEXT, &short_cwd(&ws.cwd, &data.home, cwd_cap), &mut budget);

    if !ws.git_branch.is_empty() {
        let dirty = !ws.git_dirty.is_empty() && ws.git_dirty != "clean";
        let has_ab = !ws.git_ahead_behind.is_empty();
        line.add_clipped(MUTED, "  ·  ", &mut budget);
        line.add_clipped(MUTED, &clip(&ws.git_branch, 22), &mut budget);
        if dirty || has_ab {
            let details = match (dirty, has_ab) {
                (true, true) => format!(" ({} {})", ws.git_dirty, ws.git_ahead_behind),
                (true, false) => format!(" ({})", ws.git_dirty),
                (false, true) => format!(" ({})", ws.git_ahead_behind),
                (false, false) => String::new(),
            };
            line.add_clipped(MUTED, &details, &mut budget);
        }
    }

    if let Some(counts) = data.cwd_counts {
        line.add_clipped(
            MUTED,
            &format!(
                "  ·  {} {}, {} {}",
                counts.files,
                plural(counts.files, "file", "files"),
                counts.dirs,
                plural(counts.dirs, "dir", "dirs"),
            ),
            &mut budget,
        );
    }

    if ws.last_exit != 0 {
        line.add_clipped(MUTED, "  ·  ", &mut budget);
        line.add_clipped(ORANGE, &format!("exit {}", ws.last_exit), &mut budget);
    }
}

fn kaika_inventory_text(k: &Kaika) -> String {
    let mut parts = vec![format!("{} {}", k.apps, plural(k.apps, "app", "apps"))];
    if k.tools > 0 || k.addons > 0 {
        parts.push(format!("{} {}", k.tools, plural(k.tools, "tool", "tools")));
        if k.addons > 0 {
            parts.push(format!(
                "{} {}",
                k.addons,
                plural(k.addons, "addon", "addons")
            ));
        }
    }
    parts.join(", ")
}

/// Row 2: `kaika     2 outdated · 12 to adopt  ·  41 apps, 62 tools`
fn kaika_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("kaika");
    let mut budget = max_width;
    let Some(k) = &data.kaika else {
        line.add_clipped(MUTED, "— (kaika schedule on)", &mut budget);
        return;
    };
    let mut attention = Vec::new();
    if let Some(list) = k.outdated.as_deref()
        && !list.is_empty()
    {
        attention.push(format!("{} outdated", list.len()));
    }
    if !k.to_adopt.is_empty() {
        attention.push(format!("{} to adopt", k.to_adopt.len()));
    }
    if !attention.is_empty() {
        line.add_clipped(ORANGE, &attention.join(" · "), &mut budget);
    } else if k.outdated.is_none() {
        line.add_clipped(MUTED, "checking", &mut budget);
    } else {
        line.add_clipped(MUTED, "up to date", &mut budget);
    }
    line.add_clipped(
        MUTED,
        &format!("  ·  {}", kaika_inventory_text(k)),
        &mut budget,
    );
}

/// Row 3: `agents    ● 1 working  ·  1 idle  ·  2 subagents` (or `no active sessions`).
fn agents_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("agents");
    let mut budget = max_width;
    let c = agent_counts(data);
    if c.needs_you == 0 && c.working == 0 && c.idle == 0 {
        line.add_clipped(MUTED, "no active sessions", &mut budget);
        return;
    }
    let mut shown = false;
    if c.needs_you > 0 {
        line.add_clipped(YELLOW, &format!("● {} needs you", c.needs_you), &mut budget);
        shown = true;
    }
    if c.working > 0 {
        if shown {
            line.add_clipped(MUTED, "  ·  ", &mut budget);
        }
        line.add_clipped(CYAN, &format!("● {} working", c.working), &mut budget);
        shown = true;
    }
    if c.idle > 0 {
        if shown {
            line.add_clipped(MUTED, "  ·  ", &mut budget);
        }
        line.add_clipped(MUTED, &format!("{} idle", c.idle), &mut budget);
        shown = true;
    }
    if c.subagents > 0 {
        if shown {
            line.add_clipped(MUTED, "  ·  ", &mut budget);
        }
        line.add_clipped(
            MUTED,
            &format!(
                "{} {}",
                c.subagents,
                plural(c.subagents, "subagent", "subagents")
            ),
            &mut budget,
        );
    }
}

/// Row 4: `net       ↓   42 KB/s   ↑    6 KB/s  ·  vpn connected`
fn net_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("net");
    let mut budget = max_width;
    let rates = format!(
        "↓ {:>7}/s   ↑ {:>7}/s",
        bytes(data.down_rate),
        bytes(data.up_rate)
    );
    line.add_clipped(TEXT, &rates, &mut budget);
    line.add_clipped(MUTED, "  ·  ", &mut budget);
    let (vpn_text, vpn_color) = vpn_display(data.vpn.as_deref());
    line.add_clipped(vpn_color, &vpn_text, &mut budget);
}

/// Row 5: `files     3 downloads · 0 desktop  ·  365.9 GB free`
fn files_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("files");
    let mut budget = max_width;
    let mut any = false;
    if let Some(dl) = data.downloads {
        line.add_clipped(
            TEXT,
            &format!("{dl} {}", plural(dl, "download", "downloads")),
            &mut budget,
        );
        any = true;
    }
    if let Some(desk) = data.desktop {
        if any {
            line.add_clipped(MUTED, " · ", &mut budget);
        }
        line.add_clipped(TEXT, &format!("{desk} desktop"), &mut budget);
        any = true;
    }
    if any {
        line.add_clipped(MUTED, "  ·  ", &mut budget);
    }
    let disk_color = if data.disk_free > 0 && data.disk_free < 20_000_000_000 {
        ORANGE
    } else {
        MUTED
    };
    line.add_clipped(
        disk_color,
        &format!("{} free", bytes(data.disk_free as f64)),
        &mut budget,
    );
}

fn format_power(power: &str) -> (String, Rgb) {
    let Some((pct, state)) = power.split_once(" · ") else {
        return (power.to_owned(), TEXT);
    };
    let low = pct
        .trim_end_matches('%')
        .parse::<u32>()
        .is_ok_and(|n| n <= 20);
    let color = if state == "on battery" && low {
        ORANGE
    } else {
        TEXT
    };
    (format!("{pct} {state}"), color)
}

fn memory_compact(data: &Data) -> String {
    let gib = |n: u64| n as f64 / f64::from(1 << 30);
    format!("{:.1} / {:.0} GB", gib(data.memory.0), gib(data.memory.1))
}

/// Row 6: `system    100% plugged in · 14.4 / 24 GB  ·  np signed out`
fn system_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("system");
    let mut budget = max_width;
    if let Some(power) = &data.power {
        let (text, color) = format_power(power);
        line.add_clipped(color, &text, &mut budget);
        line.add_clipped(MUTED, " · ", &mut budget);
    }
    line.add_clipped(TEXT, &memory_compact(data), &mut budget);
    line.add_clipped(MUTED, "  ·  ", &mut budget);
    let (np_text, np_color) = match data.np.as_deref() {
        Some("unlocked") => ("np unlocked".into(), CYAN),
        Some(other) => (format!("np {other}"), MUTED),
        None => ("np —".into(), MUTED),
    };
    line.add_clipped(np_color, &np_text, &mut budget);
}

fn session_row(line: &mut Line, s: &AgentSession, now: i64, room: usize) {
    let mut budget = room;
    let (color, word) = match s.state {
        State::NeedsYou => (YELLOW, "needs you"),
        State::Working => (CYAN, "working"),
        State::Idle => (MUTED, "idle"),
    };
    line.add_clipped(color, &format!("● {word:<9}  "), &mut budget);

    let name = if !s.title.is_empty() {
        s.title.as_str()
    } else if !s.folder.is_empty() {
        s.folder.as_str()
    } else {
        "session"
    };

    let meta = match (s.provider.is_empty(), s.subagents) {
        (false, 0) => format!("  ·  {}", s.provider),
        (false, n) => format!(
            "  ·  {} ({n} {})",
            s.provider,
            plural(n, "subagent", "subagents")
        ),
        (true, 0) => String::new(),
        (true, n) => format!("  ·  {n} {}", plural(n, "subagent", "subagents")),
    };
    let age_str = format!("  ·  {}", age_compact(now - s.since));
    let tail_len = meta.chars().count() + age_str.chars().count();
    let title_cap = budget.saturating_sub(tail_len).clamp(10, 52);

    line.add_clipped(TEXT, &clip(name, title_cap), &mut budget);
    if !meta.is_empty() {
        line.add_clipped(MUTED, &meta, &mut budget);
    }
    line.add_clipped(MUTED, &age_str, &mut budget);
}

fn format_pkg_list(names: &[String], show: usize) -> String {
    let shown: Vec<&str> = names.iter().take(show).map(String::as_str).collect();
    let extra = names.len().saturating_sub(show);
    if extra > 0 {
        format!("{} (+{extra})", shown.join(", "))
    } else {
        shown.join(", ")
    }
}

/// Row 10 (expanded): `updates   ↑ googleapis, WhatsApp  ·  + BetterDisplay (+11)`
fn updates_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("updates");
    let mut budget = max_width;
    let Some(k) = &data.kaika else {
        line.add_clipped(MUTED, "— (kaika schedule on)", &mut budget);
        return;
    };
    let has_outdated = k.outdated.as_deref().is_some_and(|l| !l.is_empty());
    let has_adopt = !k.to_adopt.is_empty();
    if !has_outdated && !has_adopt {
        let msg = if k.outdated.is_none() {
            "checking for updates"
        } else {
            "all packages up to date"
        };
        line.add_clipped(MUTED, msg, &mut budget);
        return;
    }
    if let Some(outdated) = k.outdated.as_deref()
        && !outdated.is_empty()
    {
        line.add_clipped(
            ORANGE,
            &format!("↑ {}", format_pkg_list(outdated, 3)),
            &mut budget,
        );
    }
    if has_adopt {
        if has_outdated {
            line.add_clipped(MUTED, "  ·  ", &mut budget);
        }
        line.add_clipped(
            MUTED,
            &format!("+ {}", format_pkg_list(&k.to_adopt, 2)),
            &mut budget,
        );
    }
}

fn miru_services_active(m: &Miru) -> bool {
    m.running > 0 || m.failed > 0 || m.attention > 0 || !m.jobs.is_empty()
}

/// Row 11 (expanded): `services  3 running  ·  desktop-cmd, mcp-fs, kaika-watch`
fn services_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("services");
    let mut budget = max_width;
    let Some(m) = data.miru.as_ref().filter(|m| miru_services_active(m)) else {
        if data.kaika.is_some() {
            line.add_clipped(
                MUTED,
                "kaika watch active  ·  no managed services (miru)",
                &mut budget,
            );
        } else {
            line.add_clipped(MUTED, "no managed services (miru)", &mut budget);
        }
        return;
    };

    let mut summary_shown = false;
    if m.running > 0 || (m.failed == 0 && m.attention == 0) {
        let color = if m.running > 0 && m.failed == 0 {
            CYAN
        } else {
            TEXT
        };
        line.add_clipped(color, &format!("{} running", m.running), &mut budget);
        summary_shown = true;
    }
    if m.failed > 0 {
        if summary_shown {
            line.add_clipped(MUTED, ", ", &mut budget);
        }
        line.add_clipped(ORANGE, &format!("{} failed", m.failed), &mut budget);
        summary_shown = true;
    }
    if m.attention > 0 {
        if summary_shown {
            line.add_clipped(MUTED, ", ", &mut budget);
        }
        line.add_clipped(YELLOW, &format!("{} attention", m.attention), &mut budget);
    }

    if !m.jobs.is_empty() {
        line.add_clipped(MUTED, "  ·  ", &mut budget);
        for (i, job) in m.jobs.iter().enumerate() {
            if i > 0 {
                line.add_clipped(MUTED, ", ", &mut budget);
            }
            let failed = matches!(job.status.as_str(), "failed" | "crash-loop");
            let label = match (failed, job.exit_code) {
                (true, Some(code)) => format!("{} (exit {code})", job.name),
                _ => job.name.clone(),
            };
            let color = if failed {
                ORANGE
            } else if job.status == "attention" {
                YELLOW
            } else {
                MUTED
            };
            line.add_clipped(color, &label, &mut budget);
            if budget == 0 {
                break;
            }
        }
    }
}

/// Row 12 (expanded): `apps      8 open  ·  run miru state for live monitor`
fn apps_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("apps");
    let mut budget = max_width;
    line.add_clipped(
        TEXT,
        &format!("{} open", data.apps.as_deref().unwrap_or("—")),
        &mut budget,
    );
    line.add_clipped(MUTED, "  ·  run miru state for live monitor", &mut budget);
}

/// Row 13 (expanded): `host      macOS … · zsh · Apple silicon · up … · N procs`
fn host_row(line: &mut Line, data: &Data, max_width: usize) {
    line.label("host");
    let mut budget = max_width;
    let text = format!(
        "{} · up {} · {} procs",
        data.system,
        age_short(data.uptime),
        data.processes
    );
    line.add_clipped(MUTED, &text, &mut budget);
}

fn fill_core(lines: &mut [Line], data: &Data, cols: usize) {
    let val_max = cols.saturating_sub(LEFT + LABEL_WIDTH + 1);
    for (i, mut part) in sun(6, data.phase).into_iter().enumerate() {
        part.out.insert_str(0, "  ");
        part.width += 2;
        lines[i + 1] = part;
    }
    title(&mut lines[0], data, LEFT, cols);
    work_row(lines[1].to(LEFT), data, val_max);
    kaika_row(lines[2].to(LEFT), data, val_max);
    agents_row(lines[3].to(LEFT), data, val_max);
    net_row(lines[4].to(LEFT), data, val_max);
    files_row(lines[5].to(LEFT), data, val_max);
    system_row(lines[6].to(LEFT), data, val_max);
    lines[7].to(2).add(MUTED, &clip(HINT, 15));
}

fn default_view(data: &Data, cols: usize) -> Vec<Line> {
    let mut lines: Vec<Line> = (0..DEFAULT).map(|_| Line::default()).collect();
    fill_core(&mut lines, data, cols);
    lines
}

fn expanded(data: &Data, cols: usize) -> Vec<Line> {
    let val_max = cols.saturating_sub(LEFT + LABEL_WIDTH + 1);
    let mut lines: Vec<Line> = (0..EXPANDED).map(|_| Line::default()).collect();
    fill_core(&mut lines, data, cols);

    let rule_width = cols.saturating_sub(LEFT + 1);
    if rule_width > 0 {
        lines[7].to(LEFT).add(MUTED, &"─".repeat(rule_width));
    }

    lines[8].to(LEFT).label("sessions");
    if data.sessions.is_empty() {
        let mut b = val_max;
        lines[8].add_clipped(MUTED, "no active sessions", &mut b);
    } else {
        if data.sessions.len() > 2 {
            let more = format!("+{} more", data.sessions.len() - 2);
            lines[9].to(LEFT).add(MUTED, &clip(&more, LABEL_WIDTH - 1));
        }
        for (i, s) in data.sessions.iter().take(2).enumerate() {
            session_row(lines[8 + i].to(LEFT + LABEL_WIDTH), s, data.now, val_max);
        }
    }

    updates_row(lines[10].to(LEFT), data, val_max);
    services_row(lines[11].to(LEFT), data, val_max);
    apps_row(lines[12].to(LEFT), data, val_max);
    host_row(lines[13].to(LEFT), data, val_max);
    // Row 14: calm bottom padding.
    lines
}

fn strip(data: &Data, cols: usize) -> Vec<Line> {
    let mut row0 = Line::default();
    title(&mut row0, data, 1, cols);

    let mut row1 = Line::default();
    let mut budget = cols.saturating_sub(2);
    row1.to(1);
    let mut shown = false;

    if let Some(ws) = &data.workspace {
        row1.add_clipped(TEXT, &short_cwd(&ws.cwd, &data.home, 26), &mut budget);
        if !ws.git_branch.is_empty() {
            row1.add_clipped(MUTED, " · ", &mut budget);
            row1.add_clipped(MUTED, &clip(&ws.git_branch, 16), &mut budget);
        }
        shown = true;
    }

    let c = agent_counts(data);
    if c.needs_you > 0 {
        if shown {
            row1.add_clipped(MUTED, "   ·   ", &mut budget);
        }
        row1.add_clipped(
            YELLOW,
            &format!(
                "● {} {} needs you",
                c.needs_you,
                plural(c.needs_you, "agent", "agents")
            ),
            &mut budget,
        );
        shown = true;
    } else if c.working > 0 {
        if shown {
            row1.add_clipped(MUTED, "   ·   ", &mut budget);
        }
        row1.add_clipped(
            CYAN,
            &format!(
                "● {} {} working",
                c.working,
                plural(c.working, "agent", "agents")
            ),
            &mut budget,
        );
        shown = true;
    }

    if let Some(k) = &data.kaika {
        if let Some(outdated) = k.outdated.as_deref()
            && !outdated.is_empty()
        {
            if shown {
                row1.add_clipped(MUTED, "   ·   ", &mut budget);
            }
            row1.add_clipped(ORANGE, &format!("{} outdated", outdated.len()), &mut budget);
            shown = true;
        } else if !k.to_adopt.is_empty() {
            if shown {
                row1.add_clipped(MUTED, "   ·   ", &mut budget);
            }
            row1.add_clipped(
                ORANGE,
                &format!("{} to adopt", k.to_adopt.len()),
                &mut budget,
            );
            shown = true;
        }
    }

    if data.vpn.is_some() {
        if shown {
            row1.add_clipped(MUTED, "   ·   ", &mut budget);
        }
        let (vpn_text, vpn_color) = vpn_display(data.vpn.as_deref());
        row1.add_clipped(vpn_color, &vpn_text, &mut budget);
    }

    vec![row0, row1]
}

fn render_lines(data: &Data, rows: u16, cols: u16) -> Vec<String> {
    let cols = usize::from(cols);
    let lines = if rows >= EXPANDED {
        expanded(data, cols)
    } else if rows >= DEFAULT - 1 {
        default_view(data, cols)
    } else {
        strip(data, cols)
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
    use crate::status::MiruJob;

    fn data() -> Data {
        Data {
            home: "/Users/yozari".into(),
            clock: "7:47 PM".into(),
            system: "macOS 27.2 · zsh · Apple silicon".into(),
            now: 1000,
            uptime: 4 * 3600 + 12 * 60,
            np: Some("signed out".into()),
            vpn: Some("connected".into()),
            power: Some("100% · plugged in".into()),
            apps: Some("8".into()),
            processes: 412,
            disk_free: 365_900_000_000,
            downloads: Some(3),
            desktop: Some(0),
            workspace: Some(Workspace {
                cwd: "/Users/yozari/YZKR".into(),
                git_branch: "main".into(),
                git_dirty: "2M".into(),
                git_ahead_behind: "↑1".into(),
                last_exit: 0,
            }),
            cwd_counts: Some(DirCounts { files: 7, dirs: 5 }),
            kaika: Some(Kaika {
                apps: 41,
                tools: 62,
                addons: 0,
                outdated: Some(vec!["googleapis".into(), "WhatsApp".into()]),
                to_adopt: vec!["BetterDisplay".into(), "Raycast".into(), "Obsidian".into()],
                new: vec![],
            }),
            memory: (14_400_000_000, 24 * (1 << 30)),
            down_rate: 42_000.0,
            up_rate: 6_000.0,
            sessions: vec![
                AgentSession {
                    provider: "Antigravity".into(),
                    state: State::Working,
                    title: "YZKR cleanup".into(),
                    folder: "YZKR".into(),
                    subagents: 2,
                    since: 760,
                },
                AgentSession {
                    provider: "Claude".into(),
                    state: State::Idle,
                    title: "Docs check".into(),
                    folder: "kaika".into(),
                    subagents: 0,
                    since: 400,
                },
            ],
            ..Data::default()
        }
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
    fn every_size_fits_its_height() {
        for rows in 1..=20 {
            for cols in [20, 80, 110, 120, 149, 167] {
                let out = frame(&data(), rows, cols);
                assert!(
                    out.matches('\n').count() < usize::from(rows),
                    "{rows}x{cols}"
                );
            }
        }
    }

    #[test]
    fn default_mode_renders_calm_single_column_layout() {
        let plain = strip_ansi(&frame(&data(), DEFAULT, 149));
        assert!(plain.contains("YZKR / / home base"), "{plain}");
        assert!(plain.contains("7:47 PM"), "{plain}");
        assert!(
            plain.contains("~/YZKR  ·  main (2M ↑1)  ·  7 files, 5 dirs"),
            "{plain}"
        );
        assert!(
            plain.contains("2 outdated · 3 to adopt  ·  41 apps, 62 tools"),
            "{plain}"
        );
        assert!(
            plain.contains("● 1 working  ·  1 idle  ·  2 subagents"),
            "{plain}"
        );
        assert!(plain.contains("42 KB/s"), "{plain}");
        assert!(plain.contains("6 KB/s"), "{plain}");
        assert!(plain.contains("vpn connected"), "{plain}");
        assert!(
            plain.contains("3 downloads · 0 desktop  ·  365.9 GB free"),
            "{plain}"
        );
        assert!(plain.contains("100% plugged in"), "{plain}");
        assert!(plain.contains("np signed out"), "{plain}");
        assert!(plain.contains("⌥⌘1·2·3 / H"), "{plain}");
        // Single-column v3 never renders CPU/cores/top sparklines.
        assert!(!plain.contains("cpu "));
        assert!(!plain.contains("cores"));
        assert!(!plain.contains("top       "));
    }

    #[test]
    fn expanded_mode_renders_drawer_rows_and_miru_services() {
        let mut d = data();
        d.miru = Some(Miru {
            running: 2,
            failed: 1,
            attention: 0,
            jobs: vec![
                MiruJob {
                    name: "desktop-cmd".into(),
                    status: "running".into(),
                    exit_code: None,
                },
                MiruJob {
                    name: "mcp-fs".into(),
                    status: "running".into(),
                    exit_code: None,
                },
                MiruJob {
                    name: "vite-dev".into(),
                    status: "failed".into(),
                    exit_code: Some(1),
                },
            ],
            agents: None,
        });
        let plain = strip_ansi(&frame(&d, EXPANDED, 149));
        assert!(plain.contains("───"), "{plain}");
        assert!(
            plain.contains("● working    YZKR cleanup  ·  Antigravity (2 subagents)  ·  4m"),
            "{plain}"
        );
        assert!(
            plain.contains("↑ googleapis, WhatsApp  ·  + BetterDisplay, Raycast (+1)"),
            "{plain}"
        );
        assert!(
            plain.contains("2 running, 1 failed  ·  desktop-cmd, mcp-fs, vite-dev (exit 1)"),
            "{plain}"
        );
        assert!(
            plain.contains("8 open  ·  run miru state for live monitor"),
            "{plain}"
        );
        assert!(
            plain.contains("macOS 27.2 · zsh · Apple silicon · up 4h 12m · 412 procs"),
            "{plain}"
        );

        // When more than 2 sessions exist, "+N more" sits left of the second session.
        d.sessions.push(AgentSession {
            provider: "OpenRouter".into(),
            state: State::Idle,
            title: "Third".into(),
            folder: "misc".into(),
            subagents: 0,
            since: 100,
        });
        let lines = expanded(&d, 149);
        let row9 = strip_ansi(&lines[9].out);
        assert!(
            row9.find("+1 more").unwrap() < row9.find("Docs check").unwrap(),
            "{row9:?}"
        );
    }

    #[test]
    fn strip_mode_renders_two_row_pulse() {
        let plain = strip_ansi(&frame(&data(), STRIP, 149));
        assert!(plain.contains("YZKR / / home base"), "{plain}");
        assert!(
            plain.contains(
                "~/YZKR · main   ·   ● 1 agent working   ·   2 outdated   ·   vpn connected"
            ),
            "{plain}"
        );
    }

    #[test]
    fn kaika_up_to_date_and_empty_sessions_states() {
        let mut d = data();
        d.sessions.clear();
        d.kaika = Some(Kaika {
            apps: 41,
            tools: 62,
            addons: 0,
            outdated: Some(vec![]),
            to_adopt: vec![],
            new: vec![],
        });
        let plain = strip_ansi(&frame(&d, EXPANDED, 149));
        assert!(
            plain.contains("up to date  ·  41 apps, 62 tools"),
            "{plain}"
        );
        assert!(plain.contains("no active sessions"), "{plain}");
        assert!(plain.contains("all packages up to date"), "{plain}");
        assert!(
            plain.contains("kaika watch active  ·  no managed services (miru)"),
            "{plain}"
        );
    }

    #[test]
    fn workspace_deep_path_and_exit_code() {
        assert_eq!(
            short_cwd(
                "/Users/yozari/Projects/acme/services/billing/src",
                "/Users/yozari",
                22
            ),
            "~/…/billing/src"
        );
        assert_eq!(short_cwd("/Users/yozari", "/Users/yozari", 20), "~");

        let mut d = data();
        d.workspace = Some(Workspace {
            cwd: "/Users/yozari/Downloads".into(),
            git_branch: String::new(),
            git_dirty: String::new(),
            git_ahead_behind: String::new(),
            last_exit: 2,
        });
        d.cwd_counts = Some(DirCounts { files: 14, dirs: 2 });
        let plain = strip_ansi(&frame(&d, DEFAULT, 149));
        assert!(
            plain.contains("~/Downloads  ·  14 files, 2 dirs  ·  exit 2"),
            "{plain}"
        );
    }

    #[test]
    fn title_clock_is_right_aligned_without_ansi_width_shift() {
        let d = data();
        let cols = 152;
        let mut line = Line::default();
        title(&mut line, &d, LEFT, cols);
        // Clock should end at column `cols - 1` (1 space of right margin).
        assert_eq!(line.width, cols - 1);
    }

    #[test]
    fn screen_diffs_changed_lines_only() {
        let mut d = data();
        let mut screen = Screen::default();
        let first = screen.draw(&d, DEFAULT, 149);
        assert!(first.contains("\x1b[?2026h"));
        assert!(first.contains("\x1b[3J\x1b[H"));
        assert!(first.ends_with("\x1b[?2026l"));

        // Identical frame emits nothing.
        assert!(screen.draw(&d, DEFAULT, 149).is_empty());

        // Changing only the clock updates only row 1 (1-based).
        d.clock = "7:48 PM".into();
        let diff = screen.draw(&d, DEFAULT, 149);
        assert!(diff.starts_with("\x1b[?2026h"));
        assert!(!diff.contains("\x1b[3J"));
        assert!(diff.contains("\x1b[1;1H"));
        assert!(!diff.contains("\x1b[3;1H"));

        // Switching to EXPANDED triggers a full redraw.
        let resized = screen.draw(&d, EXPANDED, 149);
        assert!(resized.contains("\x1b[3J\x1b[H"));
    }
}
