#!/usr/bin/env python3
"""Package a Linux AppImage or Windows installer with the complete VPN engine."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tarfile
import tempfile
from build_engine import fetch, sha256
from build_library_worker import build as build_library_worker
from prepare_publication import collect, write_archive

ROOT = Path(__file__).resolve().parent.parent


def build_appimage(app, output, version, offline):
    lock = ROOT / 'packaging/appimage.lock.json'
    components = json.loads(lock.read_text())
    tools = {name: fetch(components[name], offline) for name in ('appimagetool', 'runtime')}
    sources = app / 'engine/share/sources/appimage'
    sources.mkdir()
    shutil.copy2(lock, sources / lock.name)
    licenses = app / 'engine/share/licenses'
    for name, component in components.items():
        if 'license' not in component:
            continue
        archive = fetch(component, offline)
        shutil.copy2(archive, sources / archive.name)
        with tarfile.open(archive) as source:
            license_text, = [source.extractfile(member).read() for member in source.getmembers()
                             if member.isfile() and member.name.split('/', 1)[-1] == component['license']]
        (licenses / f'AppImage-{name}.txt').write_bytes(license_text)

    shutil.copy2(ROOT / 'packaging/appimage-apprun.sh', app / 'AppRun')
    (app / 'AppRun').chmod(0o755)
    shutil.copy2(ROOT / 'packaging/openconnect-ez.desktop', app / 'openconnect-ez.desktop')
    shutil.copy2(ROOT / 'assets/app-icon.png', app / 'openconnect-ez.png')
    (app / '.DirIcon').symlink_to('openconnect-ez.png')
    tools['appimagetool'].chmod(0o755)
    env = dict(os.environ, ARCH='x86_64', VERSION=version)
    # Extract the pinned build tool in staging so packaging works without FUSE.
    subprocess.run([tools['appimagetool'], '--appimage-extract'], cwd=app.parent,
                   stdout=subprocess.DEVNULL, check=True)
    tool = app.parent / 'squashfs-root/AppRun'
    subprocess.run([tool, '--runtime-file', tools['runtime'], app, output], env=env, check=True)
    # Verify the generated image and its relocatable entrypoint before publishing it.
    for arg in ('--check-engine', '--check-helper'):
        subprocess.run([output, '--appimage-extract-and-run', arg], check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--windows', action='store_true')
    parser.add_argument('--offline', action='store_true')
    args = parser.parse_args()
    if platform.system() != 'Linux': raise RuntimeError('Run in a Linux build container')
    if not args.windows and platform.machine() != 'x86_64':
        raise RuntimeError('The Linux AppImage targets x86_64. Build in an x86_64 Linux environment.')
    command = ['python3', 'scripts/build_engine_portable.py']
    if args.windows: command.append('--windows')
    if args.offline: command.append('--offline')
    subprocess.run(command, cwd=ROOT, check=True)
    target = 'x86_64-pc-windows-gnu' if args.windows else None
    build_library_worker(windows=args.windows, offline=args.offline)
    version = re.search(r'^version = "([^"]+)"', (ROOT/'Cargo.toml').read_text(), re.M).group(1)
    dist = ROOT/'dist'
    dist.mkdir(exist_ok=True)
    arch = 'x86_64' if args.windows else platform.machine()
    runtime = ROOT/'target/engine'/('windows-x86_64' if args.windows else f'linux-{arch}')/'runtime'
    binary = ROOT/'target'
    if target: binary /= target
    binary = binary/'release'/('openconnect-ez.exe' if args.windows else 'openconnect-ez')
    suffix = '.exe' if args.windows else ''
    worker = binary.with_name(f'openconnect-ez-library-worker{suffix}')
    with tempfile.TemporaryDirectory(prefix='oc-ez-package-') as temporary:
        staging = Path(temporary)
        app = staging/'OpenConnect EZ' if args.windows else staging/'OpenConnect-EZ.AppDir'
        app.mkdir(parents=True)
        shutil.copy2(binary, app/binary.name)
        shutil.copytree(runtime, app/'engine')
        engine_bin = app/'engine/bin'
        engine_bin.mkdir(exist_ok=True)
        packaged_worker = engine_bin/worker.name
        shutil.copy2(worker, packaged_worker)
        manifest_path = app/'engine/share/manifest.json'
        manifest = json.loads(manifest_path.read_text())
        manifest['worker_sha256'] = sha256(packaged_worker)
        manifest_path.write_text(json.dumps(manifest, indent=2)+'\n')
        write_archive(app/'engine/share/sources/OpenConnect-EZ-source.zip', collect())
        for path in [ROOT/'LICENSE', ROOT/'assets/MaterialDesign-LICENSE.txt', ROOT/'assets/Apache-2.0.txt']:
            shutil.copy2(path, app/path.name)
        (app/'eframe').mkdir()
        for name in ['LICENSE-MIT', 'LICENSE-APACHE', 'PATCHES.md']:
            shutil.copy2(ROOT/'vendor/eframe'/name, app/'eframe'/name)
        if args.windows:
            installer = dist/f'OpenConnect-EZ-{version}-windows-x86_64-setup.exe'
            subprocess.run(['makensis', f'-DAPP_DIR={app}', f'-DOUTPUT={installer}', f'-DVERSION={version}', str(ROOT/'packaging/windows.nsi')], check=True)
            artifact = installer
        else:
            version_output = subprocess.check_output([packaged_worker, '--version'], text=True).strip()
            if version_output != f'libopenconnect v{manifest["openconnect"]}':
                raise RuntimeError(f'Unexpected bundled worker version: {version_output}')
            artifact = dist/f'OpenConnect-EZ-{version}-linux-{arch}.AppImage'
            # Stage below dist so replacing a previous verified artifact is atomic.
            with tempfile.TemporaryDirectory(prefix='.appimage-', dir=dist) as temporary_output:
                output = Path(temporary_output) / artifact.name
                build_appimage(app, output, version, args.offline)
                output.replace(artifact)
        digest = sha256(artifact)
        artifact.with_suffix(artifact.suffix+'.sha256').write_text(f'{digest}  {artifact.name}\n')
        print(artifact)

if __name__ == '__main__': main()
