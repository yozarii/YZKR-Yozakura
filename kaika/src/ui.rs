//! Fitting output to the terminal: its width, wrapping long lines with a hanging indent, and laying names out in
//! columns. In a pipe nothing is wrapped, so scripts see one line per line.

use std::io::IsTerminal;

/// The width to lay out for: `COLUMNS`, else the terminal's; `None` when output goes elsewhere.
pub fn width() -> Option<usize> {
    if let Some(w) = std::env::var("COLUMNS").ok().and_then(|v| v.parse().ok()) {
        return Some(w);
    }
    if !std::io::stdout().is_terminal() {
        return None;
    }
    // SAFETY: `winsize` is plain data that the ioctl fills.
    unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        (libc::ioctl(1, libc::TIOCGWINSZ, &mut size) == 0 && size.ws_col > 0)
            .then_some(size.ws_col as usize)
    }
}

/// `text` as it should be printed here.
pub fn fit(text: &str) -> String {
    match width() {
        Some(w) => wrap(text, w),
        None => text.to_string(),
    }
}

/// Break every line longer than `width` at spaces. Continuations are indented under the text they continue (past a
/// list number or a `==>`). A word longer than a line, such as an address, stays whole so it can be copied.
pub fn wrap(text: &str, width: usize) -> String {
    text.split('\n')
        .map(|l| wrap_line(l, width.max(30)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn wrap_line(line: &str, width: usize) -> String {
    if line.chars().count() <= width {
        return line.to_string();
    }
    let indent = line.chars().take_while(|c| *c == ' ').count();
    let first = line.trim_start().split(' ').next().unwrap_or("");
    let numbered = first
        .strip_suffix('.')
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    let hang = indent
        + if numbered || first.ends_with("==>") {
            if numbered { first.len() + 1 } else { 4 }
        } else {
            4
        };
    let mut out = " ".repeat(indent);
    let mut used = indent;
    let mut empty = true;
    for word in line.trim_start().split(' ') {
        let n = word.chars().count();
        if !empty && used + 1 + n > width {
            out.push('\n');
            out.push_str(&" ".repeat(hang));
            used = hang;
            empty = true;
        }
        if !empty {
            out.push(' ');
            used += 1;
        }
        out.push_str(word);
        used += n;
        empty = false;
    }
    out
}

/// Names in as many columns as fit, read down then across, as `ls` and `brew list` do.
pub fn columns(names: &[String], width: usize) -> String {
    let cell = names.iter().map(|n| n.chars().count()).max().unwrap_or(0) + 2;
    let across = (width / cell.max(1)).max(1);
    let down = names.len().div_ceil(across);
    let mut out = String::new();
    for row in 0..down {
        let mut line = String::new();
        for name in names.iter().skip(row).step_by(down.max(1)) {
            line.push_str(&format!("{name:<cell$}"));
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_break_at_spaces_and_continue_under_their_text() {
        let got = wrap("    1. run: brew install one two three four five six", 30);
        assert_eq!(
            got,
            "    1. run: brew install one\n       two three four five six"
        );
        assert!(got.lines().all(|l| l.len() <= 30), "{got}");
        let w = wrap("    warning: alpha beta gamma delta epsilon", 30);
        assert_eq!(w, "    warning: alpha beta gamma\n        delta epsilon");
    }

    #[test]
    fn short_lines_and_long_addresses_are_left_whole() {
        assert_eq!(wrap("short\n\nlines", 30), "short\n\nlines");
        let url = "https://example.com/a/very/long/path/that/never/breaks";
        assert!(wrap(&format!("see {url} now"), 30).contains(url));
    }

    #[test]
    fn names_fill_columns_downwards() {
        let n: Vec<String> = ["aa", "bb", "cc", "dd", "ee"].map(String::from).into();
        assert_eq!(columns(&n, 12), "aa  cc  ee\nbb  dd\n");
        assert_eq!(columns(&n, 3), "aa\nbb\ncc\ndd\nee\n");
    }
}
