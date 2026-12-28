"""Collect host and Linux guest samples for one disposable trace-put run.

Use an empty shared directory per run. The host timestamps guest challenges,
so no assumption of synchronized host and guest wall clocks is necessary.
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import time


def write(path, text):
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text)
    tmp.replace(path)


def host(root):
    deadline = time.monotonic() + 720
    index = 0
    previous = time.monotonic_ns()
    with (root / "host.jsonl").open("x") as out:
        while time.monotonic() < deadline:
            if (root / "done").exists():
                return
            if (root / f"ping-{index}").exists():
                token = (root / f"ping-{index}").read_text()
                now = time.monotonic_ns()
                write(root / f"pong-{index}", f"{token} {now}")
                index += 1
            now = time.monotonic_ns()
            print(json.dumps(dict(ns=now, load1=os.getloadavg()[0],
                                  gap_us=(now-previous)//1000)), file=out, flush=True)
            previous = now
            time.sleep(.02)
    raise TimeoutError("guest did not finish")


def calibrate(root, base):
    best = None
    for index in range(base, base+8):
        start = time.time_ns()
        write(root / f"ping-{index}", str(start))
        limit = time.monotonic() + 5
        while time.monotonic() < limit:
            try:
                token, stamp = map(int, (root / f"pong-{index}").read_text().split())
            except FileNotFoundError:
                pass
            else:
                end = time.time_ns()
                if token == start:
                    point = (end-start, (start+end)//2-stamp)
                    if best is None or point < best:
                        best = point
                    break
            time.sleep(.002)
        else:
            raise TimeoutError("no host clock handshake")
    return best


def pressure():
    row = {}
    for label in ("cpu", "memory", "io"):
        path = Path("/proc/pressure") / label
        if path.exists():
            row[label + "_us"] = int(path.read_text().splitlines()[0].split("total=")[1])
    return row


def guest(root, command):
    before = calibrate(root, 0)
    inject_enabled = bool(os.getenv("KORIS_TEST_SYNC_LIB"))
    gate = Path.cwd() / "delay"
    if inject_enabled and (os.getenv("KORIS_TEST_SYNC_GATE") != str(gate)
                           or gate.exists() or gate.is_symlink()):
        raise ValueError("use a fresh private working directory with KORIS_TEST_SYNC_GATE=$PWD/delay")
    with (root / "guest.jsonl").open("x") as out:
        proc = subprocess.Popen(command, start_new_session=True)
        start = time.monotonic()
        try:
            while proc.poll() is None:
                elapsed = time.monotonic()-start
                if elapsed > 650:
                    raise TimeoutError("trace deadline")
                inject = inject_enabled and .2 <= elapsed % 1 < .28
                if inject:
                    gate.touch()
                elif inject_enabled:
                    gate.unlink(missing_ok=True)
                row = dict(ns=time.time_ns(), monotonic_ns=time.monotonic_ns(),
                           delay=inject, **pressure())
                # The disposable runner starts one server and one client.
                children = Path(f"/proc/{proc.pid}/task/{proc.pid}/children")
                try:
                    child_ids = children.read_text().split()
                except (FileNotFoundError, ProcessLookupError):
                    child_ids = []
                for pid in child_ids:
                    try:
                        tasks = Path(f"/proc/{pid}/task")
                        if (tasks / pid / "comm").read_text().strip() != "koris":
                            continue
                        for task in tasks.iterdir():
                            if (task / "comm").read_text().strip() == "raft-wal":
                                sched = (task / "schedstat").read_text().split()
                                row["wal_run_ns"], row["wal_wait_ns"] = map(int, sched[:2])
                                break
                    except (FileNotFoundError, ProcessLookupError):
                        continue
                print(json.dumps(row), file=out)
                time.sleep(.02)
            if proc.returncode:
                raise RuntimeError(f"trace failed: {proc.returncode}")
        finally:
            if inject_enabled:
                gate.unlink(missing_ok=True)
            if proc.poll() is None:
                import signal
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
    after = calibrate(root, 8)
    write(root / "clock.json", json.dumps([before, after]))


if __name__ == "__main__":
    mode, directory, *command = sys.argv[1:]
    shared = Path(directory).resolve(strict=True)
    if mode == "host":
        host(shared)
    elif mode == "guest":
        try:
            guest(shared, command)
        finally:
            (shared / "done").touch()
    else:
        raise ValueError("expected host or guest")
