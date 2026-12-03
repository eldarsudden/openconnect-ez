#!/usr/bin/env python3
"""Run signed macOS test binaries, including on Intel's unsigned-by-default linker."""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parent.parent


def main():
    if sys.platform != 'darwin':
        raise RuntimeError('This test runner is for macOS')
    result = subprocess.run(
        ['cargo', 'test', '--locked', '--no-run', '--message-format=json'],
        cwd=ROOT, stdout=subprocess.PIPE, text=True, check=True,
    )
    executables = set()
    for line in result.stdout.splitlines():
        message = json.loads(line)
        if (message.get('reason') == 'compiler-artifact'
                and message.get('profile', {}).get('test')
                and message.get('executable')):
            executables.add(message['executable'])
    if not executables:
        raise RuntimeError('Cargo reported no test executables')
    for executable in sorted(executables):
        subprocess.run(['/usr/bin/codesign', '--force', '--sign', '-', executable], check=True)
        subprocess.run(['/usr/bin/codesign', '--verify', '--strict', executable], check=True)
        # These tests spawn PTYs and signed child processes. Isolate their
        # process/terminal lifecycles on macOS, especially on shared Intel runners.
        subprocess.run([executable, '--test-threads=1'], cwd=ROOT, check=True)


if __name__ == '__main__':
    main()
