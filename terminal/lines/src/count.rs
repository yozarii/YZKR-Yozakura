//! Counts output lines between the shell's two markers without changing the output.
//!
//! `ESC ] 7771 ; s BEL` starts a command, `ESC ] 7771 ; e ; N BEL` ends it and asks for the result.
//! Full-screen programs (the alternate screen) are not counted.

/// Longer control sequences are none we act on.
const KEEP: usize = 32;

#[derive(Debug, PartialEq, Eq)]
pub struct Report {
    /// The number the shell sent with its question.
    pub id: u64,
    /// Lines printed, including a last one that did not end.
    pub lines: u64,
    /// The output stopped in the middle of a line.
    pub partial: bool,
    /// The screen was cleared, so a count would mean nothing.
    pub cleared: bool,
}

#[derive(Default)]
enum State {
    #[default]
    Text,
    Escape,
    Csi,
    /// OSC, DCS and the like; `true` only for OSC.
    Str(bool),
    StrEscape(bool),
}

#[derive(Default)]
pub struct Counter {
    state: State,
    sequence: Vec<u8>,
    counting: bool,
    full_screen: bool,
    lines: u64,
    partial: bool,
    cleared: bool,
}

impl Counter {
    /// Takes the next piece of output; pieces may be cut anywhere.
    pub fn feed(&mut self, bytes: &[u8], reports: &mut Vec<Report>) {
        for &b in bytes {
            match self.state {
                State::Text => match b {
                    0x1b => self.state = State::Escape,
                    b'\n' if self.live() => {
                        self.lines += 1;
                        self.partial = false;
                    }
                    0x20..=0x7e | 0x80.. if self.live() => {
                        self.partial = true;
                        self.cleared = false;
                    }
                    _ => {}
                },
                State::Escape => self.escape(b),
                State::Csi => match b {
                    0x40..=0x7e => {
                        self.csi(b);
                        self.state = State::Text;
                    }
                    0x1b => self.state = State::Escape,
                    _ => self.keep(b),
                },
                State::Str(osc) => match b {
                    0x07 => self.end_string(osc, reports),
                    0x1b => self.state = State::StrEscape(osc),
                    0x18 | 0x1a => self.state = State::Text,
                    _ => self.keep(b),
                },
                State::StrEscape(osc) => {
                    if b == b'\\' {
                        self.end_string(osc, reports);
                    } else {
                        self.escape(b);
                    }
                }
            }
        }
    }

    fn live(&self) -> bool {
        self.counting && !self.full_screen
    }

    fn keep(&mut self, b: u8) {
        if self.sequence.len() < KEEP {
            self.sequence.push(b);
        }
    }

    fn escape(&mut self, b: u8) {
        self.sequence.clear();
        self.state = match b {
            b'[' => State::Csi,
            b']' => State::Str(true),
            b'P' | b'X' | b'^' | b'_' => State::Str(false),
            // Intermediate bytes: the sequence goes on.
            0x20..=0x2f | 0x1b => State::Escape,
            _ => {
                if b == b'c' && self.live() {
                    self.cleared = true;
                }
                State::Text
            }
        };
    }

    fn csi(&mut self, last: u8) {
        if let Some(params) = self.sequence.strip_prefix(b"?")
            && matches!(last, b'h' | b'l')
        {
            let enter = last == b'h';
            for param in params.split(|&b| b == b';') {
                if matches!(param, b"1049" | b"1047" | b"47") {
                    self.full_screen = enter;
                }
            }
            return;
        }
        if last == b'J' && self.live() && matches!(self.sequence.as_slice(), b"2" | b"3") {
            self.cleared = true;
        }
    }

    fn end_string(&mut self, osc: bool, reports: &mut Vec<Report>) {
        self.state = State::Text;
        if !osc {
            return;
        }
        let Some(mark) = self.sequence.strip_prefix(b"7771;") else {
            return;
        };
        if mark == b"s" {
            self.counting = true;
            self.full_screen = false;
            self.lines = 0;
            self.partial = false;
            self.cleared = false;
        } else if let Some(id) = mark
            .strip_prefix(b"e;")
            .and_then(|id| std::str::from_utf8(id).ok())
            .and_then(|id| id.parse().ok())
        {
            reports.push(Report {
                id,
                lines: self.lines + u64::from(self.partial),
                partial: self.partial,
                cleared: self.cleared,
            });
            self.counting = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(output: &[u8]) -> Report {
        let mut all = b"before\n\x1b]7771;s\x07".to_vec();
        all.extend_from_slice(output);
        all.extend_from_slice(b"\x1b]7771;e;4\x07after\n");
        let mut whole = Vec::new();
        Counter::default().feed(&all, &mut whole);
        // The same answer however the output is cut into pieces.
        let mut counter = Counter::default();
        let mut bytes = Vec::new();
        for b in &all {
            counter.feed(std::slice::from_ref(b), &mut bytes);
        }
        assert_eq!(whole, bytes);
        assert_eq!(whole.len(), 1);
        whole.remove(0)
    }

    fn report(lines: u64, partial: bool, cleared: bool) -> Report {
        Report {
            id: 4,
            lines,
            partial,
            cleared,
        }
    }

    #[test]
    fn counts_lines() {
        assert_eq!(run(b""), report(0, false, false));
        assert_eq!(run(b"a\r\nb\r\n\r\n"), report(3, false, false));
    }

    #[test]
    fn an_unfinished_line_counts() {
        assert_eq!(run(b"a\r\nb"), report(2, true, false));
        assert_eq!(run("é".as_bytes()), report(1, true, false));
    }

    #[test]
    fn colors_and_titles_are_not_text() {
        assert_eq!(
            run(b"\x1b[31ma\x1b[0m\r\n\x1b[0m\x1b(B\x1b]2;title\x07"),
            report(1, false, false)
        );
        assert_eq!(
            run(b"\x1b]8;;http://x\x1b\\\x1bPq\n\x1b\\"),
            report(0, false, false)
        );
    }

    #[test]
    fn full_screen_programs_are_not_counted() {
        assert_eq!(
            run(b"a\r\n\x1b[?1049h\x1b[2Jb\r\nc\r\n\x1b[?1049l"),
            report(1, false, false)
        );
    }

    #[test]
    fn clearing_the_screen_is_reported() {
        assert!(run(b"\x1b[H\x1b[2J\x1b[3J").cleared);
        assert!(run(b"\x1bc").cleared);
        assert!(!run(b"\x1b[J").cleared);
    }

    #[test]
    fn sequence_buffer_stops_at_keep_limit() {
        let mut counter = Counter::default();
        let mut reports = Vec::new();
        let long = format!("\x1b]{}\x07", "a".repeat(KEEP + 16));
        counter.feed(long.as_bytes(), &mut reports);
        assert_eq!(counter.sequence.len(), KEEP);
    }

    #[test]
    fn compound_dec_private_modes_toggle_full_screen() {
        assert_eq!(
            run(b"a\r\n\x1b[?2004;1049h\x1b[2Jb\r\nc\r\n\x1b[?1049;2004ld\r\n"),
            report(2, false, false)
        );
    }

    #[test]
    fn output_after_clear_resets_cleared() {
        assert_eq!(
            run(b"\x1b[H\x1b[2J\x1b[3Jhello\r\nworld\r\n"),
            report(2, false, false)
        );
        assert_eq!(run(b"\x1bchello"), report(1, true, false));
        // Clearing *after* output still reports cleared.
        assert!(run(b"hello\r\n\x1b[H\x1b[2J\x1b[3J").cleared);
    }
}
