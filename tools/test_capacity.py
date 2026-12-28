import json
import tempfile
import unittest
from pathlib import Path

from capacity import plan


class Capacity(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.path = Path(root.name)
        for work in ("put", "watch"):
            for compact in (False, True):
                name = work + ("-compact" if compact else "")
                phases = ["ready"] + [f"rest{i}" for i in range(1, 9)] + ["trim"]
                with (self.path / (name + ".jsonl")).open("w") as f:
                    for i, phase in enumerate(phases):
                        n = min(i, 8) * 1000
                        row = dict(phase=phase, fd=8, watcher_total=0, watch_resyncs_total=0,
                                   watch_lag_cancels_total=0, current_revision=n,
                                   compact_revision=max(0, n - 100) if compact else 0,
                                   VmRSS=1024 + (min(n, 100) if compact else n))
                        print(json.dumps(row), file=f)

    def test_budget(self):
        report = plan(self.path, 100, 10, 5, 1)
        self.assertEqual(report["retention"], 1000)
        self.assertEqual(report["peak_revisions"], 2500)
        self.assertTrue(report["within_budget"])
        self.assertEqual(report["workloads"]["put"]["marginal_bytes_per_revision"], 1024)
        self.assertFalse(plan(self.path, 100, 10, 4, 1)["within_budget"])
        self.assertTrue(plan(self.path, 100, 81, 16, 1)["workloads"]["watch"]["extrapolated"])

    def test_invalid(self):
        for rate, window in [(0, 1), (1, -1), (1 << 62, 2)]:
            with self.assertRaises(ValueError):
                plan(self.path, rate, window, 4, 1)
        (self.path / "watch.jsonl").write_text("")
        with self.assertRaises(ValueError):
            plan(self.path, 1, 1, 4, 1)


if __name__ == "__main__":
    unittest.main()
