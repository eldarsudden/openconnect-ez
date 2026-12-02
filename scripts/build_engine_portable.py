#!/usr/bin/env python3
"""Build unchanged pinned OpenConnect on Linux, optionally cross-compile for Windows."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import zipfile
from build_engine import ROOT, LOCK, fetch, unpack, run, sha256


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--windows', action='store_true')
    parser.add_argument('--offline', action='store_true')
    args = parser.parse_args()
    if platform.system() != 'Linux':
        raise RuntimeError('Run in a Linux build container; macOS uses build_engine.py')
    windows = args.windows
    arch = 'x86_64' if windows else platform.machine()
    target = 'windows-x86_64' if windows else f'linux-{arch}'
    build = ROOT / 'target/engine' / target
    runtime = build / 'runtime'
    lock = json.loads(LOCK.read_text())
    extra_lock = ROOT / 'packaging/engine-portable.lock.json'
    extra = json.loads(extra_lock.read_text())
    keys = ['openconnect', 'openssl', 'vpnc_license', 'ca_bundle', 'ca_license']
    sources_lock = {key: lock[key] for key in keys}
    sources_lock.update({key: extra[key] for key in (['libxml2', 'zlib', 'vpnc_script_windows', 'wintun'] if windows else [])})
    if not windows:
        sources_lock['vpnc_script'] = lock['vpnc_script']
    artifacts = {key: fetch(item, args.offline) for key, item in sources_lock.items()}
    fingerprint = hashlib.sha256(LOCK.read_bytes() + extra_lock.read_bytes() + Path(__file__).read_bytes() + target.encode()).hexdigest()
    stamp = build / 'build.sha256'
    binary = runtime / ('bin/openconnect.exe' if windows else 'bin/openconnect')
    wrapper = 'vpnc-status.js' if windows else 'vpnc-status.sh'
    if binary.exists() and stamp.exists() and stamp.read_text() == fingerprint:
        shutil.copy2(ROOT / 'packaging' / wrapper, runtime / 'share' / wrapper)
        (runtime / 'share' / wrapper).chmod(0o755)
        return
    src = build / 'src'
    build.mkdir(parents=True, exist_ok=True)
    for key in ['openssl', 'openconnect'] + (['libxml2', 'zlib'] if windows else []):
        tree = src / f'{key}-{sources_lock[key]["version"]}'
        if not tree.exists(): unpack(artifacts[key], src)
    ssl = src / f'openssl-{lock["openssl"]["version"]}'
    oc = src / f'openconnect-{lock["openconnect"]["version"]}'
    env = dict(os.environ)
    env.update({'CFLAGS': '-O2', 'PKG_CONFIG': '/usr/bin/pkg-config', 'OPENSSL_CFLAGS': f'-I{ssl}/include', 'OPENSSL_LIBS': f'-L{ssl} -lssl -lcrypto'})
    jobs = str(min(os.cpu_count() or 2, 4))
    log = build / 'build.log'
    log.write_text('')
    ssl_target = 'mingw64' if windows else ('linux-aarch64' if arch == 'aarch64' else 'linux-x86_64')
    ssl_options = ['perl', 'Configure', ssl_target, 'no-shared', 'no-module', 'no-tests']
    if windows: ssl_options.append('--cross-compile-prefix=x86_64-w64-mingw32-')
    ssl_stamp = build / 'openssl.sha256'
    ssl_hash = hashlib.sha256(repr(ssl_options).encode()).hexdigest()
    if not (ssl / 'libssl.a').exists() or not ssl_stamp.exists() or ssl_stamp.read_text() != ssl_hash:
        run(ssl_options, ssl, env, log)
        run(['make', f'-j{jobs}', 'build_libs'], ssl, env, log)
        ssl_stamp.write_text(ssl_hash)
    flags = ['--without-gnutls', '--disable-shared', '--enable-static', '--disable-nls', '--without-lz4', '--with-builtin-json', '--without-libproxy', '--without-stoken', '--without-libpcsclite', '--without-libpskc', '--without-gssapi', '--with-vpnc-script=/unused', '--prefix=/usr/local']
    if windows:
        xml = src / f'libxml2-{extra["libxml2"]["version"]}'
        xml_build = build / 'xml-build'
        xml_install = build / 'xml-install'
        run(['cmake', '-S', str(xml), '-B', str(xml_build), '-DCMAKE_SYSTEM_NAME=Windows', '-DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc', f'-DCMAKE_INSTALL_PREFIX={xml_install}', '-DBUILD_SHARED_LIBS=OFF', '-DLIBXML2_WITH_ICONV=OFF', '-DLIBXML2_WITH_ZLIB=OFF', '-DLIBXML2_WITH_LZMA=OFF', '-DLIBXML2_WITH_PYTHON=OFF', '-DLIBXML2_WITH_PROGRAMS=OFF', '-DLIBXML2_WITH_TESTS=OFF'], build, env, log)
        run(['cmake', '--build', str(xml_build), '--parallel', jobs], build, env, log)
        run(['cmake', '--install', str(xml_build)], build, env, log)
        zlib = src / f'zlib-{extra["zlib"]["version"]}'
        z_build = build / 'zlib-build'
        z_install = build / 'zlib-install'
        run(['cmake', '-S', str(zlib), '-B', str(z_build), '-DCMAKE_SYSTEM_NAME=Windows', '-DCMAKE_C_COMPILER=x86_64-w64-mingw32-gcc', f'-DCMAKE_INSTALL_PREFIX={z_install}', '-DZLIB_BUILD_SHARED=OFF', '-DZLIB_BUILD_STATIC=ON', '-DZLIB_BUILD_TESTING=OFF'], build, env, log)
        run(['cmake', '--build', str(z_build), '--parallel', jobs], build, env, log)
        run(['cmake', '--install', str(z_build)], build, env, log)
        env.update({'CC':'x86_64-w64-mingw32-gcc', 'AR':'x86_64-w64-mingw32-ar', 'RANLIB':'x86_64-w64-mingw32-ranlib', 'PKG_CONFIG_LIBDIR':str(build/'empty-pkgconfig'), 'LIBXML2_CFLAGS':f'-DLIBXML_STATIC -I{xml_install}/include/libxml2', 'LIBXML2_LIBS':f'-L{xml_install}/lib -lxml2 -lws2_32 -lbcrypt', 'ZLIB_CFLAGS':f'-I{z_install}/include', 'ZLIB_LIBS':f'-L{z_install}/lib -lzs', 'LDFLAGS':'-static -static-libgcc', 'OPENSSL_LIBS':f'-L{ssl} -lssl -lcrypto -lws2_32 -lcrypt32 -lbcrypt -lgdi32'})
        flags += ['--host=x86_64-w64-mingw32']
    if (oc / 'Makefile').exists(): run(['make', 'clean'], oc, env, log)
    run([str(oc / 'configure'), *flags], oc, env, log)
    run(['make', f'-j{jobs}', 'openconnect.exe' if windows else 'openconnect'], oc, env, log)
    if runtime.exists(): shutil.rmtree(runtime)
    (runtime / 'bin').mkdir(parents=True)
    share = runtime / 'share'
    (share / 'licenses').mkdir(parents=True)
    shutil.copy2(oc / ('openconnect.exe' if windows else 'openconnect'), binary)
    binary.chmod(0o755)
    shutil.copy2(ROOT / 'packaging' / wrapper, share / wrapper)
    (share / wrapper).chmod(0o755)
    script_key = 'vpnc_script_windows' if windows else 'vpnc_script'
    script_name = 'vpnc-script-win.js' if windows else 'vpnc-script'
    shutil.copy2(artifacts[script_key], share / script_name)
    (share / script_name).chmod(0o755)
    shutil.copy2(artifacts['ca_bundle'], share / 'ca-bundle.pem')
    shutil.copy2(oc / 'COPYING.LGPL', share / 'licenses/OpenConnect-LGPL-2.1.txt')
    shutil.copy2(ssl / 'LICENSE.txt', share / 'licenses/OpenSSL-Apache-2.0.txt')
    shutil.copy2(artifacts['vpnc_license'], share / 'licenses/vpnc-script-GPL-2.0.txt')
    shutil.copy2(artifacts['ca_license'], share / 'licenses/Mozilla-MPL-2.0.txt')
    if windows:
        shutil.copy2(xml / 'Copyright', share / 'licenses/libxml2.txt')
        shutil.copy2(zlib / 'LICENSE', share / 'licenses/zlib.txt')
        with zipfile.ZipFile(artifacts['wintun']) as archive:
            (runtime / 'bin/wintun.dll').write_bytes(archive.read('wintun/bin/amd64/wintun.dll'))
            (share / 'licenses/Wintun.txt').write_bytes(archive.read('wintun/LICENSE.txt'))
    corresponding = share / 'sources'
    corresponding.mkdir()
    for artifact in artifacts.values(): shutil.copy2(artifact, corresponding / artifact.name)
    for path in [LOCK, extra_lock, Path(__file__), ROOT/'scripts/build_engine.py', ROOT/'packaging'/wrapper]: shutil.copy2(path, corresponding / path.name)
    (corresponding / 'BUILD.txt').write_text('Unmodified upstream sources. Restore scripts/ and packaging/ paths, and cached archives to target/engine/downloads. Run python3 scripts/build_engine_portable.py --offline' + (' --windows' if windows else '') + ' in Linux with the development dependencies listed in docs/BUILDING.md.\n')
    (share / 'manifest.json').write_text(json.dumps({'openconnect':lock['openconnect']['version'], 'openssl':lock['openssl']['version'], 'platform':target, 'binary_sha256':sha256(binary), 'configure':flags}, indent=2)+'\n')
    if not windows:
        output = subprocess.check_output([binary, '--version'], text=True, stderr=subprocess.STDOUT)
        if f'v{lock["openconnect"]["version"]}' not in output: raise RuntimeError(output)
        print(output)
    stamp.write_text(fingerprint)
    print(f'Built {runtime}')

if __name__ == '__main__': main()
