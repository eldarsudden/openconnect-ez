#!/usr/bin/env python3
"""Print the exact Changelog section for the current or requested GUI version."""
import argparse
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent.parent


def extract_notes(changelog, version):
    sections = re.split(r'^## ', changelog, flags=re.MULTILINE)
    matches = []
    for section in sections[1:]:
        heading, _, body = section.partition('\n')
        if heading.split(' — ', 1)[0].strip() == version:
            matches.append(body.strip())
    if len(matches) != 1 or not matches[0]:
        raise ValueError(f'Expected one nonempty Changelog section for {version}')
    return matches[0] + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--version', help='GUI version; defaults to Cargo.toml')
    args = parser.parse_args()
    try:
        version = args.version
        if version is None:
            cargo = (ROOT / 'Cargo.toml').read_text(encoding='utf-8')
            package = re.search(r'^\[package\]\s*\n(.*?)(?=^\[|\Z)', cargo,
                                flags=re.MULTILINE | re.DOTALL)
            match = re.search(r'^version\s*=\s*"([^"]+)"\s*$', package[1],
                              flags=re.MULTILINE) if package else None
            if match is None:
                raise ValueError('Missing explicit package version in Cargo.toml')
            version = match[1]
        notes = extract_notes((ROOT / 'CHANGELOG.md').read_text(encoding='utf-8'), version)
    except ValueError as error:
        parser.error(str(error))
    print(notes, end='')


if __name__ == '__main__':
    main()
