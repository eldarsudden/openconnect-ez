#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo run --manifest-path tools/icons/Cargo.toml --release --locked
python3 - <<'PY'
from pathlib import Path
import struct
iconset = Path('target/icon-assets/AppIcon.iconset')
chunks = []
for tag, name in [('icp4','16x16'), ('icp5','32x32'), ('icp6','32x32@2x'), ('ic07','128x128'), ('ic08','256x256'), ('ic09','512x512'), ('ic10','512x512@2x'), ('ic11','16x16@2x'), ('ic12','32x32@2x'), ('ic13','128x128@2x'), ('ic14','256x256@2x')]:
    data = (iconset / f'icon_{name}.png').read_bytes()
    chunks.append(struct.pack('>4sI', tag.encode(), 8 + len(data)) + data)
body = b''.join(chunks)
Path('assets/AppIcon.icns').write_bytes(struct.pack('>4sI', b'icns', 8 + len(body)) + body)
png = (iconset / 'icon_256x256.png').read_bytes()
Path('assets/AppIcon.ico').write_bytes(struct.pack('<HHH', 0, 1, 1) + struct.pack('<BBBBHHII', 0, 0, 0, 0, 1, 32, len(png), 22) + png)
PY
