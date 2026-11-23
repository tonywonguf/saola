import struct

from handy_live.audio import pcm_level


def pcm(samples):
    return struct.pack(f"<{len(samples)}h", *samples)


def test_silence_is_zero():
    assert pcm_level(b"") == 0.0
    assert pcm_level(pcm([0] * 640)) == 0.0


def test_loud_audio_is_capped_at_one():
    assert pcm_level(pcm([20000, -20000] * 320)) == 1.0


def test_speech_level_is_between():
    v = pcm_level(pcm([1500, -1500] * 320))
    assert 0.2 < v < 0.5


def test_odd_byte_count_is_safe():
    assert pcm_level(pcm([1000] * 10) + b"\x01") > 0


def test_app_records_raw_samples():
    # Without --raw, pw-record writes a Sun .au file to stdout (a header and
    # big-endian samples), and the speech model hears only noise.
    from pathlib import Path

    src = (Path(__file__).parent.parent / "handy_live" / "app.py").read_text()
    assert '"pw-record",' in src and '"--raw",' in src
