"""Estimate retention headroom from paired K-07 history trials, not a throughput limit."""
import argparse
import json
from pathlib import Path


def samples(path):
    rows = [json.loads(line) for line in path.read_text().splitlines()]
    if not rows or rows[0]["phase"] != "ready" or rows[-1]["phase"] != "trim":
        raise ValueError(f"{path}: incomplete trial")
    for row in rows:
        for field in ("VmRSS", "current_revision", "compact_revision", "fd", "watcher_total",
                      "watch_resyncs_total", "watch_lag_cancels_total"):
            if type(row[field]) is not int or row[field] < 0:
                raise ValueError(f"{path}: invalid {field}")
        if not row["VmRSS"] or row["compact_revision"] > row["current_revision"]:
            raise ValueError(f"{path}: invalid memory or revision")
    if any(b[key] < a[key] for a, b in zip(rows, rows[1:])
           for key in ("current_revision", "compact_revision", "watch_resyncs_total", "watch_lag_cancels_total")):
        raise ValueError(f"{path}: counters regressed")
    rests = {}
    for row in rows:
        phase = row["phase"]
        if phase.startswith("rest"):
            if phase in rests and phase != next(reversed(rests)):
                raise ValueError(f"{path}: reordered rest interval")
            rests[phase] = row
    if list(rests) != [f"rest{i}" for i in range(1, 9)]:
        raise ValueError(f"{path}: expected eight completed epochs")
    for row in rests.values():
        if row["watcher_total"] or row["fd"] > rows[0]["fd"] + 2:
            raise ValueError(f"{path}: resources still held")
    return rows, rests


def plan(directory, rate, seconds, memory_mib, reserve_mib, lag_seconds=15):
    target = rate * seconds
    peak = target + rate * lag_seconds
    if min(rate, seconds, reserve_mib, lag_seconds) <= 0 or peak >= 2**63 or memory_mib <= reserve_mib:
        raise ValueError("invalid peak rate, replay window or memory budget")
    pairs = {}
    for workload in ("put", "watch"):
        raw, history = samples(directory / (workload + ".jsonl"))
        bounded, compact = samples(directory / (workload + "-compact.jsonl"))
        if raw[0]["current_revision"] != bounded[0]["current_revision"]:
            raise ValueError(f"{workload}: unequal initial revisions")
        costs = []
        for phase, row in history.items():
            peer = compact[phase]
            if row["compact_revision"] or not peer["compact_revision"]:
                raise ValueError(f"{workload}: missing compaction contrast")
            retained = peer["current_revision"] - peer["compact_revision"]
            gap = row["current_revision"] - retained
            if gap <= 0 or abs(row["current_revision"] - peer["current_revision"]) > 0.01 * gap:
                raise ValueError(f"{workload}: unequal work")
            delta = (row["VmRSS"] - peer["VmRSS"]) * 1024
            costs.append(-(-delta // gap))
        cost = max(costs)
        if cost <= 0:
            raise ValueError(f"{workload}: cannot measure positive retention cost")
        # Charge the full target on top of the compact arm peak, conservatively
        # double-counting the small retained window in that baseline.
        base = max(row["VmRSS"] for row in bounded) * 1024
        estimate = base + cost * peak
        pairs[workload] = dict(peak_compact_bytes=base, marginal_bytes_per_revision=cost,
                               estimated_bytes=estimate,
                               headroom_bytes=((memory_mib - reserve_mib) << 20) - estimate,
                               extrapolated=peak > raw[-1]["current_revision"] - raw[0]["current_revision"],
                               resyncs=max(a[-1]["watch_resyncs_total"] for a in (bounded, raw)),
                               lag_cancels=max(a[-1]["watch_lag_cancels_total"] for a in (bounded, raw)))
    return dict(retention=target, peak_revisions=peak, memory_mib=memory_mib, reserve_mib=reserve_mib,
                workloads=pairs, within_budget=all(p["headroom_bytes"] >= 0 for p in pairs.values()))


def deployment(report, profile):
    """Check one member under failover load. All peaks include reconnect overlap."""
    fields = set("""voters ready_voters withdraw_ms removal_ms stop_ms close_flush_ms
                    watch_budget peak_watches peak_fd fd_limit disk_peak_mib disk_limit_mib
                    extra_rss_mib""".split())
    if not isinstance(profile, dict) or set(profile) != fields:
        raise ValueError("expected deployment fields: " + ", ".join(sorted(fields)))
    for key, value in profile.items():
        if type(value) is not int or value < (0 if key == "peak_watches" else 1):
            raise ValueError("invalid deployment field: " + key)
    p = profile
    if (p["ready_voters"] > p["voters"] or p["withdraw_ms"] > 30000
            or p["watch_budget"] > 2048):
        raise ValueError("invalid voter count, withdrawal time or watch budget")
    stop_floor = 11000 + p["withdraw_ms"] + p["close_flush_ms"]
    headroom = dict(
        voters=p["ready_voters"] - 1 - (p["voters"] // 2 + 1),
        withdrawal_ms=p["withdraw_ms"] - p["removal_ms"],
        stop_ms=p["stop_ms"] - stop_floor,
        watches=p["watch_budget"] - p["peak_watches"],
        fd=p["fd_limit"] - p["peak_fd"],
        disk_mib=p["disk_limit_mib"] - p["disk_peak_mib"],
    )
    blockers = [key for key, value in headroom.items() if value <= 0 and key != "voters"]
    if headroom["voters"] < 0:
        blockers.append("quorum")
    for name, sample in report["workloads"].items():
        key = name + "_bytes"
        headroom[key] = sample["headroom_bytes"] - (p["extra_rss_mib"] << 20)
        if headroom[key] <= 0:
            blockers.append(key)
        if sample["extrapolated"] or sample["resyncs"] or sample["lag_cancels"]:
            blockers.append(name + "_evidence")
    return dict(headroom=headroom, blockers=blockers, passed=not blockers)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    for flag in ("peak-revisions-per-sec", "replay-window-secs", "memory-mib", "reserve-mib"):
        parser.add_argument("--" + flag, type=int, required=True)
    parser.add_argument("--compaction-lag-secs", type=int, default=15,
                        help="Include the check interval plus measured compaction delay")
    parser.add_argument("--deployment", type=Path, help="Strict per-member failover preflight JSON")
    args = parser.parse_args()
    try:
        report = plan(args.directory, args.peak_revisions_per_sec, args.replay_window_secs,
                      args.memory_mib, args.reserve_mib, args.compaction_lag_secs)
        if args.deployment:
            report["deployment"] = deployment(report, json.loads(args.deployment.read_text()))
    except (ValueError, KeyError, OSError, TypeError) as exc:
        parser.error(str(exc))
    print(json.dumps(report, indent=2))
    passed = report["within_budget"] and (not args.deployment or report["deployment"]["passed"])
    raise SystemExit(0 if passed else 1)
