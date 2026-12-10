#!/bin/sh
set -eu
export PYTHONDONTWRITEBYTECODE=1
cd "$(dirname "$0")/.."
python3 scripts/build_engine.py "$@"
python3 scripts/build_library_worker.py
mkdir -p dist
staging=$(mktemp -d "$(pwd)/dist/.bundle.XXXXXX")
trap 'rm -rf "$staging"' EXIT HUP INT TERM
app="$staging/OpenConnect EZ.app"
runtime="target/engine/$(uname -m)/runtime"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Helpers" "$app/Contents/Resources"
cp target/release/openconnect-ez "$app/Contents/MacOS/openconnect-ez"
cp packaging/Info.plist "$app/Contents/Info.plist"
cp target/release/openconnect-ez-library-worker "$app/Contents/Helpers/openconnect-ez-library-worker"
cp -R "$runtime/share" "$app/Contents/Resources/OpenConnect"
python3 scripts/prepare_publication.py --output "$app/Contents/Resources/OpenConnect/sources/OpenConnect-EZ-source.zip"
cp LICENSE "$app/Contents/Resources/GUI-LICENSE.txt"
mkdir -p "$app/Contents/Resources/eframe"
cp vendor/eframe/LICENSE-MIT vendor/eframe/LICENSE-APACHE vendor/eframe/PATCHES.md "$app/Contents/Resources/eframe/"
cp assets/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"
cp assets/MaterialDesign-LICENSE.txt "$app/Contents/Resources/MaterialDesign-LICENSE.txt"
cp assets/Apache-2.0.txt "$app/Contents/Resources/Apache-2.0.txt"
/usr/bin/codesign --force --sign - "$app/Contents/Helpers/openconnect-ez-library-worker"
python3 - "$app" <<'PY'
import hashlib, json, pathlib, plistlib, re, subprocess, sys
contents = pathlib.Path(sys.argv[1]) / 'Contents'
version = subprocess.check_output([str(contents / 'MacOS/openconnect-ez'), '--version'], text=True).strip().split()[-1]
if not re.fullmatch(r'\d+\.\d+\.\d+', version):
    raise RuntimeError('The app version must be a numeric major.minor.patch release')
info_path = contents / 'Info.plist'
info = plistlib.loads(info_path.read_bytes())
info['CFBundleShortVersionString'] = version
info_path.write_bytes(plistlib.dumps(info))
path = contents / 'Resources/OpenConnect/manifest.json'
manifest = json.loads(path.read_text())
manifest['worker_sha256'] = hashlib.sha256((contents / 'Helpers/openconnect-ez-library-worker').read_bytes()).hexdigest()
path.write_text(json.dumps(manifest, indent=2) + '\n')
PY
/usr/bin/codesign --force --sign - "$app"
python3 scripts/verify_bundle.py "$app"
# Keep the previous verified build until the new bundle has passed every check.
rm -rf "dist/OpenConnect EZ.previous.app"
if [ -d "dist/OpenConnect EZ.app" ]; then
    mv "dist/OpenConnect EZ.app" "dist/OpenConnect EZ.previous.app"
fi
mv "$app" "dist/OpenConnect EZ.app"
rm -rf "dist/OpenConnect EZ.previous.app"
echo "Built dist/OpenConnect EZ.app with bundled OpenConnect (ad-hoc signed for local use)"
python3 scripts/create_dmg.py
