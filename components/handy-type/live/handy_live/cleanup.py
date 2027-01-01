"""The cleanup step of handy-live and the diff that drives its animation.

`cleanup` sends the raw transcript to a chat model (by default S1-mini in
Ollama, as in the Handy post-processing). `diff_ops` compares the raw and
the cleaned text word by word. Each op tells the animation what to do:

    keep    the word is the same
    change  the same word with another form (case or punctuation): morph it
    del     the word is only in the raw text (a filler or a repeat): remove it
    ins     the word is only in the cleaned text: add it
"""

from __future__ import annotations

import difflib
import ipaddress
import json
import os
import re
import urllib.parse
import urllib.request

# Any OpenAI-compatible chat endpoint and model can do the cleanup.
URL = os.environ.get(
    "HANDY_LIVE_CLEANUP_URL", "http://127.0.0.1:11434/v1/chat/completions"
)
MODEL = os.environ.get("HANDY_LIVE_CLEANUP_MODEL", "s1-mini")
# S1-mini was trained on this control line.
CONTROL = "[Styling: semi-formal] [Structure: prose] [Context: general]"
# For other models: a short instruction that asks for the same result.
GENERIC = (
    "Clean this dictation transcript. Fix capitals and punctuation, and remove "
    "filler words and repeated words. Do not change the meaning or the word "
    "order. Do not answer questions in it. Output only the cleaned text."
)


def messages(raw: str, model: str = MODEL) -> list[dict]:
    """The chat messages for one cleanup request."""
    if model.startswith("s1-"):
        return [{"role": "user", "content": f"{CONTROL}\n{raw}"}]
    return [{"role": "system", "content": GENERIC}, {"role": "user", "content": raw}]


def is_local(url: str) -> bool:
    """True if the URL names this computer."""
    host = urllib.parse.urlsplit(url).hostname or ""
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return host == "localhost"


def cleanup(raw: str, timeout: float = 5.0, url: str = URL, model: str = MODEL) -> str:
    """Returns the cleaned text, or the raw text if the model fails."""
    if not raw.strip():
        return raw
    body = json.dumps(
        {
            "model": model,
            "messages": messages(raw, model),
            "temperature": 0,
            "stream": False,
            "reasoning_effort": "none",
        }
    ).encode()
    req = urllib.request.Request(url, body, {"Content-Type": "application/json"})
    # urllib also uses http_proxy for this computer. A local request goes direct.
    proxies = [urllib.request.ProxyHandler({})] if is_local(url) else []
    try:
        with urllib.request.build_opener(*proxies).open(req, timeout=timeout) as r:
            text = json.load(r)["choices"][0]["message"]["content"].strip()
    except (OSError, ValueError, KeyError, IndexError):
        return raw
    return text or raw


def norm(word: str) -> str:
    """The comparison form of a word: lowercase, no punctuation."""
    return re.sub(r"[^\w']", "", word.lower())


def diff_ops(raw: str, cleaned: str) -> list[dict]:
    """Compares raw and cleaned text word by word."""
    a, b = raw.split(), cleaned.split()
    sm = difflib.SequenceMatcher(
        None, [norm(w) for w in a], [norm(w) for w in b], autojunk=False
    )
    ops: list[dict] = []
    for tag, i1, i2, j1, j2 in sm.get_opcodes():
        if tag == "equal":
            for x, y in zip(a[i1:i2], b[j1:j2], strict=True):
                ops.append({"op": "keep" if x == y else "change", "from": x, "to": y})
        else:
            ops.extend({"op": "del", "from": x} for x in a[i1:i2])
            ops.extend({"op": "ins", "to": y} for y in b[j1:j2])
    return ops


def summary(ops: list[dict]) -> str:
    """One plain sentence that says what the cleanup did, for example
    "Removed 4 words, fixed 3, added 2." """
    removed = sum(o["op"] == "del" for o in ops)
    changed = sum(o["op"] == "change" for o in ops)
    added = sum(o["op"] == "ins" for o in ops)
    parts = []
    if removed:
        parts.append(f"removed {removed} word{'s' if removed != 1 else ''}")
    if changed:
        parts.append(
            f"fixed {changed}"
            if parts
            else f"fixed {changed} word{'s' if changed != 1 else ''}"
        )
    if added:
        parts.append(f"added {added}")
    if not parts:
        return "Already clean."
    text = ", ".join(parts)
    return text[0].upper() + text[1:] + "."
