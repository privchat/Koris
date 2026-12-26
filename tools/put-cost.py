"""Usage: python3 tools/put-cost.py CLIENT BEFORE_SERVER AFTER_SERVER"""
from contextlib import ExitStack
import socket
import urllib.request
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

def ports(count=3):
    with ExitStack() as stack:
        sockets = [stack.enter_context(socket.socket()) for _ in range(count)]
        for sock in sockets:
            sock.bind(("127.0.0.1", 0))
        return [sock.getsockname()[1] for sock in sockets]


def ready(process, metrics):
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError("koris failed to start")
        try:
            with http.open(f"http://127.0.0.1:{metrics}/readyz", timeout=1) as response:
                if response.status == 200:
                    return
        except (OSError, urllib.error.URLError):
            time.sleep(0.1)
    raise TimeoutError("koris readiness timeout")


def run(binary, driver):
    client, peer, metrics = ports()
    url = f"http://127.0.0.1:{peer}"
    with tempfile.TemporaryDirectory() as wd, tempfile.TemporaryFile() as log:
        args = [binary, "--data-dir", wd + "/db",
                "--client-addr", f"127.0.0.1:{client}",
                "--listen-metrics-url", f"127.0.0.1:{metrics}", "--listen-peer-urls", url,
                "--initial-advertise-peer-urls", url, "--initial-cluster", f"default={url}"]
        with subprocess.Popen(args, cwd=wd, stdout=log, stderr=log) as node:
            try:
                ready(node, metrics)
                result = subprocess.check_output([driver], cwd=wd, text=True, timeout=600,
                    env=dict(os.environ, KORIS_DISPOSABLE_PORT=str(client)))
                http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
                with http.open(f"http://127.0.0.1:{metrics}/metrics", timeout=5) as response:
                    stats = [line for line in response.read().decode().splitlines()
                             if line.startswith(("fastetcd_wal_fsyncs_total ",
                                                 "fastetcd_wal_fsync_seconds_total ",
                                                 "fastetcd_wal_fsync_max_seconds "))]
                if len(stats) != 3:
                    raise RuntimeError(f"missing WAL metrics: {stats}")
                print(binary.name, result.strip(), *stats, flush=True)
            finally:
                node.terminate()
                try:
                    node.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    node.kill()


if __name__ == "__main__":
    driver, before, after = map(lambda s: Path(s).resolve(), sys.argv[1:])
    for binary in (before, after, after, before):
        run(binary, driver)
