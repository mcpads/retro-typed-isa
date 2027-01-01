"""Choose a small development check from Cargo's declared packages and targets."""

import json
import os
import subprocess
import sys
from pathlib import Path

# Keep every CPU's common assembly and API tests small. Full verification
# runs all targets even when the change is outside these packages.
SMOKE = {
    "typed-isa-core": {"byte_selection", "control"},
    "program-analysis": {"values", "verified_callees", "call_regions"},
    "checked-replacement": {"inline"},
    "checked-trampoline": {"policy"},
    "expected-write": {"fixed_image"},
}
CPU = {"assembly_inventory", "assembler_behavior", "public_api"}


def check(*args):
    print("+", *args, flush=True)
    subprocess.run(args, check=True)


def main(base):
    if base == "0" * 40:  # First push of a branch
        base = "origin/main"
    revision = subprocess.check_output(
        ["git", "rev-parse", "--verify", "--end-of-options", base + "^{commit}"],
        text=True,
    ).strip()
    diff = subprocess.check_output(
        ["git", "diff", "--no-renames", "--name-only", "-z", revision, "HEAD"]
    )
    changed = {Path(os.fsdecode(p)) for p in diff.split(b"\0") if p}
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"]
        )
    )
    root = Path(metadata["workspace_root"])
    shared = any(
        p in {Path("Cargo.toml"), Path("Cargo.lock")}
        or Path("crates/typed-isa-core") in p.parents
        for p in changed
    )
    packages = []
    tests = set()
    for package in metadata["packages"]:
        directory = Path(package["manifest_path"]).parent.relative_to(root)
        name = package["name"]
        if not (
            shared
            or name == "typed-isa-core"
            or any(directory in p.parents for p in changed)
        ):
            continue
        packages.extend(["-p", name])
        for target in package["targets"]:
            if "test" in target["kind"] and (
                target["name"] in SMOKE.get(name, CPU)
                or Path(target["src_path"]).relative_to(root) in changed
            ):
                tests.add(target["name"])

    flags = ["--locked", "--all-features", *packages]
    check("cargo", "clippy", *flags, "--all-targets", "--", "-D", "warnings")
    targets = [arg for name in sorted(tests) for arg in ("--test", name)]
    check("cargo", "test", *flags, "--lib", *targets)
    if any(
        p.parts[0] == "verification" and p.suffix in {".rs", ".toml", ".lock"}
        for p in changed
    ):
        check(
            "cargo",
            "clippy",
            "--locked",
            "--manifest-path",
            "verification/Cargo.toml",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        )


if __name__ == "__main__":
    main(sys.argv[1])
