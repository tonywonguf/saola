import itertools
import json
import subprocess
import sys
import wave
from pathlib import Path

import pytest
from handy_live.asr import DEFAULT_MODEL, MODELS_DIR

WAVS = sorted((MODELS_DIR / DEFAULT_MODEL / "test_wavs").glob("*.wav"))


@pytest.mark.skipif(not WAVS, reason="the speech model is not downloaded")
def test_worker_streams_partials_then_final():
    with wave.open(str(WAVS[0])) as w:
        assert (w.getframerate(), w.getnchannels(), w.getsampwidth()) == (16000, 1, 2)
        pcm = w.readframes(w.getnframes())
    out = subprocess.run(
        [sys.executable, "-m", "handy_live.asr"],
        input=pcm,
        capture_output=True,
        timeout=60,
        cwd=Path(__file__).parent.parent,
        check=True,
    ).stdout.decode()
    msgs = [json.loads(line) for line in out.splitlines()]
    assert msgs[0] == {"type": "ready"}
    assert msgs[-1]["type"] == "final"
    partials = [m for m in msgs if m["type"] == "partial"]
    assert len(partials) >= 3, "the text must grow while the audio plays"
    # Partial texts only change; the audio time only grows.
    times = [m["audio_ms"] for m in partials]
    assert times == sorted(times)
    assert all(a["text"] != b["text"] for a, b in itertools.pairwise(partials))
    assert len(msgs[-1]["text"].split()) >= 5
    assert msgs[-1]["audio_ms"] >= len(pcm) * 1000 // 32000 - 1


@pytest.mark.skipif(
    not (MODELS_DIR / DEFAULT_MODEL).is_dir(),
    reason="the speech model is not downloaded",
)
def test_worker_handles_empty_input():
    out = subprocess.run(
        [sys.executable, "-m", "handy_live.asr"],
        input=b"",
        capture_output=True,
        timeout=60,
        cwd=Path(__file__).parent.parent,
        check=True,
    ).stdout.decode()
    msgs = [json.loads(line) for line in out.splitlines()]
    assert msgs[0]["type"] == "ready"
    assert msgs[-1] == {"type": "final", "text": "", "audio_ms": 0}
