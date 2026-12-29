"""Build registry-shaped archives in a disposable workspace, without publishing."""
import argparse
import hashlib
import json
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


def prepare(out):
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
    return version


def rehearse(out, recovery):
    version = prepare(out)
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
    verify_archives(out, target, version, env, recovery)


def verify_archives(out, target, version, env, recovery):
    packages = {name: version for name in ("koris-protocol", "koris-client", "koris-domain",
                                           "koris-storage", "koris-raft", "koris-migrate", "koris")}
    packages["msgtrans"] = "2.1.0"
    sums = []
    patches = ["[patch.crates-io]"]
    for name, ver in packages.items():
        directory = target / "package" / f"{name}-{ver}"
        archive = directory.with_name(directory.name + ".crate")
        text = (directory / "Cargo.toml").read_text()
        if re.search(r"^git = ", text, re.M):
            raise ValueError(f"git dependency in {name}")
        for section in text.split("\n["):
            if "dependencies." not in section.splitlines()[0]:
                continue
            dep = section.splitlines()[0].split("dependencies.")[-1].rstrip("]")
            expected = {**packages, "openraft": "0.10.2"}.get(dep)
            if "\npath = " in section or (expected and f'version = "={expected}"' not in section):
                raise ValueError(f"non-registry or unpinned dependency {name} -> {dep}")
        sums.append(hashlib.sha256(archive.read_bytes()).hexdigest() + "  " + archive.name)
        if name not in ("koris", "koris-migrate"):
            patches.append(f"{name} = {{ path = {json.dumps(str(directory))} }}")
    (target / "package/SHA256SUMS").write_text("\n".join(sums) + "\n")
    if recovery:
        # Resolve only from Cargo-verified unpacked archives and upstream registry cache.
        consumer = out / "consumer"
        consumer.mkdir()
        config = consumer / "patches.toml"
        config.write_text("\n".join(patches))
        crate = consumer / "koris"
        shutil.copytree(target / "package" / f"koris-{version}", crate)
        with (crate / "Cargo.toml").open("a") as manifest:
            manifest.write("\n[workspace]\n")
        subprocess.run(["cargo", "build", "--offline", "--release", "--config", str(config),
                        "--manifest-path", str(crate / "Cargo.toml"), "--bin",
                        "koris", "--bin", "korisctl", "--example", "deploy_probe"],
                       cwd=consumer, env=env, check=True)
        subprocess.run([sys.executable, "-B", str(ROOT / "tools/release-recovery.py"),
                        str(target / "release"), version], cwd=ROOT, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--recovery", action="store_true", help="run Release recovery with candidate dependencies")
    parser.add_argument("--msrv", action="store_true", help="test local candidates on Rust 1.88.0 only")
    args = parser.parse_args()
    if args.msrv and args.recovery:
        parser.error("run --msrv and --recovery separately")
    with tempfile.TemporaryDirectory(prefix="koris-package-") as directory:
        if args.msrv:
            prepare(Path(directory))
            env = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target/p0-msrv"))
            cargo = ["cargo", "+1.88.0"]
            for step in (["test", "--workspace", "--exclude", "msgtrans", "--no-fail-fast"],
                         ["check", "--locked", "--workspace", "--all-targets", "--exclude", "msgtrans"]):
                subprocess.run(cargo + step, cwd=directory, env=env, check=True)
        else:
            rehearse(Path(directory), args.recovery)
