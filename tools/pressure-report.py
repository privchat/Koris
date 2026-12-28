"""Attach bounded sampling intervals to serialized put timings. Never apportion
an entire interval's PSI or run-queue time to an individual request."""
import csv
import json
from bisect import bisect_left, bisect_right
from pathlib import Path
import sys


def read_samples(path):
    rows = list(map(json.loads, path.read_text().splitlines()))
    if len(rows) < 2 or any(a["ns"] >= b["ns"] for a, b in zip(rows, rows[1:])):
        raise ValueError(f"missing or unordered samples: {path}")
    return rows, [r["ns"] for r in rows]


def interval(data, begin, end):
    rows, times = data
    first = bisect_right(times, begin)-1
    last = bisect_left(times, end)
    if first < 0 or last >= len(rows):
        raise ValueError("insufficient sample coverage")
    return rows[first:last+1]


def join(root):
    host = read_samples(root / "host.jsonl")
    guest = read_samples(root / "guest.jsonl")
    (start_rtt, offset), (end_rtt, last_offset) = json.loads((root / "clock.json").read_text())
    error = max(start_rtt, end_rtt)//2 + abs(last_offset-offset)
    if error > 50_000_000 or min(start_rtt, end_rtt) < 0:
        raise ValueError("host clock alignment exceeds 50 ms")
    stamps = [r["ns"]-r["monotonic_ns"] for r in guest[0]]
    if max(stamps)-min(stamps) > 5_000_000:
        raise ValueError("guest clock step")
    spans = list(csv.reader((root / "spans.csv").read_text().splitlines()))
    parts = list(csv.DictReader((root / "parts.csv").read_text().splitlines()))
    if len(spans) != 10000 or len(parts) != len(spans):
        raise ValueError("incomplete workload")
    previous = 0
    for i, (row, span) in enumerate(zip(parts, spans)):
        begin, duration = map(int, span)
        end = begin + duration
        if (int(row["put"]) != i or int(row["total_us"]) != duration//1000
                or begin < previous or duration <= 0):
            raise ValueError(f"client sequence mismatch at {i}")
        previous = end
        if row["in_ns"]:
            if not begin-100_000 <= int(row["in_ns"]) <= int(row["out_ns"]) <= end+100_000:
                raise ValueError(f"request and server intervals disagree at {i}")
        vm = interval(guest, begin, end)
        physical = interval(host, begin-offset-error, end-offset+error)
        row.update(begin_ns=begin, end_ns=end, clock_uncertainty_us=error//1000,
                   host_max_gap_us=max(v["gap_us"] for v in physical),
                   host_load1=physical[-1]["load1"],
                   vm_interval_us=(vm[-1]["ns"]-vm[0]["ns"])//1000,
                   delay_nearby=int(any(r["delay"] for r in vm)))
        for key in ("cpu_us", "memory_us", "io_us", "wal_wait_ns", "wal_run_ns"):
            delta = vm[-1][key] - vm[0][key] if key in vm[-1] and key in vm[0] else None
            row["interval_" + key] = delta if delta is not None and delta >= 0 else ""
    if not any(r["in_ns"] for r in parts):
        raise ValueError("missing stage clock")
    return parts


if __name__ == "__main__":
    directory = Path(sys.argv[1])
    rows = join(directory)
    with (directory / "joined.csv").open("w") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)
    complete = [r for r in rows if r["in_ns"]]
    top = sorted(complete, key=lambda r: int(r["total_us"]), reverse=True)[:10]
    print(json.dumps(dict(requests=len(rows), complete=len(complete),
                          clock_uncertainty_us=rows[0]["clock_uncertainty_us"],
                          slowest10_sync_fraction=sum(float(r["sync"]) for r in top) /
                          sum(int(r["total_us"]) for r in top),
                          slowest10_near_delay=sum(r["delay_nearby"] for r in top))))
