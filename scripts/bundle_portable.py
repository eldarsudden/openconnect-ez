#!/usr/bin/env python3
"""Package native Linux .deb or Windows installer with the complete VPN engine."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--windows', action='store_true')
    parser.add_argument('--offline', action='store_true')
    args = parser.parse_args()
    if platform.system() != 'Linux': raise RuntimeError('Run in a Linux build container')
    command = ['python3', 'scripts/build_engine_portable.py']
    if args.windows: command.append('--windows')
    if args.offline: command.append('--offline')
    subprocess.run(command, cwd=ROOT, check=True)
    target = 'x86_64-pc-windows-gnu' if args.windows else None
    cargo = ['cargo', 'build', '--release', '--locked']
    if args.offline: cargo.append('--offline')
    if target: cargo += ['--target', target]
    subprocess.run(cargo, cwd=ROOT, check=True)
    import re
    version = re.search(r'^version = "([^"]+)"', (ROOT/'Cargo.toml').read_text(), re.M).group(1)
    dist = ROOT/'dist'
    dist.mkdir(exist_ok=True)
    arch = 'x86_64' if args.windows else platform.machine()
    runtime = ROOT/'target/engine'/('windows-x86_64' if args.windows else f'linux-{arch}')/'runtime'
    binary = ROOT/'target'
    if target: binary /= target
    binary = binary/'release'/('openconnect-ez.exe' if args.windows else 'openconnect-ez')
    with tempfile.TemporaryDirectory(prefix='oc-ez-package-') as temporary:
        staging = Path(temporary)
        app = staging/'OpenConnect EZ' if args.windows else staging/'root/opt/openconnect-ez'
        app.mkdir(parents=True)
        shutil.copy2(binary, app/binary.name)
        shutil.copytree(runtime, app/'engine')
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
            subprocess.run([app/'openconnect-ez', '--check-engine'], check=True)
            subprocess.run([app/'openconnect-ez', '--check-helper'], check=True)
            subprocess.run([app/'engine/bin/openconnect', '--version'], check=True)
            deb_arch = {'x86_64':'amd64', 'aarch64':'arm64'}[arch]
            root = staging/'root'
            (root/'DEBIAN').mkdir()
            (root/'DEBIAN/control').write_text(f'Package: openconnect-ez\nVersion: {version}\nArchitecture: {deb_arch}\nMaintainer: OpenConnect EZ contributors\nDepends: libc6 (>= 2.36), libgcc-s1, libgtk-3-0, libayatana-appindicator3-1, libxml2, zlib1g, libsecret-tools, policykit-1, iproute2, xdg-utils, fonts-dejavu-core\nRecommends: gnome-keyring, systemd-resolved\nSection: net\nPriority: optional\nDescription: Rust desktop interface with bundled OpenConnect VPN engine\n')
            applications = root/'usr/share/applications'; applications.mkdir(parents=True)
            shutil.copy2(ROOT/'packaging/openconnect-ez.desktop', applications/'openconnect-ez.desktop')
            icons = root/'usr/share/icons/hicolor/256x256/apps'; icons.mkdir(parents=True)
            shutil.copy2(ROOT/'assets/app-icon.png', icons/'openconnect-ez.png')
            artifact = dist/f'OpenConnect-EZ-{version}-linux-{arch}.deb'
            subprocess.run(['dpkg-deb', '--root-owner-group', '--build', root, artifact], check=True)
        digest = hashlib.sha256(artifact.read_bytes()).hexdigest()
        artifact.with_suffix(artifact.suffix+'.sha256').write_text(f'{digest}  {artifact.name}\n')
        print(artifact)

if __name__ == '__main__': main()
