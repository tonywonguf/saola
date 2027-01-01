use std::io::{IsTerminal, Read, Write};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

use handy_type::config::{self, Config, Mode};
use handy_type::{keymap, state, text, wl};

const HELP: &str = "\
handy-type: type text into the focused Wayland window, fast.

Usage: handy-type [OPTIONS] [TEXT...]
       echo TEXT | handy-type [OPTIONS]

The text is joined into one line. Handy calls this program with the text as
its only argument (paste method \"External Script\").

Options:
  --mode type|paste  type: one virtual key per character (default).
                     paste: small pieces through the clipboard.
  --cps N            characters per second, 0 = as fast as allowed (default 400)
  --max-ms N         the longest time for one text; a long text is typed faster
                     so that it ends in time, 0 = no limit (default 800)
  --chunk N          characters per piece in paste mode (default 200)
  --max-cps N        the highest typing speed, never above 3000 (default 1500)
  --last             print the last saved text and exit (see below)
  --settle-ms N      wait after a keyboard map change, before the first key (default 40)
  --dry-run          print the plan, do not type
  --debug            print a summary to stderr
  -h, --help         print this help
  -V, --version      print the version

Config file: ~/.config/handy-type/config (key = value: mode, cps, max_cps,
max_ms, chunk, settle_ms). Env vars: HANDY_TYPE_MODE, HANDY_TYPE_CPS,
HANDY_TYPE_MAX_CPS, HANDY_TYPE_MAX_MS, HANDY_TYPE_CHUNK, HANDY_TYPE_SETTLE_MS,
HANDY_TYPE_DEBUG. A run log with counts (never the text) is kept in
~/.local/state/handy-type/runs.log.

Before it types, handy-type saves the text (private, mode 600) to
~/.local/state/handy-type/last.txt. The 20 newest texts are kept (last-1.txt
is the one before). If a dictation went to the wrong window or failed, run
handy-type --last to get it back.
";

/// Every option that the program knows. Any other argument is text.
const OPTIONS: &[&str] = &[
    "--",
    "--help",
    "--version",
    "--debug",
    "--dry-run",
    "--mode",
    "--cps",
    "--max-ms",
    "--chunk",
    "--settle-ms",
    "--max-cps",
    "--last",
];

fn parse_args(cfg: &mut Config, args: &[String]) -> Result<Option<String>, String> {
    let mut words = Vec::new();
    let mut i = 0;
    let mut only_text = false;
    while i < args.len() {
        let a = &args[i];
        // Handy passes the whole dictation as one argument. An argument with
        // whitespace, or one that is not a known option, is text, so that a
        // dictation that starts with "--" is still typed.
        let is_option = a == "-h" || a == "-V" || OPTIONS.contains(&a.as_str());
        if only_text || !is_option {
            words.push(a.clone());
        } else if a == "--" {
            only_text = true;
        } else if a == "-h" || a == "--help" {
            print!("{HELP}");
            std::process::exit(0);
        } else if a == "-V" || a == "--version" {
            println!("handy-type {}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0);
        } else if a == "--debug" {
            cfg.debug = true;
        } else if a == "--last" {
            let dir = state::state_dir().ok_or("no HOME or XDG_STATE_HOME")?;
            return match state::read_text(&dir, 0) {
                Some(t) => {
                    print!("{t}");
                    std::process::exit(0);
                }
                None => Err("no saved text yet".to_string()),
            };
        } else if a == "--dry-run" {
            cfg.dry_run = true;
        } else if let Some(key) = [
            "--mode",
            "--cps",
            "--max-ms",
            "--chunk",
            "--settle-ms",
            "--max-cps",
        ]
        .iter()
        .find(|k| a == *k)
        {
            i += 1;
            let value = args.get(i).ok_or(format!("{key} needs a value"))?;
            cfg.set(&key[2..].replace('-', "_"), value)?;
        }
        i += 1;
    }
    Ok(if words.is_empty() {
        None
    } else {
        Some(words.join(" "))
    })
}

/// How long a clipboard program may take before it is killed.
const CLIPBOARD_TIMEOUT: Duration = Duration::from_millis(500);

/// Runs a program and returns its stdout, or None when it fails or runs
/// longer than `timeout` (then it is killed). A clipboard owner that hangs
/// must not hang handy-type.
fn output_within(cmd: &str, args: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let buf = reader.join().ok()?;
    status.filter(|s| s.success()).map(|_| buf)
}

/// Saves the clipboard as (mime type, bytes). Text types come first. Only
/// one type is saved. Each program gets `CLIPBOARD_TIMEOUT`.
fn save_clipboard() -> Option<(String, Vec<u8>)> {
    let list = output_within("wl-paste", &["--list-types"], CLIPBOARD_TIMEOUT)?;
    let types: Vec<String> = String::from_utf8_lossy(&list)
        .lines()
        .map(str::to_string)
        .collect();
    let mime = types
        .iter()
        .find(|t| t.starts_with("text/plain"))
        .or_else(|| types.first())?
        .clone();
    let data = output_within("wl-paste", &["-n", "-t", &mime], CLIPBOARD_TIMEOUT)?;
    (!data.is_empty()).then_some((mime, data))
}

/// Puts saved clipboard content back, or clears the clipboard when nothing
/// was saved (so that the last pasted piece does not stay on it). wl-copy
/// keeps serving the content after we exit. The restored content is marked
/// sensitive, so that a clipboard history does not store it a second time.
fn restore_clipboard(saved: Option<&(String, Vec<u8>)>) {
    let Some(saved) = saved else {
        let _ = Command::new("wl-copy")
            .arg("--clear")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        return;
    };
    if let Ok(mut child) = Command::new("wl-copy")
        .args(["--sensitive", "--type", &saved.0])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(&saved.1);
        }
        let _ = child.wait();
    }
}

/// The result of one method: done, failed before any output (another
/// method may try), or failed after some output (no other method may try,
/// because the text would then appear twice).
enum Outcome {
    Done(wl::Stats),
    NothingSent(String),
    PartlySent(String),
}

fn connect(cfg: &Config, paste: bool, chars: usize) -> Result<wl::Session, String> {
    let mut s = wl::Session::connect(paste)?;
    s.settle = Duration::from_millis(cfg.settle_ms);
    s.set_deadline_for(chars);
    Ok(s)
}

fn run_type(text: &str, cfg: &Config) -> Outcome {
    let mut s = match connect(cfg, false, text.chars().count()) {
        Ok(s) => s,
        Err(e) => return Outcome::NothingSent(e),
    };
    match s.type_text(text, cfg.cps) {
        Ok(()) => Outcome::Done(s.stats),
        Err(e) if s.stats.keys == 0 => Outcome::NothingSent(e),
        Err(e) => Outcome::PartlySent(e),
    }
}

fn run_paste(text: &str, cfg: &Config) -> Outcome {
    let saved = save_clipboard();
    let outcome = match connect(cfg, true, text.chars().count()) {
        Err(e) => Outcome::NothingSent(e),
        Ok(mut s) => match s.paste_text(text, cfg.chunk, cfg.cps) {
            Ok(()) => Outcome::Done(s.stats),
            Err(e) if s.stats.pieces == 0 => Outcome::NothingSent(e),
            Err(e) => Outcome::PartlySent(e),
        },
    };
    restore_clipboard(saved.as_ref());
    outcome
}

/// A named way to put the text into the focused window.
type Method = (&'static str, fn(&str, &Config) -> Outcome);

fn run(text: &str, cfg: &Config) -> Result<(&'static str, wl::Stats), String> {
    let mut errors = Vec::new();
    let methods: &[Method] = match cfg.mode {
        Mode::Type => &[("type", run_type), ("paste", run_paste)],
        Mode::Paste => &[("paste", run_paste)],
    };
    for (name, method) in methods {
        match method(text, cfg) {
            Outcome::Done(stats) => return Ok((name, stats)),
            Outcome::NothingSent(e) => errors.push(format!("{name}: {e}")),
            Outcome::PartlySent(e) => {
                errors.push(format!("{name}: {e} (stopped after part of the text)"));
                return Err(errors.join("; "));
            }
        }
    }
    Err(errors.join("; "))
}

/// Appends one line with counts (never the text) to the run log.
fn log_run(line: &str) {
    let Some(dir) = state::state_dir() else {
        return;
    };
    let path = dir.join("runs.log");
    let _ = std::fs::create_dir_all(&dir);
    if std::fs::metadata(&path)
        .map(|m| m.len() > 512 * 1024)
        .unwrap_or(false)
    {
        let _ = std::fs::rename(&path, dir.join("runs.log.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "{secs} {line}");
    }
}

/// Clears the arguments in the memory of this process. Handy gives the text as
/// an argument, and each user of the computer can read the arguments of a
/// process (`/proc/PID/cmdline`) for as long as it types. The program name
/// stays. Call this after the arguments are copied.
fn clear_args() {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return;
    };
    // proc_pid_stat(5): field 2 is the name in parentheses, and it can hold
    // spaces. Fields 48 and 49 are the start and the end of the arguments.
    let Some((_, rest)) = stat.rsplit_once(')') else {
        return;
    };
    let field = |n: usize| rest.split_whitespace().nth(n - 3)?.parse::<usize>().ok();
    let (Some(start), Some(end)) = (field(48), field(49)) else {
        return;
    };
    let name = std::env::args_os().next().map_or(0, |a| a.len() + 1);
    if start == 0 || start + name >= end {
        return;
    }
    // SAFETY: the kernel put the arguments at start..end, in writable memory
    // of this process. The program has its own copies and only one thread.
    unsafe { std::ptr::write_bytes((start + name) as *mut u8, 0, end - start - name) };
}

/// Reads the text from stdin. Stops at the end of the input, or when no
/// data comes for 2 s, so that an open pipe that never sends anything does
/// not hang the program.
fn read_stdin() -> String {
    use std::os::fd::AsRawFd;
    let mut stdin = std::io::stdin().lock();
    let fd = stdin.as_raw_fd();
    let mut bytes = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: pfd is a valid pollfd for the duration of the call.
        if unsafe { libc::poll(&mut pfd, 1, 2000) } <= 0 {
            break;
        }
        match stdin.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => bytes.extend_from_slice(&buf[..n]),
        }
        if bytes.len() > 4 * 1024 * 1024 {
            break;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Exits the process with code 1 when the run takes longer than the global
/// deadline, whatever blocks. The text is already saved.
fn start_watchdog(chars: usize) {
    let limit = wl::deadline_for(chars) + Duration::from_secs(5);
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        eprintln!(
            "handy-type: stopped after {} s, run handy-type --last for the text",
            limit.as_secs()
        );
        log_run(&format!("failed chars={chars} error=watchdog"));
        std::process::exit(1);
    });
}

fn main() -> ExitCode {
    let mut cfg = Config::default();
    let mut warnings = Vec::new();
    if let Some(path) = config::config_path()
        && let Ok(file) = std::fs::read_to_string(&path)
    {
        warnings.extend(cfg.apply_file(&file));
    }
    warnings.extend(cfg.apply_env(|k| std::env::var(k).ok()));
    let args: Vec<String> = std::env::args().skip(1).collect();
    clear_args();
    let raw = match parse_args(&mut cfg, &args) {
        Ok(Some(t)) => t,
        Ok(None) => {
            if std::io::stdin().is_terminal() {
                eprint!("{HELP}");
                return ExitCode::from(2);
            }
            read_stdin()
        }
        Err(e) => {
            eprintln!("handy-type: {e}\nRun handy-type --help for the options.");
            return ExitCode::from(2);
        }
    };
    for w in &warnings {
        eprintln!("handy-type: {w}");
    }
    let text = text::normalize(&raw);
    if text.is_empty() {
        return ExitCode::SUCCESS;
    }
    // From here on, cps is the real speed for this text.
    cfg.cps = cfg.effective_cps(text.chars().count());
    if cfg.dry_run {
        let chars = text.chars().count();
        println!("mode: {:?}", cfg.mode);
        println!("characters: {chars}");
        println!("cps: {}", cfg.cps);
        if cfg.cps > 0 {
            println!(
                "expected time: {:.0} ms",
                chars as f64 * 1000.0 / cfg.cps as f64
            );
        }
        println!(
            "keymaps: {}",
            keymap::segments(&text, keymap::MAX_CHARS).len()
        );
        println!("paste pieces: {}", text::chunks(&text, cfg.chunk).len());
        println!("text: {text}");
        return ExitCode::SUCCESS;
    }
    // Save the text first: if typing fails, or goes to the wrong window,
    // `handy-type --last` gets it back.
    match state::state_dir() {
        Some(dir) => {
            if let Err(e) = state::save_text(&dir, &text) {
                eprintln!("handy-type: cannot save the text: {e}");
            }
        }
        None => eprintln!("handy-type: cannot save the text: no HOME or XDG_STATE_HOME"),
    }
    start_watchdog(text.chars().count());
    let started = Instant::now();
    let result = run(&text, &cfg);
    let ms = started.elapsed().as_millis();
    let chars = text.chars().count();
    match result {
        Ok((how, stats)) => {
            let line = format!(
                "ok how={how} chars={chars} ms={ms} cps={} keys={} pieces={} extra_presses={} keymaps={}",
                cfg.cps, stats.keys, stats.pieces, stats.extra_presses, stats.keymaps
            );
            if cfg.debug {
                eprintln!("handy-type: {line}");
            }
            log_run(&line);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("handy-type: failed: {e}; the text is saved, run handy-type --last");
            log_run(&format!("failed chars={chars} ms={ms} error={e}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn text_and_flags() {
        let mut c = Config::default();
        let t = parse_args(
            &mut c,
            &args(&["--mode", "paste", "--cps", "0", "hello", "world"]),
        )
        .unwrap();
        assert_eq!(t.as_deref(), Some("hello world"));
        assert_eq!((c.mode, c.cps), (Mode::Paste, 0));
    }

    #[test]
    fn double_dash_ends_options() {
        let mut c = Config::default();
        let t = parse_args(&mut c, &args(&["--", "--mode", "-h"])).unwrap();
        assert_eq!(t.as_deref(), Some("--mode -h"));
        assert_eq!(c.mode, Mode::Type);
    }

    #[test]
    fn text_with_leading_dash_word_is_text() {
        let mut c = Config::default();
        let t = parse_args(&mut c, &args(&["-1 degrees"])).unwrap();
        assert_eq!(t.as_deref(), Some("-1 degrees"));
    }

    #[test]
    fn missing_or_bad_value() {
        let mut c = Config::default();
        assert!(parse_args(&mut c, &args(&["--cps"])).is_err());
        assert!(parse_args(&mut c, &args(&["--mode", "fly"])).is_err());
    }

    #[test]
    fn unknown_options_and_dictations_with_dashes_are_text() {
        let mut c = Config::default();
        let t = parse_args(&mut c, &args(&["--verbose please, and --cps too"])).unwrap();
        assert_eq!(t.as_deref(), Some("--verbose please, and --cps too"));
        let t = parse_args(&mut c, &args(&["--speed"])).unwrap();
        assert_eq!(t.as_deref(), Some("--speed"));
        assert_eq!(c, Config::default());
    }

    #[test]
    fn settle_flag() {
        let mut c = Config::default();
        parse_args(&mut c, &args(&["--settle-ms", "15", "hi"])).unwrap();
        assert_eq!(c.settle_ms, 15);
    }

    #[test]
    fn no_text_means_stdin() {
        let mut c = Config::default();
        assert_eq!(parse_args(&mut c, &args(&["--debug"])).unwrap(), None);
        assert!(c.debug);
    }

    #[test]
    fn max_cps_flag() {
        let mut c = Config::default();
        parse_args(&mut c, &args(&["--max-cps", "99999", "hi"])).unwrap();
        assert_eq!(c.max_cps, config::HARD_MAX_CPS);
    }

    #[test]
    fn hung_program_is_killed_after_the_timeout() {
        let started = Instant::now();
        let out = output_within("sleep", &["5"], Duration::from_millis(200));
        assert!(out.is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn program_output_is_returned() {
        let out = output_within("echo", &["hi"], Duration::from_secs(2));
        assert_eq!(out.as_deref(), Some(&b"hi\n"[..]));
    }
}
