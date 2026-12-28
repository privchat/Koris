"""Run as root on a disposable Linux VM: peer-partition.py /path/to/koris /path/to/test.kexe.

Only Raft crosses namespaces. Each SDK uses the loopback listener of its own
member. The isolated bridge has no connection to the host network.
"""
from contextlib import ExitStack
import os
from pathlib import Path
import re
import runpy
import secrets
import subprocess as sp
import sys
import tempfile
import time

peer = runpy.run_path(str(Path(__file__).with_name("peer-soak.py")))
server, test = [Path(p).resolve(strict=True) for p in sys.argv[1:]]
names = ["n0", "n1", "n2"]
prefix = "kp" + secrets.token_hex(4)
hosts = {n: f"192.0.2.{i+1}" for i, n in enumerate(names)}
urls = {n: f"https://{hosts[n]}:2380" for n in names}
group = ",".join(f"{n}={urls[n]}" for n in names)


def ns(n, *args):
    return ["ip", "netns", "exec", prefix + n, *args]


def ip(n, *args):
    sp.run(["ip", "-n", prefix + n, *args], check=True)


def metrics(n):
    data = sp.check_output(ns(n, "curl", "--noproxy", "*", "-fsS", "-m", "2",
                              "http://127.0.0.1:2381/metrics"), text=True)

    def read(key):
        match = re.search(rf"^{key}\s+([0-9.e+-]+)", data, re.M)
        if not match:
            raise LookupError(key)
        return int(float(match[1]))
    return read("etcd_server_is_leader"), read("etcd_debugging_mvcc_current_revision")


def wait_for(nodes, floor=1):
    deadline = time.monotonic() + 35
    while time.monotonic() < deadline:
        if any(p.poll() is not None for p in processes):
            raise RuntimeError("member exited")
        try:
            states = {n: metrics(n) for n in nodes}
            leaders = [n for n, (leader, _) in states.items() if leader]
            revisions = {r for _, r in states.values()}
            if len(leaders) == len(revisions) == 1 and min(revisions) >= floor:
                return leaders[0], min(revisions)
        except (sp.CalledProcessError, LookupError):
            pass
        time.sleep(.25)
    raise TimeoutError(nodes)


def writes(n, minority=False):
    env = dict(os.environ, KORIS_DISPOSABLE="1", KORIS_MODE="soak", KORIS_PORT="2379",
               KORIS_SECONDS="1", KORIS_ROUNDS="1", KORIS_PROFILE="put", KORIS_WORKERS="2")
    result = sp.run(ns(n, test), env=env, stdout=sp.PIPE, stderr=sp.STDOUT, timeout=45, text=True)
    if minority:
        rejection = re.search(r"^koris.KorisException: koris error (4|14)$", result.stdout, re.M)
        if not result.returncode or not rejection or "KORIS_SOAK_OK" in result.stdout:
            raise RuntimeError("unexpected minority result: " + result.stdout[:1400])
        print("minority write unconfirmed, code", rejection[1])
    elif result.returncode or "KORIS_SOAK_OK workers=2 batches=200" not in result.stdout:
        raise RuntimeError(result.stdout[-1000:])


with tempfile.TemporaryDirectory() as tmp, ExitStack() as stack:
    root = Path(tmp)
    peer["certificates"](root, names, hosts)
    for n in ["sw", *names]:
        sp.run(["ip", "netns", "add", prefix+n], check=True)
        stack.callback(sp.run, ["ip", "netns", "del", prefix+n], check=True)
    ip("sw", "link", "add", "br0", "type", "bridge")
    ip("sw", "link", "set", "br0", "up")
    processes = []
    for n in names:
        ip("sw", "link", "add", n, "type", "veth", "peer", "name", "eth0", "netns", prefix+n)
        ip("sw", "link", "set", n, "master", "br0", "up")
        ip(n, "addr", "add", hosts[n]+"/24", "dev", "eth0")
        for dev in ("lo", "eth0"):
            ip(n, "link", "set", dev, "up")
        node = sp.Popen(ns(n, server, "--name", n, "--data-dir", n, "--client-addr", "127.0.0.1:2379",
                           "--listen-metrics-url", "127.0.0.1:2381", "--listen-peer-urls", urls[n],
                           "--initial-advertise-peer-urls", urls[n], "--initial-cluster", group,
                           "--initial-cluster-token", prefix, "--peer-client-cert-auth", "--peer-cert-file",
                           n+".crt", "--peer-key-file", n+".key", "--peer-trusted-ca-file", "ca.crt"),
                        cwd=root, env=dict(os.environ, TOKIO_WORKER_THREADS="2", RUST_LOG="error"))
        processes.append(node)
        stack.callback(peer["stop"], node)
    old, base = wait_for(names)
    others = [n for n in names if n != old]
    # Delay a follower while the other two maintain quorum.
    sp.run(ns(others[1], "tc", "qdisc", "add", "dev", "eth0", "root",
              "netem", "delay", "100ms"), check=True)
    writes(others[0])
    sp.run(ns(others[1], "tc", "qdisc", "del", "dev", "eth0", "root"), check=True)
    old, before = wait_for(names, base+200)
    others = [n for n in names if n != old]
    start = time.monotonic()
    ip("sw", "link", "set", old, "down")
    new, _ = wait_for(others, before)
    print("isolated", old, "majority leader", new, "observed after", time.monotonic()-start)
    writes(old, minority=True)
    if metrics(old)[1] != before:
        raise RuntimeError("minority advanced")
    writes(new)
    _, majority = wait_for(others, before+200)
    ip("sw", "link", "set", old, "up")
    _, caught_up = wait_for(names, majority)
    if caught_up != before + 200:
        raise RuntimeError(f"unexpected committed revision {caught_up} after partition")
    writes(old)
    print("rejoined", wait_for(names, majority+200))
