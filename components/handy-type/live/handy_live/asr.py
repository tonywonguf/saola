"""The streaming speech worker for handy-live.

The worker reads raw audio (16 kHz, mono, signed 16-bit little-endian) from
stdin, feeds it to a streaming speech model in small pieces, and writes one
JSON line to stdout each time the text changes:

    {"type": "ready"}
    {"type": "partial", "text": "so i want to", "audio_ms": 1240, "compute_ms": 3.1}
    {"type": "final", "text": "so i want to test this", "audio_ms": 5120}

At the end of the input (EOF) it decodes the rest of the audio and writes
the final text.
"""

from __future__ import annotations

import json
import os
import sys
import time
from dataclasses import dataclass
from pathlib import Path

import numpy as np
import sherpa_onnx

SAMPLE_RATE = 16000
MODELS_DIR = Path(
    os.environ.get("HANDY_LIVE_MODELS", Path.home() / ".local/share/handy-live/models")
)
DEFAULT_MODEL = "sherpa-onnx-nemo-streaming-fast-conformer-transducer-en-80ms-int8"


def make_recognizer(
    model: str = DEFAULT_MODEL, threads: int = 2, hotwords_file: str | None = None
):
    """Loads a streaming transducer model. With a hotwords file, the decoder
    uses beam search, which can prefer the listed words."""
    d = MODELS_DIR / model
    kw = {
        "tokens": str(d / "tokens.txt"),
        "encoder": str(d / "encoder.int8.onnx"),
        "decoder": str(d / "decoder.int8.onnx"),
        "joiner": str(d / "joiner.int8.onnx"),
        "num_threads": threads,
        "sample_rate": SAMPLE_RATE,
        "feature_dim": 80,
        "decoding_method": "greedy_search",
    }
    if hotwords_file:
        kw.update(
            decoding_method="modified_beam_search",
            hotwords_file=hotwords_file,
            hotwords_score=2.0,
        )
    return sherpa_onnx.OnlineRecognizer.from_transducer(**kw)


@dataclass
class Update:
    text: str
    audio_ms: int
    compute_ms: float


class LiveStream:
    """One utterance: feed audio, get the current text when it changes."""

    def __init__(self, recognizer):
        self.rec = recognizer
        self.stream = recognizer.create_stream()
        self.text = ""
        self.samples = 0

    def feed(self, pcm16: bytes) -> Update | None:
        audio = np.frombuffer(pcm16, dtype="<i2").astype(np.float32) / 32768.0
        self.samples += len(audio)
        t = time.perf_counter()
        self.stream.accept_waveform(SAMPLE_RATE, audio)
        while self.rec.is_ready(self.stream):
            self.rec.decode_stream(self.stream)
        return self._changed(t)

    def finish(self) -> str:
        # Padding lets the model emit the last words.
        self.stream.accept_waveform(
            SAMPLE_RATE, np.zeros(int(0.5 * SAMPLE_RATE), dtype=np.float32)
        )
        self.stream.input_finished()
        while self.rec.is_ready(self.stream):
            self.rec.decode_stream(self.stream)
        self.text = clean_text(self.rec.get_result(self.stream))
        return self.text

    def _changed(self, started: float) -> Update | None:
        text = clean_text(self.rec.get_result(self.stream))
        if text == self.text:
            return None
        self.text = text
        return Update(
            text,
            self.samples * 1000 // SAMPLE_RATE,
            (time.perf_counter() - started) * 1000,
        )


def clean_text(text: str) -> str:
    """Joins runs of whitespace; the models can emit leading spaces."""
    return " ".join(text.split())


def emit(obj: dict) -> None:
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()


def main() -> int:
    model = os.environ.get("HANDY_LIVE_MODEL", DEFAULT_MODEL)
    hotwords = os.environ.get("HANDY_LIVE_HOTWORDS") or None
    live = LiveStream(make_recognizer(model, hotwords_file=hotwords))
    emit({"type": "ready"})
    # 40 ms of audio per read: small enough for a live feel.
    chunk = SAMPLE_RATE * 2 * 40 // 1000
    src = sys.stdin.buffer
    while True:
        data = src.read(chunk)
        if not data:
            break
        if len(data) % 2:
            data = data[:-1]
        u = live.feed(data)
        if u:
            emit(
                {
                    "type": "partial",
                    "text": u.text,
                    "audio_ms": u.audio_ms,
                    "compute_ms": round(u.compute_ms, 2),
                }
            )
    emit(
        {
            "type": "final",
            "text": live.finish(),
            "audio_ms": live.samples * 1000 // SAMPLE_RATE,
        }
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
