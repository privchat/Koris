"""Disposable Linux stores. CPU starvation and WAL stalls are injected separately."""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import runpy
import signal
import subprocess as sp
import sys
import tempfile
import urllib.request
import re
import time

server, interop, native, shim = [Path(p).resolve(strict=True) for p in sys.argv[1:]]
api = runpy.run_path(str(interop))
peer = runpy.run_path(str(Path(__file__).with_name("peer-soak.py")))
ports = api["ports"](9)


def scenario(index):
    profile = ("session", "put", "watch")[index]
    port, raft, metrics = ports[index*3:index*3+3]
    url = f"http://127.0.0.1:{raft}"
    args = [server, "--client-addr", f"127.0.0.1:{port}", "--listen-peer-urls", url,
            "--initial-advertise-peer-urls", url, "--initial-cluster", "default="+url,
            "--listen-metrics-url", f"127.0.0.1:{metrics}"]
    with tempfile.TemporaryDirectory() as root, tempfile.TemporaryFile() as log:
        gate = Path(root, "stall")
        env = dict(os.environ, TOKIO_WORKER_THREADS="2", LD_PRELOAD=str(shim),
                   KORIS_TEST_SYNC_GATE=str(gate), KORIS_TEST_WAL_ONLY="1",
                   KORIS_TEST_SYNC_MS="2250" if profile == "put" else "750",
                   RUST_LOG="warn,koris::server::wire=debug")
        node = sp.Popen(args, env=env, cwd=root, stdout=log, stderr=sp.STDOUT)
        try:
            api["ready"](node, metrics)
            client = dict(os.environ, KORIS_DISPOSABLE="1", KORIS_PORT=str(port),
                          KORIS_MODE="soak", KORIS_PROFILE=profile, KORIS_SECONDS="1",
                          KORIS_WORKERS="8", KORIS_ROUNDS="1")
            with sp.Popen([native], env=client, cwd=root, stdout=sp.PIPE,
                          stderr=sp.STDOUT, text=True) as driver:
                try:
                    deadline = time.monotonic()+15
                    while peer["sample"](metrics, node)["revision"] < 40:
                        if time.monotonic() > deadline or driver.poll() is not None:
                            raise RuntimeError(f"{profile} workload not ready")
                        time.sleep(.05)
                    if profile == "session":
                        # Cross one probe timeout but remain inside the 8s lease.
                        # Stop shortly before the first probe (8s / 3). Resume on
                        # actual retry, independent of runner speed after startup.
                        time.sleep(2.0)
                        offset = os.fstat(log.fileno()).st_size
                        driver.send_signal(signal.SIGSTOP)
                        try:
                            deadline = time.monotonic() + 3.95
                            while b"retrying missed session probe" not in os.pread(
                                    log.fileno(), 65536, offset):
                                if time.monotonic() >= deadline:
                                    raise RuntimeError("no probe retry observed before resume deadline")
                                time.sleep(.01)
                        finally:
                            driver.send_signal(signal.SIGCONT)
                    else:
                        gate.touch()
                        time.sleep(3)
                        gate.unlink()
                    output = driver.communicate(timeout=50)[0]
                finally:
                    if driver.poll() is None:
                        driver.kill()
            stats = peer["sample"](metrics, node)
            if profile == "put":
                if (driver.returncode == 0 or "koris error 8" not in output
                        or "koris error 4" in output or stats["fsync_max_ms"] < 2250):
                    raise RuntimeError(output[:1600])
                with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
                        f"http://127.0.0.1:{metrics}/metrics", timeout=5) as response:
                    body = response.read().decode()
                def gauge(name):
                    return float(re.search(rf"^koris_proposal_{name}\s+([0-9.e+-]+)", body, re.M)[1])
                if gauge("expired_total") < 1 or gauge("wait_max_us") < 2_000_000:
                    raise RuntimeError("missing pre-Raft expiry evidence")
                # This is a fresh workload. Never count a refusal as a completed write.
                time.sleep(3)
                rev = peer["sample"](metrics, node)["revision"]
                recovery = sp.run([native], cwd=root, env=client, stdout=sp.PIPE,
                                  stderr=sp.STDOUT, text=True, timeout=45, check=True)
                if ("KORIS_SOAK_OK workers=8 batches=800" not in recovery.stdout or
                        peer["sample"](metrics, node)["revision"] != rev+800):
                    raise RuntimeError("recovery write count mismatch")
            elif driver.returncode or "KORIS_SOAK_OK workers=8 batches=800" not in output:
                raise RuntimeError(output[:1600])
            elif profile == "watch" and stats["fsync_max_ms"] < 750:
                raise RuntimeError("missed WAL delay")
        finally:
            peer["stop"](node)
        log.seek(0)
        data = log.read()
        if profile == "session" and (b"retrying missed session probe" not in data or
                                     b"closing bound session" in data):
            raise RuntimeError("expected a real missed probe followed by recovery")
        print(profile, "ok", stats["fsync_max_ms"], flush=True)


with ThreadPoolExecutor(3) as pool:
    list(pool.map(scenario, range(3)))
