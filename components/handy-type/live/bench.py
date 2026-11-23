"""Benchmarks the streaming models on saved Handy recordings.

For each recording, it feeds the audio in 40 ms pieces (as the live
microphone does) and measures the compute time per piece. It compares the
final text with Handy's transcript of the same recording (word difference,
case and punctuation ignored).

Usage: .venv/bin/python bench.py [COUNT]
"""

from __future__ import annotations

import difflib
import re
import sqlite3
import statistics
import sys
import time
import wave
from pathlib import Path

from handy_live.asr import LiveStream, make_recognizer

HANDY = Path.home() / ".local/share/com.pais.handy"
MODELS = [
    "sherpa-onnx-nemo-streaming-fast-conformer-transducer-en-80ms-int8",
    "sherpa-onnx-nemo-streaming-fast-conformer-transducer-en-480ms-int8",
]


def words(text: str) -> list[str]:
    return re.sub(r"[^a-z0-9' ]", " ", text.lower()).split()


def word_diff(ref: str, hyp: str) -> tuple[int, int]:
    a, b = words(ref), words(hyp)
    ops = difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes()
    return sum(
        max(i2 - i1, j2 - j1) for op, i1, i2, j1, j2 in ops if op != "equal"
    ), len(a)


def main() -> None:
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 30
    db = sqlite3.connect(HANDY / "history.db")
    rows = db.execute(
        "select file_name, transcription_text from transcription_history order by id desc limit ?",
        (count * 2,),
    ).fetchall()
    rows = [
        (HANDY / "recordings" / f, t)
        for f, t in rows
        if (HANDY / "recordings" / f).exists() and t
    ][:count]
    piece = 16000 * 2 * 40 // 1000
    for model in MODELS:
        rec = make_recognizer(model)
        chunk_ms, errors, total, audio_s, sample = [], 0, 0, 0.0, None
        for path, ref in rows:
            with wave.open(str(path)) as w:
                pcm = w.readframes(w.getnframes())
            audio_s += len(pcm) / 32000
            live = LiveStream(rec)
            for i in range(0, len(pcm), piece):
                t = time.perf_counter()
                live.feed(pcm[i : i + piece])
                chunk_ms.append((time.perf_counter() - t) * 1000)
            hyp = live.finish()
            e, n = word_diff(ref, hyp)
            errors, total = errors + e, total + n
            if sample is None:
                sample = (ref, hyp)
        p95 = statistics.quantiles(chunk_ms, n=20)[18]
        print(
            f"{model.split('transducer-')[1]}: {len(rows)} recordings, {audio_s:.0f} s audio"
        )
        print(
            f"  compute per 40 ms piece: mean {statistics.mean(chunk_ms):.1f} ms, p95 {p95:.1f} ms"
        )
        print(
            f"  word difference from Handy: {errors}/{total} = {100 * errors / max(total, 1):.1f}%"
        )
        print(f"  sample Handy: {sample[0][:110]}")
        print(f"  sample model: {sample[1][:110]}")


if __name__ == "__main__":
    main()
