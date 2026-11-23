//! End-to-end tests: a headless sway, a Ghostty terminal that saves every
//! byte it receives, and the real handy-type binary.
//!
//! These tests need `sway`, `ghostty`, `wl-copy` and `wl-paste`. They do
//! not touch your screen: each test starts its own sway with no outputs and
//! no input devices. They are ignored by default. Run them with:
//!
//!     cargo test --release --test e2e -- --ignored --test-threads=1

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_handy-type");
const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";

struct Sway {
    child: Child,
    dir: PathBuf,
    display: String,
}

impl Sway {
    /// Starts a headless sway with one Ghostty window. The window runs a
    /// shell that turns on raw mode and bracketed paste, then saves its
    /// input to `out`.
    fn start(name: &str) -> Sway {
        let dir =
            std::env::temp_dir().join(format!("handy-type-e2e-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.display();
        let sink =
            format!("stty raw -echo; printf '\\033[?2004h'; touch {d}/ready; exec cat > {d}/out");
        let config = format!(
            "exec printenv WAYLAND_DISPLAY > {d}/wd\n\
             exec ghostty --gtk-single-instance=false --confirm-close-surface=false -e sh -c \"{sink}\"\n"
        );
        std::fs::write(dir.join("config"), config).unwrap();
        let child = Command::new("sway")
            .arg("-c")
            .arg(dir.join("config"))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("SWAYSOCK")
            .env_remove("I3SOCK")
            .env("WLR_BACKENDS", "headless")
            .env("WLR_LIBINPUT_NO_DEVICES", "1")
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(dir.join("sway.log")).unwrap())
            .spawn()
            .expect("cannot start sway");
        let deadline = Instant::now() + Duration::from_secs(30);
        while !(dir.join("ready").exists() && dir.join("wd").exists()) {
            assert!(
                Instant::now() < deadline,
                "sway or ghostty did not start, see {d}/sway.log"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        // Give the new window time to get keyboard focus.
        std::thread::sleep(Duration::from_millis(700));
        let display = std::fs::read_to_string(dir.join("wd"))
            .unwrap()
            .trim()
            .to_string();
        Sway {
            child,
            dir,
            display,
        }
    }

    fn run(&self, args: &[&str], text: &str) -> Duration {
        let start = Instant::now();
        let status = Command::new(BIN)
            .args(args)
            .arg("--")
            .arg(text)
            .env("WAYLAND_DISPLAY", &self.display)
            .env("XDG_STATE_HOME", &self.dir)
            .env("XDG_CONFIG_HOME", &self.dir)
            .status()
            .unwrap();
        let took = start.elapsed();
        assert!(status.success(), "handy-type failed");
        took
    }

    /// Waits until the output stops changing, then returns it.
    fn output(&self) -> String {
        let path = self.dir.join("out");
        let mut last = Vec::new();
        let mut stable_since = Instant::now();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let now = std::fs::read(&path).unwrap_or_default();
            if now != last {
                last = now;
                stable_since = Instant::now();
            } else if stable_since.elapsed() > Duration::from_millis(400)
                || Instant::now() > deadline
            {
                return String::from_utf8_lossy(&last).into_owned();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn wl(&self, cmd: &str, args: &[&str], input: Option<&str>) -> String {
        let mut child = Command::new(cmd)
            .args(args)
            .env("WAYLAND_DISPLAY", &self.display)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        if let Some(text) = input {
            use std::io::Write;
            child
                .stdin
                .take()
                .unwrap()
                .write_all(text.as_bytes())
                .unwrap();
        } else {
            drop(child.stdin.take());
        }
        String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned()
    }
}

impl Drop for Sway {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// Types one test character on each evdev code from 1 to 247, with a `|`
/// separator after each one, and prints which codes type their character.
/// It also fails if a code in `TEXT_CODES` does not.
#[test]
#[ignore]
fn probe_keycodes() {
    use handy_type::keymap::TEXT_CODES;
    let sway = Sway::start("probe");
    let separator_code = 30;
    let candidates: Vec<u32> = (1..=247).filter(|c| *c != separator_code).collect();
    let mut order = vec![candidates[0], separator_code];
    order.extend(&candidates[1..]);
    let probe_char = |code: u32| char::from_u32(0x4e00 + code).unwrap();
    let text: String = candidates
        .iter()
        .flat_map(|c| [probe_char(*c), '|'])
        .collect();
    // SAFETY: e2e tests run with --test-threads=1.
    unsafe { std::env::set_var("WAYLAND_DISPLAY", &sway.display) };
    let mut session = handy_type::wl::Session::connect(false).unwrap();
    session.type_on(&order, &text, 0).unwrap();
    let out = sway.output();
    let tokens: Vec<&str> = out.split('|').collect();
    let mut good = Vec::new();
    let mut bad = Vec::new();
    for (i, code) in candidates.iter().enumerate() {
        if tokens
            .get(i)
            .is_some_and(|t| *t == probe_char(*code).to_string())
        {
            good.push(*code);
        } else {
            bad.push((*code, tokens.get(i).map(|t| t.escape_debug().to_string())));
        }
    }
    eprintln!("good codes ({}): {good:?}", good.len());
    eprintln!("bad codes ({}): {bad:?}", bad.len());
    let broken: Vec<u32> = TEXT_CODES
        .iter()
        .copied()
        .filter(|c| *c != separator_code && !good.contains(c))
        .collect();
    assert!(
        broken.is_empty(),
        "TEXT_CODES that do not type their character: {broken:?}"
    );
}

const SENTENCE: &str = "Oh, and on an unrelated note, is there any way to make Handy type faster? \
Basically, when I click the Home key and then I talk, it types pretty fast (about 50% of the time).";

#[test]
#[ignore]
fn type_mode_types_ascii_exactly() {
    let sway = Sway::start("ascii");
    let ascii: String = (0x20u8..0x7f).map(char::from).collect();
    let text = format!("{SENTENCE} {ascii}");
    sway.run(&["--cps", "0"], &text);
    let out = sway.output();
    assert!(!out.contains(PASTE_START), "type mode must not paste");
    // The text has more than 48 different characters, so this also tests a
    // keymap change in the middle of a run.
    assert_eq!(out, handy_type::text::normalize(&text));
}

#[test]
#[ignore]
fn type_mode_types_unicode_exactly() {
    let sway = Sway::start("unicode");
    let text = "Café, naïve, jalapeño — “quotes” ‘single’ … 😀 👍 日本語 €100";
    sway.run(&["--cps", "0"], text);
    assert_eq!(sway.output(), text);
}

#[test]
#[ignore]
fn type_mode_switches_keymaps_for_many_different_chars() {
    let sway = Sway::start("keymaps");
    let text: String = (0..600u32)
        .map(|i| char::from_u32(0x4e00 + i).unwrap())
        .collect();
    sway.run(&["--cps", "0"], &text);
    assert_eq!(sway.output(), text);
}

#[test]
#[ignore]
fn type_mode_types_5000_chars_exactly_and_saves_the_text() {
    let sway = Sway::start("long");
    let text: String = (0..14).map(|_| SENTENCE).collect::<Vec<_>>().join(" ");
    let text: String = text.chars().cycle().take(5000).collect();
    // Default speed, with the capped cps, over a long text.
    sway.run(&[], &text);
    assert_eq!(sway.output(), handy_type::text::normalize(&text));
    // The text was saved before typing, in the state directory of the run.
    let saved = std::fs::read_to_string(sway.dir.join("handy-type/last.txt")).unwrap();
    assert_eq!(saved, handy_type::text::normalize(&text));
}

#[test]
#[ignore]
fn type_mode_joins_lines() {
    let sway = Sway::start("lines");
    sway.run(&["--cps", "0"], "first line\nsecond line\n\nthird");
    assert_eq!(sway.output(), "first line second line third");
}

#[test]
#[ignore]
fn type_mode_is_reliable_over_many_runs() {
    let sway = Sway::start("repeat");
    let mut expected = String::new();
    for i in 0..15 {
        let text = format!("run {i}: {SENTENCE} ");
        sway.run(&["--cps", "0"], &text);
        expected.push_str(&text);
    }
    assert_eq!(sway.output(), expected);
}

#[test]
#[ignore]
fn type_mode_keeps_the_requested_speed() {
    let sway = Sway::start("speed");
    let text: String = SENTENCE.repeat(3); // about 530 characters
    let chars = text.chars().count() as f64;
    let took = sway.run(&["--cps", "1500"], &text).as_secs_f64();
    let expected = chars / 1500.0;
    eprintln!(
        "{chars} chars at 1500 cps: {:.0} ms (expected {:.0} ms)",
        took * 1000.0,
        expected * 1000.0
    );
    assert!(took >= expected * 0.95, "too fast: {took}");
    assert!(took <= expected + 0.25, "too slow: {took}");
    assert_eq!(sway.output(), text);

    let start = Instant::now();
    sway.run(&["--cps", "0"], &text);
    eprintln!(
        "{chars} chars at full speed: {:.0} ms",
        start.elapsed().as_secs_f64() * 1000.0
    );

    // At 100 cps the text would take 5 s. max_ms makes it end in 0.3 s.
    let took = sway
        .run(&["--cps", "100", "--max-ms", "300"], &text)
        .as_secs_f64();
    eprintln!("{chars} chars with max-ms 300: {:.0} ms", took * 1000.0);
    assert!(took >= 0.3 * 0.95, "too fast: {took}");
    assert!(took <= 0.3 + 0.25, "too slow: {took}");
    let all = sway.output();
    assert_eq!(all, text.repeat(3));
}

#[test]
#[ignore]
fn paste_mode_pastes_small_pieces_and_restores_clipboard() {
    let sway = Sway::start("paste");
    sway.wl("wl-copy", &[], Some("OLD-CLIPBOARD"));
    std::thread::sleep(Duration::from_millis(200));
    let took = sway.run(
        &["--mode", "paste", "--chunk", "10", "--cps", "0"],
        SENTENCE,
    );
    let out = sway.output();
    let pieces = out.matches(PASTE_START).count();
    eprintln!(
        "paste mode: {} chars in {pieces} pieces, {:.0} ms",
        SENTENCE.len(),
        took.as_secs_f64() * 1000.0
    );
    assert_eq!(pieces, SENTENCE.chars().count().div_ceil(10));
    assert_eq!(
        out.replace(PASTE_START, "").replace(PASTE_END, ""),
        SENTENCE
    );
    assert!(
        !out.contains("OLD-CLIPBOARD"),
        "the old clipboard leaked into the paste"
    );
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(sway.wl("wl-paste", &["-n"], None), "OLD-CLIPBOARD");
}
