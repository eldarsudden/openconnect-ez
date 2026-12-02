#!/usr/bin/env python3
"""Build the pinned, unmodified VPN engine without installing system packages.

Only Apple's SDK libraries are dynamically linked. OpenSSL is linked statically.
All downloads are SHA-256 checked, including on cache hits. Build logs and cached
sources live under target/engine; nothing is installed outside the project.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import urllib.request

ROOT = Path(__file__).resolve().parent.parent
LOCK = ROOT / "packaging/engine.lock.json"
CACHE = ROOT / "target/engine/downloads"
DEPLOYMENT_TARGET = "12.0"


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def fetch(item, offline=False):
    CACHE.mkdir(parents=True, exist_ok=True)
    dest = CACHE / item["file"]
    if dest.exists():
        if sha256(dest) != item["sha256"]:
            raise RuntimeError(f"Checksum mismatch in cache: {dest}; remove it and retry")
        return dest
    if offline:
        raise RuntimeError(f"Offline cache miss: {dest.name}")
    errors = []
    temp = dest.with_suffix(dest.suffix + ".download")
    for url in item["urls"]:
        print(f"Downloading {dest.name}", flush=True)
        try:
            request = urllib.request.Request(url, headers={"User-Agent": "OpenConnect-EZ-build/0.1"})
            with urllib.request.urlopen(request, timeout=30) as response, temp.open("wb") as out:
                shutil.copyfileobj(response, out)
            if sha256(temp) != item["sha256"]:
                raise RuntimeError(f"SHA-256 mismatch: {url}")
            temp.replace(dest)
            return dest
        except Exception as error:
            errors.append(str(error))
            temp.unlink(missing_ok=True)
    raise RuntimeError(f"Cannot download {dest.name}: {'; '.join(errors)}")


def run(args, cwd, env, log):
    print(f"Building: {args[0]} {' '.join(map(str, args[1:3]))} (log: {log.name})", flush=True)
    with log.open("ab") as output:
        output.write(("\n$ " + repr([str(arg) for arg in args]) + "\n").encode())
        try:
            subprocess.run(args, cwd=cwd, env=env, stdout=output, stderr=subprocess.STDOUT, check=True)
        except subprocess.CalledProcessError:
            print(log.read_text(errors="replace")[-4000:], file=sys.stderr)
            raise


def unpack(archive, dest):
    dest.mkdir(parents=True, exist_ok=True)
    with tarfile.open(archive) as source:
        # Archives are pinned upstream releases. Still reject paths escaping the build directory.
        for member in source.getmembers():
            path = (dest / member.name).resolve()
            if dest.resolve() not in path.parents:
                raise RuntimeError(f"Unsafe archive member: {member.name}")
            if member.issym() or member.islnk():
                base = path.parent if member.issym() else dest
                target = (base / member.linkname).resolve()
                if dest.resolve() not in target.parents:
                    raise RuntimeError(f"Unsafe archive link: {member.name}")
        source.extractall(dest)


def check_runtime(binary, version):
    # No DYLD or Homebrew environment: this must run on a clean machine.
    env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LC_ALL": "C"}
    output = subprocess.check_output([binary, "--version"], env=env, text=True, stderr=subprocess.STDOUT)
    if f"v{version}" not in output:
        raise RuntimeError(f"Unexpected OpenConnect version: {output}")
    linked = subprocess.check_output(["/usr/bin/otool", "-L", binary], text=True)
    for line in linked.splitlines()[1:]:
        dep = line.strip().split(" (", 1)[0]
        if not dep.startswith(("/usr/lib/", "/System/Library/")):
            raise RuntimeError(f"Non-system runtime dependency: {dep}")
    print(output.strip(), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true", help="Use only SHA-256 checked cached downloads")
    args = parser.parse_args()
    if sys.platform != "darwin":
        raise RuntimeError("The engine must be built on macOS with Xcode Command Line Tools")
    arch = platform.machine()
    if arch not in ("arm64", "x86_64"):
        raise RuntimeError(f"Unsupported architecture: {arch}")
    lock = json.loads(LOCK.read_text())
    artifacts = {name: fetch(item, args.offline) for name, item in lock.items() if isinstance(item, dict)}
    build = ROOT / "target/engine" / arch
    runtime = build / "runtime"
    fingerprint = hashlib.sha256(LOCK.read_bytes() + Path(__file__).read_bytes() + arch.encode()).hexdigest()
    stamp = build / "build.sha256"
    binary = runtime / "bin/openconnect"
    if binary.exists() and stamp.exists() and stamp.read_text() == fingerprint:
        shutil.copy2(ROOT / "packaging/vpnc-status.sh", runtime / "share/vpnc-status.sh")
        (runtime / "share/vpnc-status.sh").chmod(0o755)
        shutil.copy2(ROOT / "packaging/vpnc-status.sh", runtime / "share/sources/vpnc-status.sh")
        check_runtime(binary, lock["openconnect"]["version"])
        print(f"Engine up to date: {runtime}")
        return
    build.mkdir(parents=True, exist_ok=True)
    sources = build / "src"
    for name in ("openssl", "openconnect", "pkgconf"):
        tree = sources / f"{name}-{lock[name]['version']}"
        if not tree.exists():
            unpack(artifacts[name], sources)
    ssl = sources / f"openssl-{lock['openssl']['version']}"
    oc = sources / f"openconnect-{lock['openconnect']['version']}"
    sdk = subprocess.check_output(["/usr/bin/xcrun", "--show-sdk-path"], text=True).strip()
    env = dict(os.environ)
    env.update({
        "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
        "MACOSX_DEPLOYMENT_TARGET": DEPLOYMENT_TARGET,
        "SDKROOT": sdk,
        "CC": "/usr/bin/clang",
        "CFLAGS": f"-O2 -mmacosx-version-min={DEPLOYMENT_TARGET}",
        "LIBXML2_CFLAGS": f"-I{sdk}/usr/include/libxml2",
        "LIBXML2_LIBS": "-lxml2",
        "ZLIB_CFLAGS": " ",
        "ZLIB_LIBS": "-lz",
        # New SDKs expose strchrnul, but the app also targets macOS 12.
        "ac_cv_func_strchrnul": "no",
        "OPENSSL_CFLAGS": f"-I{ssl}/include",
        "OPENSSL_LIBS": f"-L{ssl} -lssl -lcrypto",
    })
    jobs = str(min(os.cpu_count() or 2, 8))
    log = build / "build.log"
    log.write_text("")
    tools = build / "tools"
    pkgconf = sources / f"pkgconf-{lock['pkgconf']['version']}"
    run([str(pkgconf / "configure"), f"--prefix={tools}", "--disable-shared", "--enable-static"], pkgconf, env, log)
    run(["/usr/bin/make", f"-j{jobs}", "install"], pkgconf, env, log)
    env["PKG_CONFIG"] = str(tools / "bin/pkgconf")
    env["PKG_CONFIG_LIBDIR"] = str(build / "empty-pkgconfig")
    ssl_target = "darwin64-arm64-cc" if arch == "arm64" else "darwin64-x86_64-cc"
    ssl_options = ["/usr/bin/perl", "Configure", ssl_target, "no-shared", "no-module", "no-tests", f"-mmacosx-version-min={DEPLOYMENT_TARGET}"]
    ssl_fingerprint = hashlib.sha256((repr(ssl_options) + lock["openssl"]["sha256"] + sdk).encode()).hexdigest()
    ssl_stamp = build / "openssl.sha256"
    if not (ssl / "libssl.a").exists() or not ssl_stamp.exists() or ssl_stamp.read_text() != ssl_fingerprint:
        run(ssl_options, ssl, env, log)
        run(["/usr/bin/make", f"-j{jobs}", "build_libs"], ssl, env, log)
        ssl_stamp.write_text(ssl_fingerprint)
    flags = [
        "--without-gnutls", "--disable-shared", "--enable-static",
        "--disable-nls", "--without-lz4", "--with-builtin-json", "--without-libproxy",
        "--without-stoken", "--without-libpcsclite", "--without-libpskc", "--without-gssapi",
        "--with-vpnc-script=/usr/bin/false", "--prefix=/usr/local",
    ]
    if (oc / "Makefile").exists():
        run(["/usr/bin/make", "clean"], oc, env, log)
    run([str(oc / "configure"), *flags], oc, env, log)
    run(["/usr/bin/make", f"-j{jobs}", "openconnect"], oc, env, log)
    if runtime.exists():
        shutil.rmtree(runtime)
    (runtime / "bin").mkdir(parents=True)
    share = runtime / "share"
    (share / "licenses").mkdir(parents=True)
    shutil.copy2(ROOT / "packaging/vpnc-status.sh", share / "vpnc-status.sh")
    (share / "vpnc-status.sh").chmod(0o755)
    shutil.copy2(oc / "openconnect", binary)
    binary.chmod(0o755)
    for key, name in [("vpnc_script", "vpnc-script"), ("ca_bundle", "ca-bundle.pem")]:
        shutil.copy2(artifacts[key], share / name)
    (share / "vpnc-script").chmod(0o755)
    shutil.copy2(oc / "COPYING.LGPL", share / "licenses/OpenConnect-LGPL-2.1.txt")
    shutil.copy2(ssl / "LICENSE.txt", share / "licenses/OpenSSL-Apache-2.0.txt")
    shutil.copy2(artifacts["vpnc_license"], share / "licenses/vpnc-script-GPL-2.0.txt")
    shutil.copy2(artifacts["ca_license"], share / "licenses/Mozilla-MPL-2.0.txt")
    # Ship corresponding source and the actual build recipe inside the app.
    corresponding = share / "sources"
    corresponding.mkdir()
    for path in artifacts.values():
        shutil.copy2(path, corresponding / path.name)
    shutil.copy2(LOCK, corresponding / LOCK.name)
    shutil.copy2(Path(__file__), corresponding / "build_engine.py")
    shutil.copy2(ROOT / "packaging/vpnc-status.sh", corresponding / "vpnc-status.sh")
    (corresponding / "BUILD.txt").write_text(
        "Unmodified upstream sources and build recipe for the bundled VPN engine.\n"
        "Place engine.lock.json in packaging/, build_engine.py in scripts/, and the\n"
        "downloaded files in target/engine/downloads/ of an otherwise empty directory.\n"
        "Place vpnc-status.sh in packaging/ next to engine.lock.json.\n"
        "Run python3 scripts/build_engine.py --offline on macOS with Xcode CLI tools.\n"
        "Apple SDK libraries are supplied by macOS, not distributed here.\n"
    )
    manifest = {
        "openconnect": lock["openconnect"]["version"], "openssl": lock["openssl"]["version"],
        "ca_bundle": lock["ca_bundle"]["version"], "architecture": arch,
        "minimum_macos": DEPLOYMENT_TARGET,
        "configure": [flag.replace(str(sources), "<sources>") for flag in flags],
        "binary_sha256": sha256(binary), "source_lock_sha256": sha256(LOCK),
    }
    (share / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    check_runtime(binary, lock["openconnect"]["version"])
    stamp.write_text(fingerprint)
    print(f"Built bundled engine: {runtime}")


if __name__ == "__main__":
    main()
