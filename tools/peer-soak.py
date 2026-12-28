"""Run the Kotlin/Native soak against three disposable Linux Koris processes over mutual TLS.

Usage: python3 tools/peer-soak.py <release/koris> <koris-kotlin/tools/koris-interop.py> <test.kexe> [seconds]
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


def certificates(root, names):
    def openssl(*args):
        subprocess.run(["openssl", *args], cwd=root, check=True, stdout=subprocess.DEVNULL)

    key = ["-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes"]
    openssl("req", "-new", "-x509", *key, "-days", "1", "-subj", "/CN=peer-soak",
            "-keyout", "ca.key", "-out", "ca.crt", "-addext", "basicConstraints=critical,CA:TRUE")
    (root / "ext").write_text("subjectAltName=IP:127.0.0.1\nextendedKeyUsage=serverAuth,clientAuth\n")
    for name in names:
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

    def gauge(name):
        return int(float(re.search(rf"^{name}\s+([0-9.e+-]+)", metrics, re.M)[1]))

    proc = Path(f"/proc/{node.pid}")
    return dict(revision=gauge("etcd_debugging_mvcc_current_revision"),
                applied=gauge("etcd_server_proposals_applied_total"),
                snapshot=gauge("koris_raft_snapshot_index"),
                purge=gauge("koris_wal_synced_purge_index"),
                watches=gauge("etcd_debugging_mvcc_watcher_total"),
                fd=len(list((proc / "fd").iterdir())),
                rss=int(re.search(r"VmRSS:\s+(\d+)", (proc / "status").read_text())[1]))


def run(server, interop, test, seconds):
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
        for i, name in enumerate(names):
            args = [server, "--name", name, "--data-dir", name, "--client-addr", f"127.0.0.1:{ports[i]}",
                    "--listen-metrics-url", f"127.0.0.1:{ports[6+i]}", "--listen-peer-urls", urls[i],
                    "--initial-advertise-peer-urls", urls[i], "--initial-cluster", group,
                    "--initial-cluster-token", token, "--peer-client-cert-auth", "--peer-cert-file", name+".crt",
                    "--peer-key-file", name+".key", "--peer-trusted-ca-file", "ca.crt",
                    "--auto-compaction-retention", "1000"]
            node = subprocess.Popen(args, cwd=tmp, env=dict(os.environ, TOKIO_WORKER_THREADS="2"),
                                    stdout=subprocess.DEVNULL)
            stack.callback(stop, node)
            nodes.append(node)
        for port, node in zip(ports[6:], nodes):
            helpers["ready"](node, port)
        start = time.monotonic()

        def measure():
            values = [sample(p, n) for p, n in zip(ports[6:], nodes)]
            print(json.dumps(dict(seconds=round(time.monotonic()-start), members=values)), flush=True)
            return values

        baseline = measure()
        env = dict(os.environ, KORIS_PORT=str(ports[0]), KORIS_DISPOSABLE="1", KORIS_PROFILE="watch",
                   KORIS_MODE="soak", KORIS_WORKERS="8", KORIS_SECONDS=str(seconds), K07_VERIFY_RELEASE="1")
        env.pop("KORIS_ROUNDS", None)
        output = stack.enter_context(tempfile.TemporaryFile())
        child = subprocess.Popen([test], cwd=tmp, env=env, stdout=output, stderr=subprocess.STDOUT)
        stack.callback(stop, child)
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
        if child.returncode or "KORIS_SOAK_OK workers=8" not in result:
            raise RuntimeError("soak did not complete")
        time.sleep(15)
        final = measure()
        if len({v["revision"] for v in final}) != 1 or any(
                v["revision"] <= old["revision"] or v["watches"] or v["fd"] > old["fd"]+2
                for v, old in zip(final, baseline)):
            raise RuntimeError("replicas or resources did not converge")
        for node in nodes:
            stop(node)
            if node.returncode:
                raise RuntimeError("unclean shutdown")


if __name__ == "__main__":
    run(*(Path(p).resolve(strict=True) for p in sys.argv[1:4]), int(sys.argv[4]) if len(sys.argv)>4 else 1800)
