#!/usr/bin/env python3
"""Package the verified macOS app in a compressed, read-only disk image."""
import argparse
import hashlib
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
import time

from verify_bundle import verify

ROOT = Path(__file__).resolve().parent.parent


def create_image(source, image):
    command = [
        '/usr/bin/hdiutil', 'create', '-volname', 'OpenConnect EZ',
        '-srcfolder', source, '-fs', 'HFS+', '-format', 'UDZO', image,
    ]
    for attempt in range(4):
        result = subprocess.run(command, capture_output=True, text=True)
        print(result.stdout, end='', flush=True)
        print(result.stderr, end='', file=sys.stderr, flush=True)
        if result.returncode == 0:
            return
        if 'Resource busy' not in result.stderr or attempt == 3:
            raise subprocess.CalledProcessError(result.returncode, command)
        # Only remove this attempt's staging image, never an existing release.
        image.unlink(missing_ok=True)
        delay = 2 ** (attempt + 1)
        print(f'Disk image service busy; retrying in {delay}s', flush=True)
        time.sleep(delay)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('app', nargs='?', type=Path, default=ROOT / 'dist/OpenConnect EZ.app')
    args = parser.parse_args()
    if sys.platform != 'darwin':
        raise RuntimeError('DMG packaging requires macOS')
    app = args.app.resolve()
    info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
    version = info['CFBundleShortVersionString']
    if not re.fullmatch(r'\d+\.\d+\.\d+', version):
        raise RuntimeError('The app version must be a numeric major.minor.patch release')
    archs = subprocess.check_output(
        ['/usr/bin/lipo', '-archs', app / 'Contents/MacOS/openconnect-ez'], text=True).split()
    if len(archs) != 1 or archs[0] not in {'arm64', 'x86_64'}:
        raise RuntimeError('Expected an arm64 or x86_64 app')
    name = f'OpenConnect-EZ-{version}-macOS-{archs[0]}.dmg'
    (ROOT / 'dist').mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.dmg-', dir=ROOT / 'dist') as temp:
        work = Path(temp)
        source = work / 'contents'
        source.mkdir()
        shutil.copytree(app, source / app.name, symlinks=True)
        (source / 'Applications').symlink_to('/Applications', target_is_directory=True)
        instructions = (ROOT / 'packaging/MACOS-START.txt').read_text().replace('__APP_VERSION__', version)
        (source / 'START-HERE.txt').write_text(instructions)
        image = work / name
        create_image(source, image)
        subprocess.run(['/usr/bin/hdiutil', 'verify', image], check=True)
        mount = work / 'mounted'
        mount.mkdir()
        subprocess.run([
            '/usr/bin/hdiutil', 'attach', '-readonly', '-nobrowse', '-noautoopen',
            '-mountpoint', mount, image,
        ], check=True)
        try:
            if (mount / 'Applications').readlink() != Path('/Applications'):
                raise RuntimeError('The Applications shortcut is invalid')
            if (mount / 'START-HERE.txt').read_bytes() != (source / 'START-HERE.txt').read_bytes():
                raise RuntimeError('The installation instructions differ')
            verify(mount / app.name)
        finally:
            subprocess.run(['/usr/bin/hdiutil', 'detach', mount], check=True)
        checksum = work / (name + '.sha256')
        digest = hashlib.sha256(image.read_bytes()).hexdigest()
        checksum.write_text(f'{digest}  {name}\n')
        # Preserve the previous image until all checks pass and it is unmounted.
        image.replace(ROOT / 'dist' / name)
        checksum.replace(ROOT / 'dist' / checksum.name)
    print(f'Built dist/{name} and SHA-256 checksum')


if __name__ == '__main__':
    main()
