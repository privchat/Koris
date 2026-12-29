"""Isolated single-member and three-voter disaster drills. Only operates on fresh temporary stores."""
import base64
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import time

fixture = runpy.run_path(str(Path(__file__).with_name("put-cost.py")))


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def digest(path):
    with path.open("rb") as f:
        sha = hashlib.sha256()
        for chunk in iter(lambda: f.read(1024*1024), b""):
            sha.update(chunk)
        return sha.hexdigest()


def cluster_drill(root, server, ctl, probe, env):
    """Stop all voters, restore each member's own image, never clone an identity."""
    from contextlib import ExitStack
    import secrets
    peer = runpy.run_path(str(Path(__file__).with_name("peer-soak.py")))
    names = ["n0", "n1", "n2"]
    peer["certificates"](root, names)
    ids = [peer["member"](n) for n in names]
    ports = fixture["ports"](9)
    urls = [f"https://127.0.0.1:{p}" for p in ports[3:6]]
    group = ",".join(f"{n}={u}" for n, u in zip(names, urls))
    token = secrets.token_hex(16)
    env = dict(env, TOKIO_WORKER_THREADS="2")

    def call(*args, stdin=None, port=None):
        e = dict(env, KORIS_DISPOSABLE_PORT=str(port)) if port else env
        return subprocess.run(args, cwd=root, env=e, input=stdin, text=True,
                              stdout=subprocess.PIPE, check=True, timeout=45).stdout

    def observe(revision):
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            states = [json.loads(call(ctl, "--addr", f"127.0.0.1:{p}", "status")) for p in ports[:3]]
            headers = [s["header"] for s in states]
            check([int(h["member_id"]) for h in headers] == ids, "member identity mismatch")
            leaders = {int(s.get("leader", 0)) for s in states}
            if (len(leaders) == 1 and next(iter(leaders)) in ids
                    and len({s.get("raftTerm") for s in states}) == 1
                    and all(int(h.get("revision", 0)) == revision for h in headers)):
                clusters = {int(h["cluster_id"]) for h in headers}
                check(len(clusters) == 1, "mixed cluster identities")
                return ids.index(leaders.pop()), clusters.pop()
            time.sleep(.2)
        raise TimeoutError(f"voters did not converge at revision {revision}")

    @contextmanager
    def voters(prefix, binary=server):
        with ExitStack() as cleanup:
            nodes = []
            for i, n in enumerate(names):
                args = [binary, "--name", n, "--data-dir", prefix+n, "--client-addr", f"127.0.0.1:{ports[i]}",
                        "--listen-metrics-url", f"127.0.0.1:{ports[i+6]}", "--listen-peer-urls", urls[i],
                        "--initial-advertise-peer-urls", urls[i], "--initial-cluster", group,
                        "--initial-cluster-token", token, "--peer-client-cert-auth", "--peer-cert-file", n+".crt",
                        "--peer-key-file", n+".key", "--peer-trusted-ca-file", "ca.crt"]
                node = subprocess.Popen(args, cwd=root, env=env, stdout=subprocess.DEVNULL)
                cleanup.callback(peer["stop"], node)
                nodes.append(node)
            for i, node in enumerate(nodes):
                fixture["ready"](node, ports[6+i])
            yield nodes
            for node in nodes:
                node.terminate()
            for node in nodes:
                check(node.wait(timeout=30) == 0, "unclean voter stop")

    previous = Path(os.environ.get("KORIS_PREVIOUS_SERVER", server)).resolve(strict=True)
    rollback = None
    with voters("source-", previous):
        leader, identity = observe(1)
        call(probe, stdin="put 10\nget 10\n", port=ports[leader])
        observe(2)
    if "KORIS_PREVIOUS_SERVER" in os.environ:
        check(digest(previous) != digest(server), "previous and candidate binaries are identical")

        def manifest(prefix):
            return {(n, str(f.relative_to(root / (prefix+n)))): digest(f)
                    for n in names for f in sorted((root / (prefix+n)).rglob("*")) if f.is_file()}

        # source- stays offline throughout. Never reopen an upgraded store with v1.
        cold = manifest("source-")
        def verify_cold(prefix):
            check(manifest(prefix) == cold, "cold copy integrity failure")

        def copy_cold(prefix):
            for n in names:
                shutil.copytree(root / ("source-"+n), root / (prefix+n))
            verify_cold(prefix)

        copy_cold("upgrade-")
        with voters("upgrade-") as nodes:
            leader, actual = observe(2)
            check(actual == identity, "upgrade changed cluster identity")
            call(probe, stdin="get 10\n", port=ports[leader])
            failed = nodes.pop(leader)
            failed.kill()
            check(failed.wait(timeout=10) != 0, "leader failure injection failed")
            # Fail the release gate before admitting business writes. A direct
            # cold rollback after a new acknowledgement is unsafe.
            check(manifest("source-") == cold, "upgrade mutated rollback point")
        # Simulate a damaged restore set and reject it before starting any peer.
        copy_cold("damaged-")
        key = next(k for k in cold if k[1].endswith(".redb"))
        (root / ("damaged-"+key[0]) / key[1]).write_bytes(b"invalid")
        try:
            verify_cold("damaged-")
        except RuntimeError as error:
            check(str(error) == "cold copy integrity failure", "unexpected verification failure")
        else:
            raise RuntimeError("corrupt member not detected")
        started = time.monotonic()
        copy_cold("rollback-")
        with voters("rollback-", previous):
            leader, actual = observe(2)
            check(actual == identity, "rollback changed cluster identity")
            call(probe, stdin="get 10\nput 12\nget 12\n", port=ports[leader])
            observe(3)
            rollback = dict(previous_sha256=digest(previous), restored_revision=2,
                            confirmed_revision=3, rollback_ms=round((time.monotonic()-started)*1000))
        check(manifest("source-") == cold, "rollback mutated cold source")

    images = []
    for n, node_id in zip(names, ids):
        image = root / (n + ".redb")
        call(server, "--node-id", str(node_id), "--data-dir", "source-"+n, "backup", "--out", image)
        images.append((image, digest(image)))
    start = time.monotonic()
    for n, node_id, (image, sha) in zip(names, ids, images):
        check(digest(image) == sha, "member backup mismatch")
        call(server, "--node-id", str(node_id), "--data-dir", "recovered-"+n, "restore", image)
    with voters("recovered-"):
        leader, actual = observe(2)
        check(actual == identity, "restored cluster identity changed")
        call(probe, stdin="get 10\nput 11\nget 11\n", port=ports[leader])
        observe(3)
        elapsed = round((time.monotonic()-start)*1000)
    return dict(rollback=rollback, voters=3, restored_revision=2, confirmed_revision=3, recovery_ms=elapsed)


def drill(root, server, ctl, probe, version):
    env = {k: v for k, v in os.environ.items() if not k.startswith("KORIS_")}

    def run(*args, reject=None, stdin=None):
        p = subprocess.run(args, cwd=root, env=env, capture_output=True, text=True,
                           input=stdin, timeout=45)
        if reject is not None:
            check(p.returncode > 0 and reject in p.stderr, f"expected refusal {reject}: {p.stderr}")
        else:
            check(p.returncode == 0, f"{args[0]}: {p.stderr}")
        return p.stdout

    for binary in [server, ctl]:
        check(run(binary, "--version").split() == [binary.name, version], "artifact version mismatch")
    client, peer, metrics = fixture["ports"]()
    env["KORIS_DISPOSABLE_PORT"] = str(client)
    addr = f"127.0.0.1:{client}"
    url = f"http://127.0.0.1:{peer}"
    src, fresh, replay = [root / n for n in ("source", "fresh", "replay")]
    copies = root / "backups"

    def offline(directory, *args, **kw):
        return run(server, "--node-id", "1", "--data-dir", directory, *args, **kw)

    @contextmanager
    def member(directory, binary=server):
        args = [binary, "--node-id", "1", "--data-dir", directory, "--client-addr", addr,
                "--listen-peer-urls", url, "--initial-advertise-peer-urls", url,
                "--initial-cluster", "default=" + url, "--listen-metrics-url", f"127.0.0.1:{metrics}"]
        if directory == src:
            args.extend(["--wal-checkpoint-interval-ms", "600000", "--backup-dir", copies, "--backup-interval-secs", "1"])
        with subprocess.Popen(args, cwd=root, env=env, stdout=subprocess.DEVNULL) as node:
            try:
                fixture["ready"](node, metrics)
                yield node
            finally:
                if node.poll() is None:
                    node.terminate()
                    try:
                        check(node.wait(timeout=30) == 0, "unclean shutdown")
                    except subprocess.TimeoutExpired:
                        node.kill()
                        raise

    def get(i, present=True):
        data = json.loads(run(ctl, "--addr", addr, "get", f"deploy/{i}"))
        rows = data.get("kvs", [])
        check(len(rows) == int(present), f"wrong presence for {i}")
        if present:
            check(base64.b64decode(rows[0]["value"]) == str(i).encode(), "wrong payload")
        return int(data["header"]["revision"])

    with member(src, os.environ.get("KORIS_PREVIOUS_SERVER", server)) as node:
        run(probe, stdin="put 1\nget 1\n")
        cut = get(1)
        until = time.monotonic() + 30
        while not (images := list(copies.glob(f"*-rev{cut}.fbak"))):
            check(time.monotonic() < until, "missing periodic image")
            time.sleep(.1)
        image = root / "checkpoint.fbak"
        image.write_bytes(images[0].read_bytes())
        offline(src, "restore", image, "--force", reject="exclusively")
        run(probe, stdin="put 2\nget 2\n")
        latest = get(2)
        check(latest == cut + 1, "unexpected recovery gap")
        node.kill()
        node.wait()

    # No intervening backup, restart or fsck: those can checkpoint the WAL.
    crash = root / "crash-copy"
    shutil.copytree(src, crash)
    def wal_hashes():
        return {p.name: digest(p) for p in (crash / "wal").glob("*.wal")}
    before = wal_hashes()
    check(before, "missing crash WAL")
    offline(crash, "restore", image, reject="WAL ahead of checkpoint")
    offline(crash, "restore", image, "--force", reject="WAL ahead of checkpoint")
    check(before == wal_hashes() and not (crash / ".koris-restore-pending").exists(),
          "refused rollback modified WAL or blocked startup")
    damaged = root / "torn-copy"
    shutil.copytree(crash, damaged)
    segment = sorted((damaged / "wal").glob("*.wal"))[-1]
    segment.write_bytes(b"\x01")
    offline(damaged, "restore", image, "--force", reject="torn WAL tail")
    check(segment.read_bytes() == b"\x01", "restore repaired a damaged target WAL")
    with member(crash):
        check(get(1) == latest and get(2) == latest, "rejected rollback lost acknowledged data")

    raw = root / "offline.redb"
    offline(src, "backup", "--out", raw)
    sha = digest(raw)
    offline(src, "restore", image, reject="newer")
    bad = root / "truncated.fbak"
    bad.write_bytes(image.read_bytes()[:-1])
    offline(fresh, "restore", bad, reject="checksum")
    check(not (fresh / "fastetcd.redb").exists(), "invalid image was installed")

    def recover(target, source, rev, second):
        started = time.monotonic()
        offline(target, "restore", source)
        offline(target, "fsck")
        with member(target):
            check(get(1) == rev and get(2, second) == rev, "incorrect recovery boundary")
            run(probe, stdin="put 3\nget 3\n")
            check(get(3) == rev + 1, "post-restore revision")
            elapsed = round((time.monotonic() - started) * 1000)
        with member(target):
            check(get(3) == rev + 1 and get(2, second) == rev + 1, "restart mismatch")
        return elapsed

    snapshot_ms = recover(fresh, image, cut, False)
    offline_ms = recover(replay, raw, latest, True)
    check(sha == digest(raw), "offline image was mutated")
    return dict(cluster=cluster_drill(root, server, ctl, probe, env), version=version, periodic_revision=cut, last_ack=latest,
                periodic_gap=latest-cut, offline_gap=0, periodic_ms=snapshot_ms,
                offline_ms=offline_ms, sha256={p.name: digest(p) for p in [server, ctl]})


if __name__ == "__main__":
    build = Path(sys.argv[1]).resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="koris-drill-") as wd:
        print(json.dumps(drill(Path(wd), build / "koris", build / "korisctl",
                               build / "examples/deploy_probe", sys.argv[2])))
