"""Loopback-only TCP readiness router against three real mTLS Raft peers."""
from contextlib import ExitStack
import os
from pathlib import Path
import runpy
import select
import socket
import socketserver
import subprocess
import sys
import threading
import time
import urllib.request
import urllib.error


def probe(port, path):
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with http.open(f"http://127.0.0.1:{port}/{path}", timeout=2) as r:
            return r.status
    except urllib.error.HTTPError as e:
        with e:
            return e.code


def verify(root, nodes, ports, driver, baseline, sample):
    leader, = [i for i, row in enumerate(baseline) if row["leader"]]
    order = [leader] + [i for i in range(3) if i != leader]
    routes = []

    class Relay(socketserver.BaseRequestHandler):
        def handle(self):
            for i in order:
                try:
                    if probe(ports[i+6], "readyz") != 200:
                        continue
                    upstream = socket.create_connection(("127.0.0.1", ports[i]), timeout=3)
                except OSError:
                    continue
                routes.append(i)
                with upstream:
                    sockets = [self.request, upstream]
                    while True:
                        readable, _, _ = select.select(sockets, [], [], 15)
                        if not readable:
                            return
                        for src in readable:
                            buf = src.recv(65536)
                            if not buf:
                                return
                            (upstream if src is self.request else self.request).sendall(buf)
            # With no ready backend, fail closed.

    def expect(client, line):
        if not select.select([client.stdout], [], [], 12)[0] or client.stdout.readline().strip() != line:
            raise RuntimeError(f"missing {line}, routes={routes}")

    with ExitStack() as stack:
        relay = stack.enter_context(socketserver.ThreadingTCPServer(("127.0.0.1", 0), Relay))
        thread = threading.Thread(target=relay.serve_forever, daemon=True)
        thread.start()
        stack.callback(relay.shutdown)

        def connect():
            client = subprocess.Popen([driver], cwd=root, stdin=subprocess.PIPE,
                                      stdout=subprocess.PIPE, text=True,
                                      env=dict(os.environ, KORIS_DISPOSABLE_PORT=str(relay.server_address[1])))
            stack.enter_context(client)
            stack.callback(lambda: client.kill() if client.poll() is None else None)
            expect(client, "ready")
            return client

        def send(client, command):
            print(command, file=client.stdin, flush=True)

        old = connect()
        if routes != [leader]:
            raise RuntimeError("initial connection missed leader")
        send(old, "put 1")
        expect(old, "ok put 1")
        victim = nodes[leader]
        metrics = ports[leader+6]
        gate = root / f"{leader}.delay"
        gate.touch()
        send(old, "put 2")
        deadline = time.monotonic() + 3
        while sample(metrics, victim)["fsync_inflight_ms"] < 15:
            if time.monotonic() > deadline:
                raise TimeoutError("no in-flight WAL sync")
            time.sleep(.005)
        gate.unlink()
        start = time.monotonic()
        victim.terminate()
        while probe(metrics, "readyz") != 503:
            if time.monotonic() - start > 2:
                raise TimeoutError("not withdrawn")
            time.sleep(.02)
        removed = time.monotonic() - start
        if probe(metrics, "livez") != 200:
            raise RuntimeError("liveness lost during withdrawal")
        new = connect()
        if routes[-1] == leader or victim.poll() is not None:
            raise RuntimeError("expected routing away from a still-live draining leader")
        path = root / f"{leader}.log"
        while "fencing client requests" not in path.read_text():
            if time.monotonic() - start > 2:
                raise TimeoutError("missing request fence")
            time.sleep(.005)
        fenced = time.monotonic() - start
        if fenced < .5 or sample(metrics, victim)["fsync_inflight_ms"] < 15:
            raise RuntimeError("expected in-flight write at fence after withdrawal window")
        expect(old, "ok put 2")
        elapsed = time.monotonic() - start
        if victim.wait(timeout=18):
            raise RuntimeError("unclean exit")
        log = (root / f"{leader}.log").read_text()
        markers = ["fencing client requests", "client requests drained",
                   "planned leader handoff confirmed", "applied state is durable; stopped"]
        positions = [log.find(m) for m in markers]
        if min(positions) < 0 or positions != sorted(positions) or "session drain incomplete" in log:
            raise RuntimeError(f"missing shutdown evidence {positions}")
        for command in ["get 1", "get 2", "put 3", "get 3"]:
            send(new, command)
            expect(new, "ok " + command)
        print(f"DEPLOY_OK routes={routes} withdrawn_s={removed:.3f} fenced_s={fenced:.3f} ack_s={elapsed:.3f}")


if __name__ == "__main__":
    peer = runpy.run_path(str(Path(__file__).with_name("peer-soak.py")))
    os.environ["KORIS_TEST_SYNC_MS"] = "950"
    peer["run"](*(Path(p).resolve(strict=True) for p in sys.argv[1:4]), 60, deployment=verify)
