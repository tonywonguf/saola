//! The saved text: before handy-type types anything, it writes the text to
//! `last.txt` in the state directory, so that a failed or misdirected run
//! never loses a dictation. The last `KEEP` texts are kept: `last.txt` is the
//! newest, then `last-1.txt` (the one before), up to `last-19.txt`.
//!
//! The files hold the dictated text, so they are private: the directory has
//! mode 700 and each file mode 600. The run log never holds text.

use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// How many texts are kept.
pub const KEEP: usize = 20;

/// `$XDG_STATE_HOME/handy-type` (default `~/.local/state/handy-type`).
pub fn state_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(base.join("handy-type"))
}

fn file(dir: &Path, n: usize) -> PathBuf {
    if n == 0 {
        dir.join("last.txt")
    } else {
        dir.join(format!("last-{n}.txt"))
    }
}

/// Saves `text` as the newest text. The write goes to a temporary file
/// and is renamed, so a reader never sees half a text.
pub fn save_text(dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let tmp = dir.join(format!("last.txt.tmp{}", std::process::id()));
    let result = (|| {
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        // Shift the older texts: last-18 -> last-19, ..., last -> last-1.
        for n in (0..KEEP - 1).rev() {
            let from = file(dir, n);
            if from.exists() {
                let _ = std::fs::rename(&from, file(dir, n + 1));
            }
        }
        std::fs::rename(&tmp, file(dir, 0))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// The text from `n` runs ago (0 is the newest), if there is one.
pub fn read_text(dir: &Path, n: usize) -> Option<String> {
    if n >= KEEP {
        return None;
    }
    std::fs::read_to_string(file(dir, n)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn tmpdir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("handy-type-state-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn saves_private_and_reads_back() {
        let d = tmpdir("a");
        save_text(&d, "hello").unwrap();
        assert_eq!(read_text(&d, 0).as_deref(), Some("hello"));
        let mode = std::fs::metadata(d.join("last.txt"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let dmode = std::fs::metadata(&d).unwrap().permissions().mode();
        assert_eq!(dmode & 0o777, 0o700);
        // no temporary file is left
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keeps_the_last_twenty() {
        let d = tmpdir("b");
        for i in 0..25 {
            save_text(&d, &format!("text {i}")).unwrap();
        }
        assert_eq!(read_text(&d, 0).as_deref(), Some("text 24"));
        assert_eq!(read_text(&d, 1).as_deref(), Some("text 23"));
        assert_eq!(read_text(&d, 19).as_deref(), Some("text 5"));
        assert_eq!(read_text(&d, 20), None);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), KEEP);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn empty_dir_has_no_text() {
        let d = tmpdir("c");
        assert_eq!(read_text(&d, 0), None);
    }
}
