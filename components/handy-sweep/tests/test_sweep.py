import sqlite3
import stat
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
import handy_sweep as hs


def mk_history(p, rows):
    db = sqlite3.connect(p)
    db.execute(
        "CREATE TABLE transcription_history(id INTEGER PRIMARY KEY,file_name TEXT,"
        "timestamp INTEGER,transcription_text TEXT,post_processed_text TEXT)"
    )
    db.executemany("INSERT INTO transcription_history VALUES(?,?,?,?,?)", rows)
    db.commit()
    db.close()


class T(unittest.TestCase):
    def test_archive_dedupe_seed_mode(self):
        d = Path(tempfile.mkdtemp())
        h, a, tsv = d / "h.db", d / "sub/a.sqlite", d / "s.tsv"
        tsv.write_text("handy-100.wav\told raw\told clean\n")
        mk_history(
            h,
            [
                (1, "handy-100.wav", 100, "dup raw", "x"),
                (2, "handy-200.wav", 200, "b", "b"),
            ],
        )
        self.assertEqual(hs.archive(h, a, tsv), (1, 1, 2))
        self.assertEqual(hs.archive(h, a, tsv), (0, 0, 2))
        c = sqlite3.connect(h)
        c.execute(
            "INSERT INTO transcription_history VALUES(3,'handy-300.wav',300,'c','c')"
        )
        c.commit()
        c.close()
        self.assertEqual(hs.archive(h, a, tsv)[1:], (1, 3))
        self.assertEqual(stat.S_IMODE(a.stat().st_mode), 0o600)

    def test_report_counts(self):
        d = Path(tempfile.mkdtemp())
        a = d / "a.sqlite"
        db = hs.open_archive(a)
        now = 1_000_000_000
        db.execute(
            "INSERT INTO transcripts VALUES('n',1,?,?,?,'handy')",
            (
                now - 86400,
                "the scale of my skill, wig on please",
                "the scale of my skill, wake on please",
            ),
        )
        db.execute(
            "INSERT INTO transcripts VALUES('o',2,?,?,?,'handy')",
            (now - 30 * 86400, "scale scale scale", "scale"),
        )
        db.commit()
        db.close()
        p = hs.report(a, d / "out", now=now)
        txt = p.read_text()
        self.assertIn("| scale/skill | scale | 1 |", txt)
        self.assertIn("| scale/skill | skill | 1 |", txt)
        self.assertIn("| wig on/wake on | wig on | 1 |", txt)
        self.assertIn("| wig on | 1 |", txt)

    def test_reports_are_private(self):
        d = Path(tempfile.mkdtemp())
        out = d / "out"
        hs.open_archive(d / "a.sqlite").close()
        for p in (hs.report(d / "a.sqlite", out), hs.report_new(d / "a.sqlite", out, 0)):
            self.assertEqual(stat.S_IMODE(p.stat().st_mode), 0o600)
        # A report that is there from an older version becomes private too.
        earlier = out / "handy-sweep-2020-01-01.md"
        earlier.write_text("x")
        (out / "handy-sweep-gone.md").symlink_to("no-file")  # does not stop the sweep
        for old in (p, earlier):
            old.chmod(0o644)
        hs.report_new(d / "a.sqlite", out, 0)
        for old in (p, earlier):
            self.assertEqual(stat.S_IMODE(old.stat().st_mode), 0o600)

    def test_analyze_dropped(self):
        _, dr = hs.analyze([("a heiku b", "a haiku b"), ("heiku x", "haiku x")])
        self.assertEqual(dr["heiku"], 2)


if __name__ == "__main__":
    unittest.main()


class Tick(unittest.TestCase):
    def test_threshold_series(self):
        it = hs.thresholds()
        self.assertEqual([next(it) for _ in range(6)], [10, 50, 100, 200, 400, 800])
        self.assertEqual(hs.next_threshold(0), 10)
        self.assertEqual(hs.next_threshold(10), 50)
        self.assertEqual(hs.next_threshold(57), 100)
        self.assertEqual(hs.next_threshold(400), 800)

    def test_tick_sweeps_only_at_points(self):
        d = Path(tempfile.mkdtemp())
        h, a, st, out = d / "h.db", d / "a.sqlite", d / "s.json", d / "out"
        rows = [(i, f"handy-{1000 + i}.wav", 1000 + i, f"raw {i}", f"clean {i}")
                for i in range(1, 10)]
        mk_history(h, rows)
        total, p, nxt = hs.tick(h, a, None, out, st, now=2000)
        self.assertEqual((total, p, nxt), (9, None, 10))
        c = sqlite3.connect(h)
        c.execute("INSERT INTO transcription_history VALUES(10,'handy-1010.wav',1010,'raw 10','clean 10')")
        c.commit()
        c.close()
        total, p, nxt = hs.tick(h, a, None, out, st, now=2000)
        self.assertEqual((total, nxt), (10, 50))
        self.assertIn("10 new dictations since the last sweep", p.read_text())
        self.assertEqual(hs.load_state(st)["swept_at_count"], 10)
        total, p, nxt = hs.tick(h, a, None, out, st, now=2000)
        self.assertEqual((total, p, nxt), (10, None, 50))
