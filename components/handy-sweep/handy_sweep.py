#!/usr/bin/env python3
"""handy-sweep: archive Handy dictations and report candidate correction rules.
Stdlib only, no network. Never writes to Handy's history.db (opened mode=ro)."""

import csv
import json
import datetime
import os
import re
import sqlite3
import sys
import time
from collections import Counter
from contextlib import suppress
from itertools import pairwise
from pathlib import Path

HOME = Path.home()
HISTORY = HOME / ".local/share/com.pais.handy/history.db"
ARCHIVE = HOME / ".local/share/handy-sweep/transcripts.sqlite"
SEED_TSV = os.environ.get("HANDY_SWEEP_SEED_TSV")  # optional one-time import
STATE = HOME / ".local/state/handy-sweep/state.json"
OUT_DIR = HOME / ".cache/show"

CONFUSIONS = {
    "scale/skill": ["scale", "skill"],
    "except/accept": ["except", "accept"],
    "cloud/clawed/Claude": ["cloud", "clawed", "claude"],
    "wig on/wake on": ["wig on", "wake on"],
    "Heiku/Haiku": ["heiku", "haiku"],
}
SCHEMA = """CREATE TABLE IF NOT EXISTS transcripts(
 file_name TEXT PRIMARY KEY, hist_id INTEGER, timestamp INTEGER NOT NULL,
 raw TEXT NOT NULL, cleaned TEXT, source TEXT NOT NULL)"""


def open_archive(path=ARCHIVE):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    if not path.exists():
        os.close(os.open(path, os.O_CREAT | os.O_WRONLY, 0o600))
    os.chmod(path, 0o600)
    db = sqlite3.connect(path)
    db.execute(SCHEMA)
    return db


def ts_from_name(name):
    m = re.search(r"(\d{9,})", name)
    return int(m.group(1)) if m else 0


def seed(db, tsv):
    n = 0
    with open(tsv, newline="", encoding="utf-8") as f:
        for row in csv.reader(f, delimiter="\t", quoting=csv.QUOTE_NONE):
            if len(row) < 2:
                continue
            c = db.execute(
                "INSERT OR IGNORE INTO transcripts VALUES(?,?,?,?,?,?)",
                (
                    row[0],
                    None,
                    ts_from_name(row[0]),
                    row[1],
                    row[2] if len(row) > 2 else None,
                    "seed",
                ),
            )
            n += c.rowcount
    db.commit()
    return n


def archive(history=HISTORY, arch=ARCHIVE, tsv=SEED_TSV):
    db = open_archive(arch)
    seeded = 0
    if (
        tsv
        and Path(tsv).exists()
        and not db.execute("SELECT 1 FROM transcripts LIMIT 1").fetchone()
    ):
        seeded = seed(db, tsv)
    src = sqlite3.connect(f"file:{history}?mode=ro", uri=True)
    rows = src.execute(
        "SELECT id,file_name,timestamp,transcription_text,post_processed_text "
        "FROM transcription_history ORDER BY id"
    ).fetchall()
    src.close()
    added = 0
    for hid, fn, ts, raw, pp in rows:
        if raw is None:
            continue
        added += db.execute(
            "INSERT OR IGNORE INTO transcripts VALUES(?,?,?,?,?,?)",
            (fn, hid, ts, raw, pp, "handy"),
        ).rowcount
    db.commit()
    total = db.execute("SELECT COUNT(*) FROM transcripts").fetchone()[0]
    db.close()
    return seeded, added, total


def words(s):
    return re.findall(r"[a-z0-9']+", (s or "").lower())


def bigrams(w):
    return [f"{a} {b}" for a, b in pairwise(w)]


def analyze(rows):
    """rows: (raw, cleaned). Returns (confusion counts, dropped Counter)."""
    conf = Counter()
    dropped = Counter()
    for raw, cleaned in rows:
        rw = words(raw)
        text = " ".join(rw)
        for group, items in CONFUSIONS.items():
            for it in items:
                conf[(group, it)] += len(re.findall(rf"\b{re.escape(it)}\b", text))
        if cleaned is None:
            continue
        cw = words(cleaned)
        cset, cbi = set(cw), set(bigrams(cw))
        for w in set(rw) - cset:
            dropped[w] += 1
        for b in set(bigrams(rw)) - cbi:
            dropped[b] += 1
    return conf, dropped


def render(rows, days, today, total):
    conf, dropped = analyze(rows)
    out = [
        f"# handy-sweep report {today}",
        "",
        (f"Window: last {days} days, {len(rows)} dictations ({total} in archive)."
         if days else
         f"Window: {len(rows)} new dictations since the last sweep ({total} in archive)."),
        "",
        "## Known confusions in raw text",
        "",
        "| group | word | count |",
        "|---|---|---|",
    ]
    for (g, it), c in conf.items():
        out.append(f"| {g} | {it} | {c} |")
    out += [
        "",
        "## Top 30 words/bigrams in raw but not in cleaned",
        "",
        "| item | rows |",
        "|---|---|",
    ]
    for k, c in sorted(dropped.items(), key=lambda x: (-x[1], x[0]))[:30]:
        out.append(f"| {k} | {c} |")
    return "\n".join(out) + "\n"


def write_private(path, text):
    """A report has words of the dictations, so only its owner can read it."""
    fd = os.open(path, os.O_CREAT | os.O_WRONLY | os.O_TRUNC, 0o600)
    with open(fd, "w", encoding="utf-8") as f:
        os.fchmod(fd, 0o600)
        f.write(text)
    for old in Path(path).parent.glob("handy-sweep-*.md"):
        with suppress(OSError):  # a broken link or a file that goes away must not stop the sweep
            old.chmod(0o600)


def report(arch=ARCHIVE, out_dir=OUT_DIR, days=7, now=None):
    now = now or time.time()
    db = open_archive(arch)
    total = db.execute("SELECT COUNT(*) FROM transcripts").fetchone()[0]
    rows = db.execute(
        "SELECT raw,cleaned FROM transcripts WHERE timestamp>=?", (now - days * 86400,)
    ).fetchall()
    db.close()
    today = datetime.date.fromtimestamp(now).isoformat()
    Path(out_dir).mkdir(parents=True, exist_ok=True)
    p = Path(out_dir) / f"handy-sweep-{today}.md"
    write_private(p, render(rows, days, today, total))
    return p


def thresholds():
    """Sweep points: 10, 50, 100, then each point is double the one before."""
    yield from (10, 50, 100)
    n = 100
    while True:
        n *= 2
        yield n


def next_threshold(done):
    """The first sweep point that is more than `done` dictations."""
    for t in thresholds():
        if t > done:
            return t


def load_state(path=STATE):
    try:
        return json.loads(Path(path).read_text())
    except (OSError, ValueError):
        return {"swept_at_count": 0}


def save_state(state, path=STATE):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    tmp = path.with_suffix(".tmp")
    tmp.write_text(json.dumps(state))
    tmp.replace(path)


def report_new(arch, out_dir, since_count, now=None):
    """Report on the dictations archived after the first `since_count` rows."""
    now = now or time.time()
    db = open_archive(arch)
    total = db.execute("SELECT COUNT(*) FROM transcripts").fetchone()[0]
    rows = db.execute(
        "SELECT raw,cleaned FROM transcripts ORDER BY rowid LIMIT -1 OFFSET ?",
        (since_count,),
    ).fetchall()
    db.close()
    today = datetime.date.fromtimestamp(now).isoformat()
    text = render(rows, None, today, total)
    Path(out_dir).mkdir(parents=True, exist_ok=True)
    p = Path(out_dir) / f"handy-sweep-{today}-n{total}.md"
    write_private(p, text)
    return p


def tick(history=HISTORY, arch=ARCHIVE, tsv=SEED_TSV, out_dir=OUT_DIR,
         state_path=STATE, now=None):
    """Archive new dictations. Sweep when the total gets to the next point.
    Returns (total, report path or None, next point)."""
    _, _, total = archive(history, arch, tsv)
    state = load_state(state_path)
    done = state.get("swept_at_count", 0)
    target = next_threshold(done)
    if total < target:
        return total, None, target
    p = report_new(arch, out_dir, done, now)
    save_state({"swept_at_count": total, "swept_at": int(now or time.time()),
                "report": str(p)}, state_path)
    return total, p, next_threshold(total)


def main(argv):
    if len(argv) == 2 and argv[1] == "archive":
        s, a, t = archive()
        print(f"seeded {s}, added {a}, archive total {t}")
    elif len(argv) == 2 and argv[1] == "report":
        print(report())
    elif len(argv) == 2 and argv[1] == "run":
        archive()
        print(report())
    elif len(argv) == 2 and argv[1] == "tick":
        total, p, nxt = tick()
        print(f"archive total {total}; " + (f"swept: {p}; " if p else "no sweep; ")
              + f"next sweep at {nxt}")
    elif len(argv) == 2 and argv[1] == "status":
        st = load_state()
        print(f"last sweep at {st.get('swept_at_count', 0)} dictations; "
              f"next sweep at {next_threshold(st.get('swept_at_count', 0))}")
    else:
        print("usage: handy-sweep archive|report|run|tick|status", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
