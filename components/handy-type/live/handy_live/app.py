#!/usr/bin/env python3
"""handy-live: the live caption demo window.

Run it with the system Python, which has the GTK bindings:

    python3 app.py toggle            start the demo, or stop it if it runs
    python3 app.py toggle --wav F    play a WAV file instead of the microphone

A press while the demo listens stops the recording, then the cleanup
animation runs. A press after that closes the window. The window closes by
itself HOLD_SECONDS after the animation.

The window is a GTK layer-shell surface on the overlay layer: it never takes
the keyboard focus, and clicks pass through it.
"""

from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path


def _runtime_dir() -> Path:
    """The private runtime folder. Without XDG_RUNTIME_DIR, a folder in the
    home folder, never the shared /tmp: another user could put a pid file
    there."""
    run = os.environ.get("XDG_RUNTIME_DIR")
    return Path(run) if run else Path.home() / ".local/state/handy-live"


def _fast_toggle() -> None:
    """A press while the demo runs only sends a signal. Do it before the GTK
    and WebKit imports, which take about a second."""
    if sys.argv[1:2] != ["toggle"]:
        return
    pidfile = _runtime_dir() / "handy-live.pid"
    try:
        os.kill(int(pidfile.read_text()), signal.SIGUSR1)
    except (OSError, ValueError):
        return
    sys.exit(0)


_fast_toggle()

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("WebKit2", "4.1")
gi.require_version("GtkLayerShell", "0.1")
import cairo
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell, WebKit2

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(ROOT))
from handy_live.audio import pcm_level
from handy_live.cleanup import cleanup, diff_ops, summary

RUNTIME = _runtime_dir()
PIDFILE = RUNTIME / "handy-live.pid"
WORKER_PY = ROOT / ".venv" / "bin" / "python"
WIDTH, HEIGHT = 1000, 640
HOLD_SECONDS = float(os.environ.get("HANDY_LIVE_HOLD", "9"))
STATE = (
    Path(os.environ.get("XDG_STATE_HOME", Path.home() / ".local/state")) / "handy-live"
)
_marked: set[str] = set()


def mark(name: str) -> None:
    """Writes the clock time of an event to timing.log, once for each name.
    A test compares these times with the time of the key press."""
    if name in _marked:
        return
    _marked.add(name)
    STATE.mkdir(parents=True, exist_ok=True)
    with open(STATE / "timing.log", "a") as f:
        f.write(f"{time.time():.3f} {name}\n")


def running_pid() -> int | None:
    try:
        pid = int(PIDFILE.read_text())
        os.kill(pid, 0)
        return pid
    except (OSError, ValueError):
        return None


class Demo:
    def __init__(self, wav: str | None):
        self.state = "listening"
        self.raw = ""
        self.loaded = False
        self.queue: list[str] = []
        # Audio and the speech worker start first: the model needs about
        # 1.2 s to load, and the window can build in the same time.
        self.start_audio(wav)
        self.win = Gtk.Window()
        self.win.set_app_paintable(True)
        visual = self.win.get_screen().get_rgba_visual()
        if visual:
            self.win.set_visual(visual)
        GtkLayerShell.init_for_window(self.win)
        GtkLayerShell.set_layer(self.win, GtkLayerShell.Layer.OVERLAY)
        GtkLayerShell.set_keyboard_mode(self.win, GtkLayerShell.KeyboardMode.NONE)
        GtkLayerShell.set_namespace(self.win, "handy-live")
        self.win.set_size_request(WIDTH, HEIGHT)
        self.view = WebKit2.WebView()
        self.view.set_background_color(Gdk.RGBA(0, 0, 0, 0))
        self.view.connect("load-changed", self.on_load)
        self.win.add(self.view)
        self.win.connect("realize", self.on_realize)
        self.win.show_all()
        self.view.load_uri((HERE / "ui.html").as_uri())

    def on_realize(self, win):
        # An empty input region: clicks go to the windows below.
        win.get_window().input_shape_combine_region(cairo.Region(), 0, 0)

    def on_load(self, view, event):
        if event == WebKit2.LoadEvent.FINISHED:
            mark("page loaded")
            self.loaded = True
            self.js("live.show()")
            for script in self.queue:
                self.js(script)
            self.queue.clear()

    def js(self, script: str) -> None:
        if not self.loaded:
            self.queue.append(script)
            return
        self.view.evaluate_javascript(script, -1, None, None, None, None, None)

    def start_audio(self, wav: str | None) -> None:
        env = dict(os.environ, PYTHONPATH=str(ROOT))
        if wav:
            # Play the file at real-time speed, as a microphone would.
            src_cmd = [str(WORKER_PY), "-c", PLAY_WAV, wav]
        else:
            src_cmd = [
                "pw-record",
                # --raw: plain samples. Without it, pw-record writes a Sun .au
                # file (a header and big-endian samples) to stdout.
                "--raw",
                "--rate",
                "16000",
                "--channels",
                "1",
                "--format",
                "s16",
                "-",
            ]
        self.src = subprocess.Popen(
            src_cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
        )
        mark("audio started")
        self.worker = subprocess.Popen(
            [str(WORKER_PY), "-m", "handy_live.asr"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=env,
            cwd=ROOT,
        )
        threading.Thread(target=self.pump_audio, daemon=True).start()
        threading.Thread(target=self.read_worker, daemon=True).start()

    def pump_audio(self) -> None:
        """Passes the audio to the worker and shows the level at once, also
        while the worker still loads its model (the pipe buffers the audio)."""
        chunk = 16000 * 2 * 40 // 1000
        last = 0.0
        try:
            while data := self.src.stdout.read(chunk):
                self.worker.stdin.write(data)
                self.worker.stdin.flush()
                now = time.monotonic()
                if now - last >= 0.045:
                    last = now
                    GLib.idle_add(self.on_level, pcm_level(data))
        except (BrokenPipeError, ValueError):
            pass
        finally:
            mark("audio ended")
            # The end of the audio: the worker then writes the final text.
            try:
                self.worker.stdin.close()
            except OSError:
                pass

    def on_level(self, v: float) -> bool:
        mark("first level")
        self.js(f"live.level({v})")
        return False

    def read_worker(self) -> None:
        for line in self.worker.stdout:
            try:
                msg = json.loads(line)
            except ValueError:
                continue
            GLib.idle_add(self.on_msg, msg)

    def on_msg(self, msg: dict) -> bool:
        kind = msg.get("type")
        mark(f"first {kind}")
        if kind == "ready":
            self.js("live.ready()")
        elif kind == "partial":
            self.raw = msg["text"]
            self.js(f"live.partial({json.dumps(msg['text'])})")
        elif kind == "final":
            self.raw = msg["text"]
            self.finish()
        return False

    def toggle(self, *_):
        if self.state == "listening":
            self.stop_recording()
        else:
            self.close()
        return True

    def stop_recording(self) -> None:
        mark("stop pressed")
        self.state = "cleaning"
        self.js("live.cleaning()")
        if self.src.poll() is None:
            # SIGTERM, not SIGINT: a program started from a background job
            # ignores SIGINT. Audio that is already in the pipe still arrives.
            self.src.terminate()

    def finish(self) -> None:
        self.state = "cleaning"
        self.js("live.cleaning()")
        raw = self.raw

        def work():
            t = time.perf_counter()
            cleaned = cleanup(raw)
            ms = int((time.perf_counter() - t) * 1000)
            ops = diff_ops(raw, cleaned)
            GLib.idle_add(self.show_done, ops, summary(ops), ms)

        threading.Thread(target=work, daemon=True).start()

    def show_done(self, ops, text, ms) -> bool:
        mark("cleanup shown")
        self.state = "done"
        self.js(f"live.done({json.dumps(ops)}, {json.dumps(text)}, {ms})")
        # The animation needs about 3 s; then the result stays for a while.
        GLib.timeout_add(int((3 + HOLD_SECONDS) * 1000), self.close)
        return False

    def close(self, *_):
        if self.state == "closing":
            return False
        self.state = "closing"
        self.js("live.hide()")
        for p in (self.src, self.worker):
            if p.poll() is None:
                p.terminate()
        GLib.timeout_add(380, Gtk.main_quit)
        return False


PLAY_WAV = """
import sys, time, wave
w = wave.open(sys.argv[1])
step = w.getframerate() // 25
while True:
    data = w.readframes(step)
    if not data:
        break
    sys.stdout.buffer.write(data)
    sys.stdout.buffer.flush()
    time.sleep(0.04)
"""


def main() -> int:
    args = sys.argv[1:]
    if not args or args[0] != "toggle":
        print(__doc__)
        return 2
    pid = running_pid()
    if pid:
        os.kill(pid, signal.SIGUSR1)
        return 0
    wav = args[args.index("--wav") + 1] if "--wav" in args else None
    RUNTIME.mkdir(parents=True, exist_ok=True)
    PIDFILE.write_text(str(os.getpid()))
    try:
        demo = Demo(wav)
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, demo.toggle)
        GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, demo.close)
        Gtk.main()
    finally:
        if running_pid() == os.getpid():
            PIDFILE.unlink(missing_ok=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
