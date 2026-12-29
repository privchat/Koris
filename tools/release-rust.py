"""Prepare Koris Rust releases. No uploads unless --publish-at FULL_SHA is given."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = {
    "msgtrans": (ROOT.parent / "msgtrans", "2.1.0"),
    "koris-protocol": (ROOT.parent / "koris-protocol", "0.1.0"),
    "koris-domain": (ROOT, "0.1.0"),
    "koris-client": (ROOT.parent / "koris-client", "0.1.0"),
    "koris-storage": (ROOT, "0.1.0"),
    "koris-raft": (ROOT, "0.1.0"),
    "koris-migrate": (ROOT, "0.1.0"),
    "koris": (ROOT, "0.1.0"),
}


def require(ok, message):
    if not ok:
        raise SystemExit(message)


def metadata(path):
    return json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version=1", "--no-deps", "--locked"], cwd=path))


def check_index(name, version):
    with urllib.request.urlopen(f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}", timeout=20) as r:
        records = [json.loads(line) for line in r]
    require(any(v["vers"] == version and not v["yanked"] for v in records),
            f"missing prerequisite {name} {version}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--registry", choices=PACKAGES, help="one crate, dry-run by default")
    parser.add_argument("--publish-at", metavar="FULL_SHA", help="publish only the selected clean commit")
    options = parser.parse_args()
    if not options.registry:
        require(not options.publish_at, "select one package with --registry")
        require(os.getenv("KORIS_PREVIOUS_SERVER"), "set KORIS_PREVIOUS_SERVER to the KRP v1 executable")
        subprocess.run([sys.executable, str(ROOT / "tools/package-rehearsal.py"), "--recovery"], check=True)
        return
    name = options.registry
    path, version = PACKAGES[name]
    git = lambda *args: subprocess.check_output(["git", *args], cwd=path, text=True).strip()
    sha = git("rev-parse", "HEAD")
    def clean():
        require(not git("status", "--porcelain") and git("rev-parse", "HEAD") == sha,
                f"{path} must remain clean at {sha}")

    clean()
    if options.publish_at:
        require(options.publish_at == sha, "release commit mismatch")
    package = next(p for p in metadata(path)["packages"] if p["name"] == name)
    require(package["version"] == version, "unexpected release version")
    for dep in package["dependencies"]:
        if dep["kind"] == "dev" or dep["name"] not in PACKAGES:
            continue
        expected = PACKAGES[dep["name"]][1]
        require(dep["req"] == "=" + expected, "dependency version mismatch: " + dep["name"])
        if (dep["source"] or "").startswith("git+"):
            sibling = PACKAGES[dep["name"]][0]
            ref = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=sibling, text=True).strip()
            require(dep["source"].endswith("?rev=" + ref), f"refresh {dep['name']} pin before release")
            require(not subprocess.check_output(["git", "status", "--porcelain"], cwd=sibling),
                    f"dirty prerequisite {sibling}")
        check_index(dep["name"], expected)
    cmd = ["cargo", "publish", "--locked", "--registry", "crates-io", "-p", name]
    # A dry run can leave a pre-existing target/package/*.crate untouched.
    # Only hash archives produced by this invocation, regardless of Cargo layout.
    with tempfile.TemporaryDirectory(prefix="koris-dry-run-") as target:
        subprocess.run(cmd + ["--dry-run", "--target-dir", target], cwd=path, check=True)
        filename = f"{name}-{version}.crate"
        hashes = {hashlib.sha256(file.read_bytes()).hexdigest()
                  for file in (Path(target) / "package").rglob(filename) if file.is_file()}
        require(len(hashes) == 1, f"missing or conflicting dry-run archives for {filename}")
        clean()
        print(sha, filename, hashes.pop(), flush=True)
    if options.publish_at:
        clean()
        subprocess.run(cmd, cwd=path, check=True)
        check_index(name, version)


if __name__ == "__main__":
    main()
