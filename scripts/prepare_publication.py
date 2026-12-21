#!/usr/bin/env python3
"""Check public sources and optionally export an allowlisted GitHub upload ZIP.

This is a conservative publication guard, not a complete secret scanner or audit.
It prints filenames and rule names, never matched secret values.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
import stat
import subprocess
import zipfile

ROOT = Path(__file__).resolve().parent.parent
FILES = {
    '.gitignore', '.gitattributes', '.gitleaksignore', 'AGENTS.MD', 'Cargo.toml', 'Cargo.lock', 'build.rs',
    'README.md', 'MACOS.md', 'CHANGELOG.md', 'LICENSE', 'SECURITY.md', 'CONTRIBUTING.md',
}
TREES = {'docs', 'src', 'scripts', 'packaging', 'assets', '.github', 'tools/icons', 'vendor/eframe'}
SKIP = {'target', '__pycache__', 'AppIcon.iconset', '.DS_Store'}
SUFFIXES = {'.rs', '.c', '.py', '.sh', '.json', '.toml', '.lock', '.md', '.MD',
            '.txt', '.svg', '.png', '.ico', '.icns', '.plist', '.js', '.nsi',
            '.desktop', '.yml', '.yaml'}
RULES = {
    'private key': re.compile(rb'-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----'),
    'GitHub token': re.compile(rb'\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})\b'),
    'AWS access key': re.compile(rb'\b(?:AKIA|ASIA)[A-Z0-9]{16}\b'),
    'Slack token': re.compile(rb'\bxox[baprs]-[A-Za-z0-9-]{20,}\b'),
    'local macOS home path': re.compile(rb'/Users/[A-Za-z0-9_.-]+/'),
}


def allowed(name):
    path = Path(name)
    if path.name.startswith(('.env', 'profiles.json')):
        return False
    return name in FILES or name in {'vendor/eframe/LICENSE-MIT', 'vendor/eframe/LICENSE-APACHE'} or (
        any(name.startswith(tree + '/') for tree in TREES)
        and not any(part in SKIP for part in path.parts)
        and path.suffix in SUFFIXES
    )


def collect():
    missing = sorted(name for name in FILES if not (ROOT / name).is_file())
    if missing:
        raise RuntimeError('Missing public files: ' + ', '.join(missing))
    candidates = [ROOT / name for name in FILES if (ROOT / name).exists()]
    for tree in TREES:
        base = ROOT / tree
        if base.is_symlink():
            raise RuntimeError(f'Symlink source tree: {tree}')
        # Prune caches instead of walking potentially gigabytes of build output.
        import os
        for directory, dirs, names in os.walk(base, followlinks=False):
            dirs[:] = [name for name in dirs if name not in SKIP]
            for name in dirs:
                path = Path(directory) / name
                if path.is_symlink():
                    raise RuntimeError(f'Symlink directory: {path.relative_to(ROOT)}')
            candidates.extend(Path(directory) / name for name in names
                              if name not in SKIP and not name.endswith('.pyc'))
    errors = []
    paths = []
    for path in sorted(set(candidates)):
        name = path.relative_to(ROOT).as_posix()
        if not allowed(name) or path.is_symlink() or not path.is_file():
            errors.append(f'{name}: unexpected file or symlink')
            continue
        if path.stat().st_size > 2 * 1024 * 1024:
            errors.append(f'{name}: source file exceeds 2 MiB')
            continue
        data = path.read_bytes()
        for label, pattern in RULES.items():
            if pattern.search(data):
                errors.append(f'{name}: {label}')
        paths.append(path)
    # Check every tracked file too: adding an ignored secret with git add -f
    # must not silently bypass the source export allowlist in CI.
    if (ROOT / '.git').exists():
        tracked = subprocess.check_output(
            ['git', 'ls-files', '-z'], cwd=ROOT).decode().split('\0')
        for name in filter(None, tracked):
            if not allowed(name):
                errors.append(f'{name}: tracked file outside publication allowlist')
    for name in ['packaging/engine.lock.json', 'packaging/engine-portable.lock.json',
                 'packaging/appimage.lock.json']:
        for key, item in json.loads((ROOT / name).read_text()).items():
            if not isinstance(item, dict):
                continue
            if not re.fullmatch(r'[0-9a-f]{64}', item.get('sha256', '')):
                errors.append(f'{name}: invalid checksum for {key}')
            if not item.get('urls') or any(not url.startswith('https://') for url in item['urls']):
                errors.append(f'{name}: non-HTTPS download for {key}')
    for path in (ROOT / '.github/workflows').glob('*.yml'):
        for action in re.findall(r'uses:\s*([^\s#]+)', path.read_text()):
            if not re.fullmatch(r'[\w./-]+@[0-9a-f]{40}', action):
                errors.append(f'{path.relative_to(ROOT)}: action is not pinned to full SHA')
    if errors:
        raise RuntimeError('\n'.join(errors))
    return paths


def write_archive(output, paths):
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(output, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for path in paths:
            name = path.relative_to(ROOT).as_posix()
            info = zipfile.ZipInfo('openconnect-ez/' + name, (2026, 1, 1, 0, 0, 0))
            info.create_system = 3
            executable = path.suffix == '.sh'
            info.external_attr = (stat.S_IFREG | (0o755 if executable else 0o644)) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, path.read_bytes())
    digest = hashlib.sha256(output.read_bytes()).hexdigest()
    output.with_suffix('.zip.sha256').write_text(f'{digest}  {output.name}\n')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='Validate without writing an archive')
    parser.add_argument('--output', type=Path, default=ROOT / 'dist/OpenConnect-EZ-source.zip')
    args = parser.parse_args()
    paths = collect()
    print(f'Publication checks passed: {len(paths)} source files')
    if args.check:
        return
    output = args.output
    write_archive(output, paths)
    print(output)


if __name__ == '__main__':
    main()
