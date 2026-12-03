//! Runs the built program on a private pseudo-terminal.

use std::fs::File;
use std::io::Read;
use std::os::fd::FromRawFd;
use std::process::{Command, Stdio};

fn run(script: &str) -> (String, i32) {
    let (mut master, mut slave) = (-1, -1);
    let mut size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    assert_eq!(opened, 0);
    let side = || unsafe { Stdio::from_raw_fd(libc::dup(slave)) };
    let mut child = Command::new(env!("CARGO_BIN_EXE_yzkr-lines"))
        .args(["/bin/sh", "-c", script])
        .stdin(side())
        .stdout(side())
        .stderr(side())
        .spawn()
        .unwrap();
    unsafe { libc::close(slave) };
    let mut terminal = unsafe { File::from_raw_fd(master) };
    let reader = std::thread::spawn(move || {
        let mut seen = Vec::new();
        let mut buffer = [0; 4096];
        while let Ok(n @ 1..) = terminal.read(&mut buffer) {
            seen.extend_from_slice(&buffer[..n]);
        }
        String::from_utf8_lossy(&seen).into_owned()
    });
    let code = child.wait().unwrap().code().unwrap();
    (reader.join().unwrap(), code)
}

#[test]
fn answers_the_shell_and_passes_output_through() {
    let (seen, code) = run(
        r#"printf '\033]7771;s\007one\ntwo\nthr'; printf '\033]7771;e;7\007';
        read answer <&"$YZKR_LINES_FD"; echo "answer=$answer"; exit 3"#,
    );
    assert!(seen.contains("one\r\ntwo\r\nthr"), "{seen:?}");
    assert!(seen.contains("answer=7 3 1 0"), "{seen:?}");
    assert_eq!(code, 3);
}

#[test]
fn the_command_gets_a_terminal_of_the_same_size() {
    let (seen, code) = run("test -t 1 && stty size");
    assert!(seen.contains("24 80"), "{seen:?}");
    assert_eq!(code, 0);
}
