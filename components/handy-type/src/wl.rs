//! The Wayland session: one connection, one virtual keyboard and, in paste
//! mode, one data-control device for the clipboard.
//!
//! Protocols:
//! - `zwp_virtual_keyboard_manager_v1`: send key presses with our own keymap.
//! - `zwlr_data_control_manager_v1`: own the clipboard without a window, and
//!   get a `send` event when an app reads it.

use std::fs::File;
use std::io::{ErrorKind, Write};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use wayland_client::backend::WaylandError;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_callback::{self, WlCallback},
    wl_registry,
    wl_seat::WlSeat,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, event_created_child};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

use crate::keymap::{self, PasteMap};
use crate::text;

/// `wl_keyboard.keymap_format.xkb_v1`
const KEYMAP_FORMAT_XKB_V1: u32 = 1;
/// Time to wait for an app to read one pasted piece. A normal read takes
/// less than 10 ms. The key press is sent only once for each piece: a second
/// press while the first one is still pending would paste the piece twice,
/// and a late read could get the next piece. A slow app gets time instead,
/// and when it never reads, paste mode stops with an error.
const READ_TIMEOUT: Duration = Duration::from_millis(3000);
/// This mime type tells clipboard managers (KDE convention, also used by
/// wl-clipboard's --sensitive) not to store the content in the history.
const NO_STORE_MIME: &str = "x-kde-passwordManagerHint";
/// The base time for the global deadline of one run, and the extra time for
/// each character.
const DEADLINE_BASE: Duration = Duration::from_secs(10);
const DEADLINE_PER_CHAR: Duration = Duration::from_millis(10);
/// Queued requests are sent after this many characters at the latest, so
/// that a fast run never builds a large output buffer.
const FLUSH_EVERY: u64 = 32;
const MIME_TYPES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain",
    "UTF8_STRING",
    "TEXT",
    "STRING",
];

/// The bytes of one pasted piece and its number.
struct Piece {
    id: u64,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct State {
    /// The number of the last piece that an app read.
    last_read: u64,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwpVirtualKeyboardManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardManagerV1,
        _: <ZwpVirtualKeyboardManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwpVirtualKeyboardV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwpVirtualKeyboardV1,
        _: <ZwpVirtualKeyboardV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwlrDataControlManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlManagerV1,
        _: <ZwlrDataControlManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ZwlrDataControlDeviceV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        _: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(State, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}
impl Dispatch<ZwlrDataControlOfferV1, ()> for State {
    fn event(
        _: &mut Self,
        offer: &ZwlrDataControlOfferV1,
        _: <ZwlrDataControlOfferV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // We never read offers. Destroy them, so that they do not pile up.
        offer.destroy();
    }
}
impl Dispatch<ZwlrDataControlSourceV1, Piece> for State {
    fn event(
        state: &mut Self,
        source: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        piece: &Piece,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_source_v1::Event::Send { fd, mime_type } => {
                let mut file = File::from(fd);
                if mime_type == NO_STORE_MIME {
                    // A clipboard manager asks for the hint. This is not an
                    // app that pastes the piece.
                    let _ = file.write_all(b"secret");
                } else {
                    let _ = file.write_all(&piece.bytes);
                    state.last_read = state.last_read.max(piece.id);
                }
            }
            zwlr_data_control_source_v1::Event::Cancelled => source.destroy(),
            _ => {}
        }
    }
}

/// The `done` flag of a `sync` callback (see `Session::roundtrip`).
impl Dispatch<WlCallback, Arc<AtomicBool>> for State {
    fn event(
        _: &mut Self,
        _: &WlCallback,
        _: wl_callback::Event,
        done: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        done.store(true, Ordering::SeqCst);
    }
}

/// Counts for the run summary.
#[derive(Default, Debug)]
pub struct Stats {
    pub keys: u64,
    pub pieces: u64,
    pub extra_presses: u64,
    pub keymaps: u64,
}

pub struct Session {
    conn: Connection,
    queue: EventQueue<State>,
    qh: QueueHandle<State>,
    state: State,
    vk: ZwpVirtualKeyboardV1,
    clipboard: Option<(ZwlrDataControlManagerV1, ZwlrDataControlDeviceV1)>,
    start: Instant,
    next_piece: u64,
    pub stats: Stats,
    /// The wait after each keymap change, before the first key. Without it,
    /// the focused app can drop the keys of a new virtual keyboard while it
    /// loads the keymap. The e2e tests measured 20 ms as the lowest safe
    /// value in a headless sway.
    pub settle: Duration,
    /// The time after which every wait fails.
    deadline: Instant,
}

/// The default value of `Session::settle`.
pub const DEFAULT_SETTLE: Duration = Duration::from_millis(40);

/// The global deadline for a text of `chars` characters.
pub fn deadline_for(chars: usize) -> Duration {
    DEADLINE_BASE + DEADLINE_PER_CHAR * chars.min(1_000_000) as u32
}

fn err(context: &str, e: impl std::fmt::Display) -> String {
    format!("{context}: {e}")
}

impl Session {
    /// Connects to the compositor from `WAYLAND_DISPLAY`. With `paste`
    /// true, it also gets the clipboard device.
    pub fn connect(paste: bool) -> Result<Self, String> {
        let conn = Connection::connect_to_env().map_err(|e| err("cannot connect to Wayland", e))?;
        let (globals, queue) = registry_queue_init::<State>(&conn)
            .map_err(|e| err("cannot read Wayland globals", e))?;
        let qh = queue.handle();
        let seat: WlSeat = globals
            .bind(&qh, 1..=7, ())
            .map_err(|_| "the compositor has no seat".to_string())?;
        let manager: ZwpVirtualKeyboardManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .map_err(|_| "the compositor has no virtual keyboard protocol".to_string())?;
        let vk = manager.create_virtual_keyboard(&seat, &qh, ());
        let clipboard = if paste {
            let m: ZwlrDataControlManagerV1 = globals
                .bind(&qh, 1..=2, ())
                .map_err(|_| "the compositor has no data-control protocol".to_string())?;
            let d = m.get_data_device(&seat, &qh, ());
            Some((m, d))
        } else {
            None
        };
        let mut session = Session {
            conn,
            queue,
            qh,
            state: State::default(),
            vk,
            clipboard,
            start: Instant::now(),
            next_piece: 0,
            stats: Stats::default(),
            settle: DEFAULT_SETTLE,
            deadline: Instant::now() + DEADLINE_BASE,
        };
        session.roundtrip()?;
        Ok(session)
    }

    /// Sets the global deadline for a text of `chars` characters: 10 s plus
    /// 10 ms for each character, counted from now. Past it, every wait
    /// fails.
    pub fn set_deadline_for(&mut self, chars: usize) {
        self.deadline = Instant::now() + deadline_for(chars);
    }

    fn check_deadline(&self) -> Result<(), String> {
        if Instant::now() >= self.deadline {
            Err("deadline passed, the compositor does not answer".to_string())
        } else {
            Ok(())
        }
    }

    /// Waits for the compositor to handle every request. Unlike the
    /// library roundtrip, this one stops at the deadline.
    fn roundtrip(&mut self) -> Result<(), String> {
        let done = Arc::new(AtomicBool::new(false));
        let _cb = self.conn.display().sync(&self.qh, done.clone());
        while !done.load(Ordering::SeqCst) {
            self.check_deadline()?;
            self.flush()?;
            self.queue
                .dispatch_pending(&mut self.state)
                .map_err(|e| err("Wayland dispatch failed", e))?;
            if done.load(Ordering::SeqCst) {
                break;
            }
            self.wait_readable(Duration::from_millis(100))?;
        }
        Ok(())
    }

    /// Waits up to `timeout` for data from the compositor, then reads it.
    fn wait_readable(&mut self, timeout: Duration) -> Result<(), String> {
        if let Some(guard) = self.queue.prepare_read() {
            let mut pfd = libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let ms = timeout.as_millis().clamp(1, i32::MAX as u128) as i32;
            // SAFETY: pfd is a valid pollfd for the duration of the call.
            let ready = unsafe { libc::poll(&mut pfd, 1, ms) };
            if ready > 0 {
                match guard.read() {
                    Ok(_) => {}
                    Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(e) => return Err(err("Wayland read failed", e)),
                }
            }
        }
        Ok(())
    }

    /// Sends all queued requests. Waits while the socket is full.
    fn flush(&mut self) -> Result<(), String> {
        loop {
            self.check_deadline()?;
            match self.conn.flush() {
                Ok(()) => return Ok(()),
                Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {
                    let fd = self.conn.as_fd();
                    let mut pfd = libc::pollfd {
                        fd: fd.as_raw_fd(),
                        events: libc::POLLOUT,
                        revents: 0,
                    };
                    // SAFETY: pfd is a valid pollfd for the duration of the call.
                    unsafe { libc::poll(&mut pfd, 1, 100) };
                }
                Err(e) => return Err(err("Wayland flush failed", e)),
            }
        }
    }

    fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    /// Gives the virtual keyboard a new keymap, then waits `settle`.
    /// Returns the time that it waited.
    fn load_keymap(&mut self, xkb: &str) -> Result<Duration, String> {
        // SAFETY: memfd_create returns a new fd or -1; we take ownership of it.
        let raw = unsafe { libc::memfd_create(c"handy-type-keymap".as_ptr(), libc::MFD_CLOEXEC) };
        if raw < 0 {
            return Err(err("memfd_create failed", std::io::Error::last_os_error()));
        }
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut file = File::from(fd);
        let mut bytes = xkb.as_bytes().to_vec();
        bytes.push(0);
        file.write_all(&bytes)
            .map_err(|e| err("cannot write keymap", e))?;
        self.vk
            .keymap(KEYMAP_FORMAT_XKB_V1, file.as_fd(), bytes.len() as u32);
        self.stats.keymaps += 1;
        // Wait until the compositor has the keymap, then give the focused
        // app time to load it.
        self.roundtrip()?;
        std::thread::sleep(self.settle);
        Ok(self.settle)
    }

    /// Sleeps until `done` characters are due at `cps` characters per
    /// second since `start`. Sends queued requests first.
    fn pace(&mut self, start: Instant, done: u64, cps: u32) -> Result<(), String> {
        if cps == 0 {
            return Ok(());
        }
        let due = start + Duration::from_secs_f64(done as f64 / cps as f64);
        let now = Instant::now();
        self.check_deadline()?;
        if due > now {
            self.flush()?;
            std::thread::sleep((due - now).min(Duration::from_secs(1)));
        }
        Ok(())
    }

    /// Types the text with one key press for each character.
    pub fn type_text(&mut self, text: &str, cps: u32) -> Result<(), String> {
        self.type_on(keymap::TEXT_CODES, text, cps)
    }

    /// Types the text with the characters on the given evdev codes. Tests
    /// use this to measure which codes are safe.
    pub fn type_on(&mut self, evdev_codes: &[u32], text: &str, cps: u32) -> Result<(), String> {
        let start = Instant::now();
        // Time spent on keymap waits does not count for the speed.
        let mut paused = Duration::ZERO;
        let mut done = 0u64;
        for segment in keymap::segments(text, evdev_codes.len()) {
            let map = keymap::typing_map_on(evdev_codes, segment.chars());
            paused += self.load_keymap(&map.xkb)?;
            for c in segment.chars() {
                let code = map.codes[&c];
                let t = self.time();
                self.vk.key(t, code, 1);
                self.vk.key(t, code, 0);
                self.stats.keys += 1;
                done += 1;
                if done.is_multiple_of(FLUSH_EVERY) {
                    self.flush()?;
                }
                self.pace(start + paused, done, cps)?;
            }
        }
        self.flush()?;
        // Make sure that the compositor handled every key before we exit.
        self.roundtrip()
    }

    /// Pastes the text in pieces of `chunk` characters with Ctrl+Shift+V.
    pub fn paste_text(&mut self, text: &str, chunk: usize, cps: u32) -> Result<(), String> {
        let map = keymap::paste_map();
        self.load_keymap(&map.xkb)?;
        let start = Instant::now();
        let mut done = 0u64;
        for piece in text::chunks(text, chunk) {
            self.paste_piece(piece, &map)?;
            done += piece.chars().count() as u64;
            self.pace(start, done, cps)?;
        }
        self.roundtrip()
    }

    fn press_paste(&mut self, map: &PasteMap) {
        let t = self.time();
        self.vk.modifiers(map.ctrl_shift_mask, 0, 0, 0);
        self.vk.key(t, map.v_code, 1);
        self.vk.key(t, map.v_code, 0);
        self.vk.modifiers(0, 0, 0, 0);
    }

    fn paste_piece(&mut self, piece: &str, map: &PasteMap) -> Result<(), String> {
        let (manager, device) = self
            .clipboard
            .as_ref()
            .ok_or("paste mode needs the clipboard device")?;
        self.next_piece += 1;
        let id = self.next_piece;
        let source = manager.create_data_source(
            &self.qh,
            Piece {
                id,
                bytes: piece.as_bytes().to_vec(),
            },
        );
        for mime in MIME_TYPES {
            source.offer(mime.to_string());
        }
        source.offer(NO_STORE_MIME.to_string());
        device.set_selection(Some(&source));
        // After the roundtrip, the compositor owns our selection, so the
        // key press below can only paste this piece.
        self.roundtrip()?;
        // One key press only: see READ_TIMEOUT.
        self.press_paste(map);
        if self.wait_until_read(id, READ_TIMEOUT)? {
            self.stats.pieces += 1;
            return Ok(());
        }
        Err(format!(
            "no app read piece {id} in {} ms",
            READ_TIMEOUT.as_millis()
        ))
    }

    /// Waits until an app read piece `id`, or until the timeout.
    fn wait_until_read(&mut self, id: u64, timeout: Duration) -> Result<bool, String> {
        let deadline = Instant::now() + timeout;
        loop {
            self.flush()?;
            self.queue
                .dispatch_pending(&mut self.state)
                .map_err(|e| err("Wayland dispatch failed", e))?;
            if self.state.last_read >= id {
                return Ok(true);
            }
            let now = Instant::now();
            if now >= deadline {
                return Ok(false);
            }
            self.check_deadline()?;
            self.wait_readable(deadline - now)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadline_grows_with_the_text() {
        assert_eq!(deadline_for(0), Duration::from_secs(10));
        assert_eq!(deadline_for(1000), Duration::from_secs(20));
    }
}
