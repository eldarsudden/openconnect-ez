#!/usr/bin/env python3
"""Verify that a relocated bundle has no dependencies on the build machine."""

import json
import os
import plistlib
from pathlib import Path
import shutil
import ssl
import subprocess
import sys
import tempfile
import zipfile

from build_engine import sha256


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def verify(app):
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    gui_version = subprocess.check_output([str(contents / "MacOS/openconnect-ez"), "--version"], text=True).strip()
    require(gui_version == "OpenConnect EZ " + info["CFBundleShortVersionString"], "GUI and bundle versions differ")
    require(info["CFBundleVersion"].isdigit(), "The bundle build number must be numeric")
    for name in ["LICENSE-MIT", "LICENSE-APACHE", "PATCHES.md"]:
        require((contents / "Resources/eframe" / name).is_file(), "Missing eframe notice: " + name)
    require(not (contents / "Helpers/openconnect").exists(), "Unexpected OpenConnect CLI in bundle")
    worker = contents / "Helpers/openconnect-ez-library-worker"
    resources = contents / "Resources/OpenConnect"
    manifest = json.loads((resources / "manifest.json").read_text())
    sources = resources / "sources"
    worker_sources = sources / "OpenConnect-EZ-source.zip"
    checksum = worker_sources.with_suffix(".zip.sha256").read_text().split()[0]
    require(sha256(worker_sources) == checksum, "Worker source archive checksum mismatch")
    with zipfile.ZipFile(worker_sources) as archive:
        for path in ["src/library_worker/bridge.c", "src/library_worker/main.rs", "scripts/build_library_worker.py"]:
            require("openconnect-ez/" + path in archive.namelist(), "Missing worker source: " + path)
    lock = json.loads((sources / "engine.lock.json").read_text())
    require(manifest["openconnect"] == lock["openconnect"]["version"], "Release version mismatch")
    require(sha256(worker) == manifest["worker_sha256"], "Bundled worker checksum mismatch")
    for item in lock.values():
        if isinstance(item, dict):
            require(sha256(sources / item["file"]) == item["sha256"], f"Source checksum mismatch: {item['file']}")
    require(sha256(resources / "vpnc-script") == lock["vpnc_script"]["sha256"], "Script checksum mismatch")
    require(sha256(resources / "ca-bundle.pem") == lock["ca_bundle"]["sha256"], "CA checksum mismatch")
    require(os.access(resources / "vpnc-script", os.X_OK), "vpnc-script is not executable")
    require(os.access(resources / "vpnc-status.sh", os.X_OK), "The VPN state wrapper is not executable")
    require(sha256(resources / "vpnc-status.sh") == sha256(sources / "vpnc-status.sh"), "VPN state wrapper checksum mismatch")
    subprocess.run(["/bin/sh", "-n", resources / "vpnc-script"], check=True)
    subprocess.run(["/bin/sh", "-n", resources / "vpnc-status.sh"], check=True)
    certificates = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    certificates.load_verify_locations(cafile=str(resources / "ca-bundle.pem"))
    require(certificates.cert_store_stats()["x509_ca"] > 50, "CA bundle is incomplete")
    subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app], check=True)
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LC_ALL": "C"}
    worker_version = subprocess.check_output([worker, "--version"], env=env, text=True).strip()
    require(worker_version == "libopenconnect v" + manifest["openconnect"], "Library version mismatch")
    gui = contents / "MacOS/openconnect-ez"
    lookup = subprocess.check_output([gui, "--check-engine"], env=env, text=True)
    require(f"Bundled OpenConnect {manifest['openconnect']}" in lookup, "GUI failed to locate its bundled engine")
    require(str(worker) in lookup, "GUI selected an engine outside its own bundle")
    transport = subprocess.check_output([gui, "--check-helper"], env=env, text=True)
    require("Platform helper self-check passed without elevation" in transport, "Helper IPC check failed")
    denied = subprocess.run([gui, "--privileged-helper"], env=env, capture_output=True)
    require(denied.returncode != 0, "Helper accepted an unauthorized invocation")
    # GUI must also use only system libraries; the helper's TLS is static.
    for executable in [gui, worker]:
        deps = subprocess.check_output(["/usr/bin/otool", "-L", executable], text=True)
        for line in deps.splitlines()[1:]:
            require(line.strip().startswith(("/usr/lib/", "/System/Library/")), f"Non-system dependency: {line}")
    gui_archs = subprocess.check_output(["/usr/bin/lipo", "-archs", contents / "MacOS/openconnect-ez"], text=True).split()
    worker_archs = subprocess.check_output(["/usr/bin/lipo", "-archs", worker], text=True).split()
    require(all(manifest["architecture"] in archs for archs in [gui_archs, worker_archs]),
            "GUI and engine architectures differ")


def main():
    app = Path(sys.argv[1]).resolve()
    verify(app)
    with tempfile.TemporaryDirectory(prefix="oc-ez-relocation-") as temp:
        relocated = Path(temp) / "Alice's VPN App.app"
        shutil.copytree(app, relocated, symlinks=True)
        # Change cwd too: success must not depend on the repository or Homebrew.
        os.chdir("/")
        verify(relocated)
        helper = relocated / "Contents/Helpers/openconnect-ez-library-worker"
        backup = helper.with_suffix(".disabled")
        helper.rename(backup)
        try:
            result = subprocess.run([relocated / "Contents/MacOS/openconnect-ez", "--check-engine"],
                                    env={"PATH": "/usr/bin:/bin:/usr/sbin:/sbin"}, capture_output=True)
            require(result.returncode != 0, "GUI accepted an incomplete bundle or fell back to an external engine")
        finally:
            backup.rename(helper)
    print("Bundle verified: signatures, checksums, CA store, system-only linkage and relocation")


if __name__ == "__main__":
    main()
