"""Run the Kotlin/Native soak against three disposable Linux Koris processes over mutual TLS.

Usage: python3 tools/peer-soak.py <release/koris> <koris-kotlin/tools/koris-interop.py> <test.kexe> [seconds]
For disposable Linux tests only, set KORIS_TEST_SYNC_LIB to the compiled
peer-sync-delay.so and KORIS_TEST_SYNC_MS to 350 or 450. Use >= 30 seconds.
Compare: python3 tools/peer-soak.py --compare BEFORE AFTER koris-interop.py put_cost
"""
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import runpy
import secrets
import subprocess
import sys
import tempfile
import time
import urllib.request


def member(name):
    value = 0xcbf29ce484222325
    for byte in name.encode():
        value = ((value ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return max(value & 0x7fffffffffffffff, 1)


def certificates(root, names, addresses=None):
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=root, check=True, stdout=subprocess.DEVNULL)

    key = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
    openssl("req", "-new", "-x509", *key, "-days", "1", "-subj", "/CN=peer-soak",
            "-keyout", "ca.key", "-out", "ca.crt", "-addext", "basicConstraints=critical,CA:TRUE")
    for name in names:
        host = addresses[name] if addresses else "127.0.0.1"
        (root / "ext").write_text(f"subjectAltName=IP:{host}\nextendedKeyUsage=serverAuth,clientAuth\n")
        openssl("req", "-new", *key, "-subj", f"/CN=member-{member(name)}",
                "-keyout", name + ".key", "-out", name + ".csr")
        openssl("x509", "-req", "-in", name + ".csr", "-CA", "ca.crt", "-CAkey", "ca.key",
                "-CAcreateserial", "-extfile", "ext", "-days", "1", "-out", name + ".crt")


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()
            raise


def sample(port, node):
    if node.poll() is not None:
        raise RuntimeError(f"member exited with {node.returncode}")
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(
            f"http://127.0.0.1:{port}/metrics", timeout=5) as response:
        metrics = response.read().decode()

    def metric(name):
        return float(re.search(rf"^{name}\s+([0-9.e+-]+)", metrics, re.M)[1])

    def gauge(name):
        return int(metric(name))

    proc = Path(f"/proc/{node.pid}")
    return dict(leader=gauge("etcd_server_is_leader"),
                fsync_max_ms=1000*metric("fastetcd_wal_fsync_max_seconds"),
                fsync_inflight_ms=1000*metric("fastetcd_wal_fsync_inflight_seconds"),
                elections=gauge("etcd_server_leader_changes_seen_total(?:_total)?"),
                revision=gauge("etcd_debugging_mvcc_current_revision"),
                applied=gauge("etcd_server_proposals_applied_total"),
                snapshot=gauge("koris_raft_snapshot_index"),
                purge=gauge("koris_wal_synced_purge_index"),
                watches=gauge("etcd_debugging_mvcc_watcher_total"),
                fd=len(list((proc / "fd").iterdir())),
                rss=int(re.search(r"VmRSS:\s+(\d+)", (proc / "status").read_text())[1]))


def run(server, interop, test, seconds, *, benchmark=False, deployment=None):
    helpers = runpy.run_path(str(interop))
    ports = helpers["ports"](9)
    names = ["n0", "n1", "n2"]
    urls = [f"https://127.0.0.1:{port}" for port in ports[3:6]]
    group = ",".join(f"{name}={url}" for name, url in zip(names, urls))
    token = secrets.token_hex(16)
    with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
        root = Path(tmp)
        certificates(root, names)
        nodes = []
        node_env = dict(os.environ, TOKIO_WORKER_THREADS="2")
        inject = os.environ.get("KORIS_TEST_SYNC_LIB")
        gate = root / "sync-delay"
        if deployment and not inject:
            raise ValueError("deployment needs KORIS_TEST_SYNC_LIB")
        if inject:
            delay = int(os.environ["KORIS_TEST_SYNC_MS"])
            if benchmark or seconds < 30 or not 1 <= delay <= 1000:
                raise ValueError("sync delay requires a >=30s soak and 1..1000 ms")
            node_env.update(LD_PRELOAD=str(Path(inject).resolve(strict=True)),
                            KORIS_TEST_SYNC_GATE=str(gate))
        for i, name in enumerate(names):
            args = [server, "--name", name, "--data-dir", name, "--client-addr", f"127.0.0.1:{ports[i]}",
                    "--listen-metrics-url", f"127.0.0.1:{ports[6+i]}", "--listen-peer-urls", urls[i],
                    "--initial-advertise-peer-urls", urls[i], "--initial-cluster", group,
                    "--initial-cluster-token", token, "--peer-client-cert-auth", "--peer-cert-file", name+".crt",
                    "--peer-key-file", name+".key", "--peer-trusted-ca-file", "ca.crt",
                    "--auto-compaction-retention", "1000"]
            output = sys.stderr if os.getenv("KORIS_SOAK_LOG") else subprocess.DEVNULL
            if deployment:
                args.extend(["--handoff-on-term", "--withdraw-ms", "500"])
                output = stack.enter_context((root / f"{i}.log").open("wb"))
                node_env.update(RUST_LOG="info", KORIS_TEST_WAL_ONLY="1",
                                KORIS_TEST_SYNC_GATE=str(root / f"{i}.delay"))
            node = subprocess.Popen(args, cwd=tmp, env=node_env, stdout=output)
            stack.callback(stop, node)
            nodes.append(node)
        for port, node in zip(ports[6:], nodes):
            helpers["ready"](node, port)
        start = time.monotonic()

        def measure():
            values = [sample(p, n) for p, n in zip(ports[6:], nodes)]
            pressure = Path("/proc/pressure/io")
            print(json.dumps(dict(seconds=round(time.monotonic()-start), members=values,
                                  io=pressure.read_text().splitlines() if pressure.exists() else [])), flush=True)
            return values

        baseline = measure()
        if deployment:
            return deployment(root, nodes, ports, test, baseline, sample)
        if benchmark:
            # A new database applies its start revision asynchronously.
            while any(v["revision"] == 0 for v in baseline):
                if time.monotonic() - start > 30:
                    raise TimeoutError("start revision not applied")
                time.sleep(0.25)
                baseline = measure()
            leaders = [i for i, v in enumerate(baseline) if v["leader"]]
            if len(leaders) != 1:
                raise RuntimeError("expected one leader")
            leader = leaders[0]
            env = dict(os.environ, KORIS_DISPOSABLE_PORT=str(ports[leader]))
            with subprocess.Popen([test], cwd=tmp, env=env, stdout=subprocess.PIPE,
                                  text=True) as driver:
                try:
                    while driver.poll() is None:
                        try:
                            driver.wait(timeout=1)
                        except subprocess.TimeoutExpired:
                            measure()
                            if time.monotonic()-start > 600:
                                raise TimeoutError("put_cost exceeded 600s")
                finally:
                    if driver.poll() is None:
                        driver.kill()
                if driver.returncode:
                    raise RuntimeError("put_cost failed")
                result = driver.stdout.read().strip()
            time.sleep(2)
            final = measure()
            if any(v["revision"] != baseline[leader]["revision"] + 10200
                   or v["elections"] != baseline[i]["elections"] or v["leader"] != int(i == leader) for i, v in enumerate(final)):
                raise RuntimeError("leader moved or replication incomplete")
            print(json.dumps(dict(binary=server.name, result=result)), flush=True)
            return
        client_index = 0
        if inject:
            # A direct leader write bypasses the shared ForwardWrite session.
            while sum(v["leader"] for v in baseline) != 1:
                if time.monotonic() - start > 30:
                    raise RuntimeError("expected one leader before injection")
                time.sleep(0.25)
                baseline = measure()
            client_index = next(i for i, v in enumerate(baseline) if not v["leader"])
        env = dict(os.environ, KORIS_PORT=str(ports[client_index]), KORIS_DISPOSABLE="1", KORIS_PROFILE="watch",
                   KORIS_MODE="soak", KORIS_WORKERS="8", KORIS_SECONDS=str(seconds), K07_VERIFY_RELEASE="1")
        env.pop("KORIS_ROUNDS", None)
        output = stack.enter_context(tempfile.TemporaryFile())
        child = subprocess.Popen([test], cwd=tmp, env=env, stdout=output, stderr=subprocess.STDOUT)
        stack.callback(stop, child)
        if inject:
            time.sleep(6)
            gate.touch()
        while child.poll() is None:
            try:
                child.wait(timeout=15)
            except subprocess.TimeoutExpired:
                measure()
                if time.monotonic()-start > seconds+120:
                    raise TimeoutError("soak stalled")
        output.seek(0)
        result = output.read().decode(errors="replace")
        # Kotlin/Native prints the cause before its long worker stack.
        # Bound diagnostics but retain the exception and final test summary.
        print(result if len(result) <= 32768 else result[:16384] + "\n…\n" + result[-16384:], file=sys.stderr)
        if child.returncode:
            measure()
        if child.returncode or "KORIS_SOAK_OK workers=8" not in result:
            raise RuntimeError("soak did not complete")
        if inject:
            gate.unlink()
        time.sleep(15)
        final = measure()
        if inject and any(v["fsync_max_ms"] < delay for v in final):
            raise RuntimeError("WAL sync delay not observed on every member")
        if len({v["revision"] for v in final}) != 1 or any(
                v["revision"] <= old["revision"] or v["watches"] or v["fd"] > old["fd"]+2
                for v, old in zip(final, baseline)):
            raise RuntimeError("replicas or resources did not converge")
        for node in nodes:
            stop(node)
            if node.returncode:
                raise RuntimeError("unclean shutdown")


if __name__ == "__main__":
    if sys.argv[1] == "--compare":
        before, after, interop, driver = (Path(p).resolve(strict=True) for p in sys.argv[2:])
        for binary in (before, after, after, before):
            run(binary, interop, driver, 0, benchmark=True)
        sys.exit(0)
    run(*(Path(p).resolve(strict=True) for p in sys.argv[1:4]), int(sys.argv[4]) if len(sys.argv)>4 else 1800)
