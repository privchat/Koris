import json
import tempfile
import unittest
from pathlib import Path

from capacity import plan, deployment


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

    def test_preflight(self):
        p = json.loads((Path(__file__).resolve().parents[1] /
                        "docs/deployment/member.example.json").read_text())
        r = plan(self.path, 100, 10, 1024, 256)
        self.assertTrue(deployment(r, p)["passed"])
        for key, value, reason in [
                ("ready_voters", 2, "quorum"), ("stop_ms", 21000, "stop_ms"),
                ("removal_ms", 2000, "withdrawal_ms"), ("peak_watches", 2048, "watches"),
                ("peak_fd", 8192, "fd"), ("disk_peak_mib", 32768, "disk_mib"),
                ("extra_rss_mib", 768, "put_bytes")]:
            self.assertIn(reason, deployment(r, dict(p, **{key: value}))["blockers"])
        for override in (dict(voters=True), dict(typo=1), dict(watch_budget=2049),
                         dict(withdraw_ms=30001), dict(close_flush_ms=0)):
            with self.assertRaises(ValueError):
                deployment(r, dict(p, **override))
        for key in ("resyncs", "lag_cancels", "extrapolated"):
            r["workloads"]["watch"][key] = 1
            self.assertIn("watch_evidence", deployment(r, p)["blockers"])
            r["workloads"]["watch"][key] = 0

    def test_counter_rollback(self):
        path = self.path / "watch.jsonl"
        rows = list(map(json.loads, path.read_text().splitlines()))
        rows[-1]["current_revision"] = 1
        path.write_text("\n".join(map(json.dumps, rows)))
        with self.assertRaisesRegex(ValueError, "regressed"):
            plan(self.path, 100, 10, 4, 1)

    def test_invalid(self):
        for rate, window in [(0, 1), (1, -1), (1 << 62, 2)]:
            with self.assertRaises(ValueError):
                plan(self.path, rate, window, 4, 1)
        (self.path / "watch.jsonl").write_text("")
        with self.assertRaises(ValueError):
            plan(self.path, 1, 1, 4, 1)


if __name__ == "__main__":
    unittest.main()
