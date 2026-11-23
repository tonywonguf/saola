"""Audio helpers with no third-party packages (the app runs on the system
Python, which may not have numpy)."""

from __future__ import annotations

import math
from array import array


def pcm_level(pcm16: bytes) -> float:
    """The loudness of 16-bit little-endian mono audio, from 0 (silent) to
    1 (loud speech)."""
    if len(pcm16) % 2:
        pcm16 = pcm16[:-1]
    samples = array("h", pcm16)
    if not samples:
        return 0.0
    rms = math.sqrt(sum(s * s for s in samples) / len(samples)) / 32768.0
    return round(min(1.0, rms * 8), 3)
