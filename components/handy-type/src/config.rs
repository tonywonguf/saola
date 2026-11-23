//! Configuration: defaults, then the config file, then environment
//! variables, then command-line flags. A later source wins.
//!
//! Config file: `$XDG_CONFIG_HOME/handy-type/config` (default
//! `~/.config/handy-type/config`). One `key = value` per line. A line that
//! starts with `#` is a comment.
//!
//! | Key     | Env var             | Flag      | Default |
//! |---------|---------------------|-----------|---------|
//! | mode    | HANDY_TYPE_MODE     | --mode    | type    |
//! | cps     | HANDY_TYPE_CPS      | --cps     | 400     |
//! | max_ms  | HANDY_TYPE_MAX_MS   | --max-ms  | 800     |
//! | chunk   | HANDY_TYPE_CHUNK    | --chunk   | 4       |
//! | settle_ms | HANDY_TYPE_SETTLE_MS | --settle-ms | 40  |
//! | max_cps | HANDY_TYPE_MAX_CPS  | --max-cps | 1500    |

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Press one virtual key for each character.
    Type,
    /// Paste small pieces through the clipboard with Ctrl+Shift+V.
    Paste,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub mode: Mode,
    /// Characters per second. 0 means as fast as `max_cps` allows.
    pub cps: u32,
    /// The highest speed for any text, in characters per second. Never
    /// above `HARD_MAX_CPS`.
    pub max_cps: u32,
    /// The longest time that one text may take to type, in milliseconds.
    /// A long text is typed faster than `cps` so that it ends in time.
    /// 0 means no limit.
    pub max_ms: u64,
    /// Characters in each piece in paste mode.
    pub chunk: usize,
    /// Milliseconds to wait after each keymap change, before the first key.
    pub settle_ms: u64,
    pub debug: bool,
    pub dry_run: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Type,
            cps: 400,
            max_cps: DEFAULT_MAX_CPS,
            max_ms: 800,
            chunk: 200,
            settle_ms: 40,
            debug: false,
            dry_run: false,
        }
    }
}

/// The default of `max_cps`.
pub const DEFAULT_MAX_CPS: u32 = 1500;
/// The highest permitted speed, whatever the config says. Faster input can
/// fill the buffer of the target app, and the compositor then disconnects
/// that app.
pub const HARD_MAX_CPS: u32 = 3000;

impl Config {
    /// The speed for a text of `chars` characters: `cps`, or faster if the
    /// text would otherwise take longer than `max_ms`. Never above
    /// `max_cps`, and never 0: `cps` 0 means `max_cps`.
    pub fn effective_cps(&self, chars: usize) -> u32 {
        let cap = self.max_cps.clamp(1, HARD_MAX_CPS);
        if self.cps == 0 {
            return cap;
        }
        if self.max_ms == 0 {
            return self.cps.min(cap);
        }
        let needed = (chars as u64 * 1000).div_ceil(self.max_ms);
        (self.cps as u64).max(needed).min(cap as u64) as u32
    }

    /// Sets one key. Returns an error message for an unknown key or a bad
    /// value.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let value = value.trim();
        match key.trim() {
            "mode" => {
                self.mode = match value {
                    "type" => Mode::Type,
                    "paste" => Mode::Paste,
                    _ => return Err(format!("mode must be 'type' or 'paste', not '{value}'")),
                }
            }
            "cps" => {
                let cps: u32 = value
                    .parse()
                    .map_err(|_| format!("cps must be a number, not '{value}'"))?;
                self.cps = cps.min(HARD_MAX_CPS);
            }
            "max_cps" => {
                let n: u32 = value
                    .parse()
                    .map_err(|_| format!("max_cps must be a number, not '{value}'"))?;
                self.max_cps = n.clamp(1, HARD_MAX_CPS);
            }
            "chunk" => {
                let n: usize = value
                    .parse()
                    .map_err(|_| format!("chunk must be a number, not '{value}'"))?;
                self.chunk = n.max(1);
            }
            "settle_ms" => {
                let n: u64 = value
                    .parse()
                    .map_err(|_| format!("settle_ms must be a number, not '{value}'"))?;
                self.settle_ms = n.min(1000);
            }
            "max_ms" => {
                self.max_ms = value
                    .parse()
                    .map_err(|_| format!("max_ms must be a number, not '{value}'"))?;
            }
            other => return Err(format!("unknown key '{other}'")),
        }
        Ok(())
    }

    /// Applies a config file text. Bad lines are reported and skipped.
    pub fn apply_file(&mut self, text: &str) -> Vec<String> {
        let mut errors = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            match line.split_once('=') {
                Some((k, v)) => {
                    if let Err(e) = self.set(k, v) {
                        errors.push(format!("config line {}: {e}", n + 1));
                    }
                }
                None => errors.push(format!("config line {}: expected 'key = value'", n + 1)),
            }
        }
        errors
    }

    /// Applies environment variables from the given lookup function.
    pub fn apply_env(&mut self, get: impl Fn(&str) -> Option<String>) -> Vec<String> {
        let mut errors = Vec::new();
        for (var, key) in [
            ("HANDY_TYPE_MODE", "mode"),
            ("HANDY_TYPE_CPS", "cps"),
            ("HANDY_TYPE_CHUNK", "chunk"),
            ("HANDY_TYPE_SETTLE_MS", "settle_ms"),
            ("HANDY_TYPE_MAX_MS", "max_ms"),
            ("HANDY_TYPE_MAX_CPS", "max_cps"),
        ] {
            if let Some(v) = get(var)
                && let Err(e) = self.set(key, &v)
            {
                errors.push(format!("{var}: {e}"));
            }
        }
        if get("HANDY_TYPE_DEBUG").is_some() {
            self.debug = true;
        }
        errors
    }
}

/// The path of the config file.
pub fn config_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("handy-type").join("config"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults() {
        let c = Config::default();
        assert_eq!(c.mode, Mode::Type);
        assert_eq!((c.cps, c.max_ms), (400, 800));
    }

    #[test]
    fn short_text_uses_cps_and_long_text_ends_in_max_ms() {
        let c = Config::default();
        assert_eq!(c.effective_cps(60), 400); // 150 ms
        assert_eq!(c.effective_cps(320), 400); // exactly 800 ms
        assert_eq!(c.effective_cps(800), 1000); // 800 ms
        assert_eq!(c.effective_cps(1_000_000), DEFAULT_MAX_CPS);
    }

    #[test]
    fn no_limit_and_full_speed() {
        let mut c = Config::default();
        c.set("max_ms", "0").unwrap();
        assert_eq!(c.effective_cps(5000), 400);
        c.set("cps", "0").unwrap();
        c.set("max_ms", "800").unwrap();
        // cps 0 is "as fast as allowed", which is the cap, never unlimited.
        assert_eq!(c.effective_cps(5000), DEFAULT_MAX_CPS);
    }

    #[test]
    fn max_cps_is_capped_and_hard_capped() {
        let mut c = Config::default();
        c.set("max_cps", "800").unwrap();
        assert_eq!(c.effective_cps(1_000_000), 800);
        c.set("max_cps", "999999").unwrap();
        assert_eq!(c.max_cps, HARD_MAX_CPS);
        assert_eq!(c.effective_cps(1_000_000), HARD_MAX_CPS);
        c.set("cps", "0").unwrap();
        assert_eq!(c.effective_cps(1), HARD_MAX_CPS);
        // cps above the cap, with no max_ms, is cut to the cap
        c.set("max_cps", "1000").unwrap();
        c.set("cps", "2500").unwrap();
        c.set("max_ms", "0").unwrap();
        assert_eq!(c.effective_cps(10), 1000);
    }

    #[test]
    fn file_sets_values_and_skips_comments() {
        let mut c = Config::default();
        let errors = c.apply_file("# comment\n\nmode = paste\ncps=800\n chunk = 6 \n");
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((c.mode, c.cps, c.chunk), (Mode::Paste, 800, 6));
    }

    #[test]
    fn file_reports_bad_lines_and_keeps_good_ones() {
        let mut c = Config::default();
        let errors = c.apply_file("cps = fast\nnonsense\ncolor = red\nchunk = 2\n");
        assert_eq!(errors.len(), 3);
        assert_eq!(c.cps, 400);
        assert_eq!(c.chunk, 2);
    }

    #[test]
    fn env_overrides_file() {
        let mut c = Config::default();
        c.apply_file("cps = 800\n");
        c.apply_env(|k| (k == "HANDY_TYPE_CPS").then(|| "300".to_string()));
        assert_eq!(c.cps, 300);
    }

    #[test]
    fn limits() {
        let mut c = Config::default();
        c.set("cps", "999999").unwrap();
        assert_eq!(c.cps, HARD_MAX_CPS);
        c.set("chunk", "0").unwrap();
        assert_eq!(c.chunk, 1);
        c.set("settle_ms", "5000").unwrap();
        assert_eq!(c.settle_ms, 1000);
    }

    #[test]
    fn settle_from_file_and_env() {
        let mut c = Config::default();
        assert_eq!(c.settle_ms, 40);
        c.apply_file("settle_ms = 25\n");
        assert_eq!(c.settle_ms, 25);
        c.apply_env(|k| (k == "HANDY_TYPE_SETTLE_MS").then(|| "60".to_string()));
        assert_eq!(c.settle_ms, 60);
    }
}
