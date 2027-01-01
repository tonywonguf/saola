//! Each user of the computer can read the arguments of a process, so the text
//! must not stay there while handy-type runs.

use std::os::unix::net::UnixListener;
use std::process::Command;
use std::time::{Duration, Instant};

#[test]
fn the_text_does_not_stay_in_the_arguments() {
    let bin = env!("CARGO_BIN_EXE_handy-type");
    let dir = std::env::temp_dir().join(format!("handy-type-args-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir(&dir).unwrap();
    // A compositor that never answers, so that handy-type waits.
    let socket = dir.join("wl");
    let _listener = UnixListener::bind(&socket).unwrap();
    let mut child = Command::new(bin)
        .arg("my private dictation")
        .env("WAYLAND_DISPLAY", &socket)
        .env("XDG_STATE_HOME", &dir)
        .env("XDG_CONFIG_HOME", &dir)
        .spawn()
        .unwrap();
    // The saved text shows that the program has its copy of the arguments.
    let saved = dir.join("handy-type/last.txt");
    let end = Instant::now() + Duration::from_secs(5);
    while !saved.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    let args = std::fs::read(format!("/proc/{}/cmdline", child.id())).unwrap();
    let _ = child.kill();
    let _ = child.wait();
    let text = std::fs::read_to_string(&saved).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(text, "my private dictation");
    let args = String::from_utf8_lossy(&args).into_owned();
    assert!(args.starts_with(bin), "{args:?}");
    assert!(!args.contains("private"), "{args:?}");
}
