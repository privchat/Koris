"""Repeated SIGKILL -> offline backup -> fresh restore on disposable local stores."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import signal


def cycle(index):
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        log = root / "server.log"
        env = {k: v for k, v in os.environ.items() if not k.startswith("KORIS_")}
        env.update(RUST_BACKTRACE="1", TOKIO_WORKER_THREADS="2")
        count = (1, 2, 31, 100, 127)[index % 5]
        with log.open("wb") as output:
            def run(*args, data=None):
                return subprocess.run(args, cwd=root, input=data, text=True, stdout=subprocess.PIPE,
                                      stderr=output, check=True, env=env, timeout=45).stdout

            def launch(store, op):
                client, peer, metrics = fixture["ports"]()
                env["KORIS_DISPOSABLE_PORT"] = str(client)
                url = f"http://127.0.0.1:{peer}"
                args = [server, "--data-dir", store, "--client-addr", f"127.0.0.1:{client}",
                        "--listen-peer-urls", url, "--initial-advertise-peer-urls", url,
                        "--initial-cluster", "default=" + url, "--listen-metrics-url",
                        f"127.0.0.1:{metrics}", "--wal-checkpoint-interval-ms", "600000"]
                child_env = env.copy()
                if store == "dst" and options.delay_lib:
                    child_env.update(LD_PRELOAD=str(options.delay_lib.resolve(strict=True)),
                                     KORIS_TEST_WAL_ONLY="1", KORIS_TEST_SYNC_GATE=str(root / "image"),
                                     KORIS_TEST_SYNC_MS=str((0, 10, 100, 300)[index % 4]))
                with subprocess.Popen(args, cwd=root, env=child_env, stdout=output, stderr=output) as child:
                    try:
                        fixture["ready"](child, metrics)
                        commands = [f"{op} {i}" for i in range(count)]
                        result = run(probe, data="\n".join(commands) + "\n")
                        if result.splitlines() != ["ready"] + ["ok " + c for c in commands]:
                            raise RuntimeError("incomplete acknowledgements")
                    finally:
                        child.kill()
                        status = child.wait()
                    if status != -signal.SIGKILL:
                        raise RuntimeError(f"{store} exited before injection: {status}")

            try:
                launch("src", "put")
                run(server, "--data-dir", "src", "backup", "--out", root / "image")
                run(server, "--data-dir", "dst", "restore", root / "image")
                launch("dst", "get")
                if "panicked at" in log.read_text(errors="replace"):
                    raise RuntimeError("background thread panicked")
            except Exception:
                lines = log.read_text(errors="replace").splitlines()
                print("\n".join(lines[-8:]), flush=True)
                for i, line in enumerate(lines):
                    if "panicked at" in line:
                        print("\n".join(lines[i:i+40]), flush=True)
                        break
                raise
        print(f"PASS cycle={index} acknowledged={count}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bin", type=Path)
    parser.add_argument("--rounds", type=int, default=20)
    parser.add_argument("--parallel", type=int, default=2)
    parser.add_argument("--delay-lib", type=Path, help="Linux test-only peer-sync-delay.so")
    options = parser.parse_args()
    if options.rounds < 1 or options.parallel < 1:
        parser.error("positive rounds and parallelism required")
    server = options.bin.resolve() / "koris"
    probe = options.bin.resolve() / "examples/deploy_probe"
    fixture = runpy.run_path(str(Path(__file__).with_name("put-cost.py")))
    with ThreadPoolExecutor(options.parallel) as pool:
        list(pool.map(cycle, range(options.rounds)))
