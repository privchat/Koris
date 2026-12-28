"""Reject bad clock alignment, incomplete runs and shifted stage records."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest

join = runpy.run_path(str(Path(__file__).with_name("pressure-report.py")))["join"]


class Pressure(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "clock.json").write_text("[[200,100],[200,100]]")
        for name in ("guest", "host"):
            (self.root / (name + ".jsonl")).write_text("".join(
                json.dumps(dict(ns=t, monotonic_ns=t, load1=1, gap_us=5,
                                delay=False, cpu_us=t//1000)) + "\n"
                for t in [0, 30_000_000]))
        (self.root / "spans.csv").write_text("".join(
            f"{i*2000+1000},1500\n" for i in range(10000)))
        self.parts = self.root / "parts.csv"
        self.parts.write_text("put,total_us,in_ns,out_ns\n" + "".join(
            f"{i},1,{i*2000+1100},{i*2000+2400}\n" for i in range(10000)))

    def test_complete(self):
        rows = join(self.root)
        self.assertEqual(rows[-1]["interval_cpu_us"], 30000)
        self.assertEqual(rows[-1]["interval_memory_us"], "")

    def test_clock(self):
        (self.root / "clock.json").write_text("[[200,100],[200,60000000]]")
        with self.assertRaisesRegex(ValueError, "alignment"):
            join(self.root)

    def test_missing_request(self):
        (self.root / "spans.csv").write_text("")
        with self.assertRaisesRegex(ValueError, "incomplete"):
            join(self.root)

    def test_shifted_stage(self):
        self.parts.write_text(self.parts.read_text().replace(",1100,2400", ",1100,300000"))
        with self.assertRaisesRegex(ValueError, "disagree"):
            join(self.root)

    def test_missing_coverage(self):
        (self.root / "host.jsonl").write_text('{"ns":0}\n{"ns":1}\n')
        with self.assertRaisesRegex(ValueError, "coverage"):
            join(self.root)


if __name__ == "__main__":
    unittest.main()
