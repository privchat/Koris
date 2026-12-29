"""Build registry-shaped archives in a disposable workspace, without publishing."""
import argparse
import os
from pathlib import Path
import sys
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def replace(path, pattern, value):
    text, count = re.subn(pattern, value, path.read_text(), flags=re.M)
    if not count:
        raise ValueError(f"missing declaration in {path}: {pattern}")
    path.write_text(text)


def rehearse(out, recovery):
    # Cargo packages workspace path dependencies into its temporary local registry.
    shutil.copytree(ROOT / "crates", out / "crates", copy_function=shutil.copy)
    for filename in ("Cargo.toml", "Cargo.lock"):
        shutil.copy(ROOT / filename, out)
    for name, source in (("koris-protocol", ROOT.parent / "koris-protocol"),
                         ("koris-client", ROOT.parent / "koris-client"),
                         ("msgtrans", ROOT.parent / "msgtrans/crates/msgtrans")):
        shutil.copytree(source, out / name, copy_function=shutil.copy, ignore=shutil.ignore_patterns(".git", "target"))
    # Preserve msgtrans's own workspace metadata, not the server's version/license.
    source = (ROOT.parent / "msgtrans/Cargo.toml").read_text()
    manifest = out / "msgtrans/Cargo.toml"
    for key in ("version", "authors", "license", "repository"):
        declaration = re.search(rf"^{key} = .+$", source, re.M).group()
        replace(manifest, rf"^{key}\.workspace = true$", declaration)
    replace(out / "Cargo.toml", r'^members = \[',
            'members = [\n    "koris-client", "koris-protocol", "msgtrans",')
    for file, prefix in (("Cargo.toml", ""), ("koris-client/Cargo.toml", "../"),
                         ("crates/server/Cargo.toml", "../../")):
        path = out / file
        for name in ("koris-client", "koris-protocol", "msgtrans"):
            if not re.search(rf"^{name} = .*git = ", path.read_text(), re.M):
                continue
            replace(path, rf'^({name} = \{{ .*?)git = "[^"]+", rev = "[a-f0-9]{{40}}"',
                    rf'\g<1>path = "{prefix}{name}"')
    version = re.search(r'^version = "([^"]+)"', (out / "Cargo.toml").read_text(), re.M).group(1)
    for module in ("koris-client", "koris-protocol"):
        if f'version = "{version}"' not in (out / module / "Cargo.toml").read_text().splitlines():
            raise ValueError(f"{module} must match Koris {version}")
    target = ROOT / "target/rehearsal"
    # Cargo caches unpacked local-registry sources by package name and version.
    # Keep same-version rehearsals independent, sharing only the upstream cache.
    home = out / ".cargo-rehearsal"
    registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
    (home / "registry/src").mkdir(parents=True)
    for sub in ("cache", "index"):
        if (registry / sub).exists():
            (home / "registry" / sub).symlink_to((registry / sub).resolve(), target_is_directory=True)
    for source in (registry / "src").glob("index.crates.io-*"):
        (home / "registry/src" / source.name).symlink_to(source.resolve(), target_is_directory=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(target), CARGO_HOME=str(home))
    subprocess.run(["cargo", "package", "--workspace", "--allow-dirty"], cwd=out, env=env, check=True)
    for name in ("koris-raft", "koris"):
        manifest = target / f"package/{name}-{version}/Cargo.toml"
        text = manifest.read_text()
        if '[dependencies.openraft]\nversion = "=0.10.2"' not in text or re.search(r"^(git|path) = ", text[text.index("[dependencies."):], re.M):
            raise ValueError(f"unexpected registry dependencies in {manifest}")
    if recovery:
        subprocess.run(["cargo", "build", "--locked", "--release", "-p", "koris", "--bin",
                        "koris", "--bin", "korisctl", "--example", "deploy_probe"], cwd=out, env=env, check=True)
        subprocess.run([sys.executable, "-B", str(ROOT / "tools/release-recovery.py"),
                        str(target / "release"), version], cwd=ROOT, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--recovery", action="store_true", help="run Release recovery with candidate dependencies")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="koris-package-") as directory:
        rehearse(Path(directory), args.recovery)
