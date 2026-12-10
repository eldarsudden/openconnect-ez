#!/usr/bin/env python3
"""Build a Rust session worker linked to the already built, pinned library."""
import argparse
import json
import os
import platform
import subprocess

from build_engine import ROOT, LOCK


def build(windows=False, offline=False):
    versions = json.loads(LOCK.read_text())
    machine = platform.machine()
    if windows:
        engine = "windows-x86_64"
    elif platform.system() == "Darwin":
        engine = machine
    else:
        engine = f"linux-{machine}"
    native = ROOT / "target" / "engine" / engine
    env = dict(os.environ, OC_EZ_NATIVE_DIR=str(native))
    if platform.system() == "Darwin":
        env.setdefault("MACOSX_DEPLOYMENT_TARGET", "12.0")
    for component in ("openconnect", "openssl"):
        source = native / "src" / f"{component}-{versions[component]['version']}"
        env[f"OC_EZ_{component.upper()}_DIR"] = str(source)
    command = ["cargo", "build", "--release", "--locked", "--features", "library-worker"]
    if windows:
        command += ["--target", "x86_64-pc-windows-gnu"]
    if offline:
        command.append("--offline")
    subprocess.run(command, cwd=ROOT, env=env, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows", action="store_true")
    parser.add_argument("--offline", action="store_true")
    options = parser.parse_args()
    build(windows=options.windows, offline=options.offline)
