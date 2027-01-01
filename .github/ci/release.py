"""Compare a candidate with the published API or verify a release tag."""

import argparse
import io
import json
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
from pathlib import Path


def git(*args):
    return subprocess.check_output(["git", *args], text=True).strip()


def workspace(root):
    manifest = root / "Cargo.toml"
    version = tomllib.loads(manifest.read_text())["workspace"]["package"]["version"]
    metadata = json.loads(
        subprocess.check_output(
            [
                "cargo",
                "metadata",
                "--no-deps",
                "--format-version",
                "1",
                "--locked",
                "--manifest-path",
                manifest,
            ]
        )
    )
    for package in metadata["packages"]:
        if package["version"] != version:
            raise SystemExit(f"{package['name']} must use workspace version {version}")
    return version, {p["name"] for p in metadata["packages"]}


def snapshot(tag, directory):
    if not re.fullmatch(r"v(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", tag):
        raise SystemExit(f"Expected vMAJOR.MINOR.PATCH, got {tag!r}")
    ref = f"refs/tags/{tag}"
    if git("cat-file", "-t", ref) != "tag":
        raise SystemExit(f"{tag} must be annotated")
    commit = git("rev-parse", ref + "^{commit}")
    ancestry = subprocess.run(
        ["git", "merge-base", "--is-ancestor", commit, "origin/main"], check=False
    )
    if ancestry.returncode == 1:
        raise SystemExit(f"{tag} points outside origin/main")
    ancestry.check_returncode()
    data = subprocess.check_output(["git", "archive", "--format=tar", commit])
    with tarfile.open(fileobj=io.BytesIO(data)) as source:
        source.extractall(directory, filter="data")
    version, packages = workspace(directory)
    if tag != "v" + version:
        raise SystemExit(f"{tag} does not match workspace version {version}")
    print(f"Verified {tag} at {commit} with {len(packages)} packages", flush=True)
    return commit, packages


def compare(baseline):
    tag = git("describe", "--abbrev=0", "--match", "v[0-9]*", "origin/main")
    _, published = snapshot(tag, baseline)
    version, current = workspace(Path.cwd())
    old = tuple(map(int, tag[1:].split(".")))
    new = tuple(map(int, version.split(".")))
    if new < old:
        raise SystemExit(f"Version {version} precedes {tag}")
    if new[0] == old[0] and published - current:
        raise SystemExit(f"Missing published crates: {sorted(published - current)}")

    # All members disable registry publication. Select them explicitly.
    common = sorted(published & current)
    if not common:
        raise SystemExit("No common packages to compare")
    check = ["cargo", "semver-checks", "--baseline-root", baseline]
    packages = [arg for name in common for arg in ("-p", name)]
    subprocess.run([*check, "--all-features", *packages], check=True)
    if "program-analysis" in common:
        subprocess.run(
            [*check, "--default-features", "-p", "program-analysis"], check=True
        )


def consumer(source, demo, url, tag, commit):
    # Compile an example from the tagged tree as a separate Cargo project.
    demo.mkdir()
    (demo / "src").mkdir()
    shutil.copy(
        source / "crates/program-analysis/examples/checked_region_inputs.rs",
        demo / "src/main.rs",
    )
    shutil.copy(source / "Cargo.lock", demo)
    pin = f"git = {json.dumps(url)}, tag = {json.dumps(tag)}"
    (demo / "Cargo.toml").write_text(f"""[workspace]
[package]
name = "checked-usage"
edition = "2024"
publish = false
[dependencies]
sh2 = {{ {pin} }}
program-analysis = {{ {pin}, default-features = false, features = ["sh2-core"] }}
""")
    subprocess.run(["cargo", "run"], cwd=demo, check=True)
    subprocess.run(["cargo", "run", "--frozen"], cwd=demo, check=True)
    packages = tomllib.loads((demo / "Cargo.lock").read_text())["package"]
    resolved = sorted(
        (p["name"], p["version"], p["source"])
        for p in packages
        if p.get("source", "").startswith("git+")
    )
    expected = [
        (name, tag[1:], f"git+{url}?tag={tag}#{commit}")
        for name in ["program-analysis", "sh2", "typed-isa-core"]
    ]
    if resolved != expected:
        raise SystemExit(f"Unexpected Git dependencies: {resolved}")
    print(f"External SH-2 consumer resolved {tag} to {commit}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("compare")
    verify = commands.add_parser("verify-tag")
    verify.add_argument("tag")
    verify.add_argument("--git-url", help="Also build against this Git remote")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        source = Path(temp) / "source"
        if args.command == "compare":
            compare(source)
        else:
            commit, _ = snapshot(args.tag, source)
            if args.git_url:
                consumer(
                    source, Path(temp) / "consumer", args.git_url, args.tag, commit
                )


if __name__ == "__main__":
    main()
