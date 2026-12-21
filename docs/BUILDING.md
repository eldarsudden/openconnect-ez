# Building and development

Run commands from the repository root. To install a ready-made macOS package, see [macOS setup](../MACOS.md).

## Building locally

Pinned components are recorded in `packaging/engine.lock.json` and `packaging/engine-portable.lock.json`: OpenConnect 9.21, OpenSSL 3.5.10, the upstream network scripts and the CA bundle dated 2026-11-05. Linux and Windows also bundle libxml2 and zlib. Windows includes the official Wintun 0.14.1 binary. Linux AppImage build tools and runtime sources are pinned in `packaging/appimage.lock.json`. Downloads, including cache hits, are SHA-256 checked. Upstream engine sources are not modified; executable code is never downloaded at application startup.

### macOS

Install Xcode Command Line Tools, Python 3.9+, Perl, make and stable Rust with edition 2024 support. Homebrew is not used.

```sh
sh scripts/bundle.sh
open "dist/OpenConnect EZ.app"
```

The script builds the engine and GUI, signs the bundle ad-hoc, checks signatures, checksums, CA parsing and system-only dylib linkage, and tests relocation to a path containing spaces and an apostrophe. It replaces the previous app only after verification, then creates a compressed read-only `dist/OpenConnect-EZ-<version>-macOS-<arch>.dmg` and a `.dmg.sha256` checksum. The image includes an Applications shortcut and `START-HERE.txt`; packaging mounts it read-only and verifies its bundled app before replacing the previous image. OpenSSL is static; libxml2, zlib, iconv and other system libraries come from the macOS SDK.

With all sources and Cargo dependencies cached:

```sh
CARGO_NET_OFFLINE=true sh scripts/bundle.sh --offline
```

The macOS GUI uses Metal through wgpu; Linux and Windows retain OpenGL. `--check-memory-ui` runs a 25-second isolated GUI probe with default in-memory profiles, no helper, no profile/credential writes and no VPN: visible, minimized, restored, hidden and shown, then automatic exit. `--check-memory-cycles` repeats the hide/restore sequence for 65 seconds to check retained allocations. Combine either probe with `--check-otp-ui-delayed` to request an OTP overlay 17 seconds into the probe, while the window is hidden. `--check-graphics-ui` uses the same isolated defaults without automatic window commands or exit; combine it with `--check-otp-ui-delayed` for manual hide/reopen/OTP checks. `--check-profiles-ui` opens an isolated 80-profile fixture for sidebar scrolling checks. `--check-settings-ui` opens Settings with an isolated configuration and disables system authorization and update requests. The vendored eframe 0.33.3 lifecycle patch and licenses are documented in `vendor/eframe/PATCHES.md`; run `cargo test --locked -p eframe --no-default-features --features wgpu,default_fonts,accesskit --lib wgpu_suspension` to check texture restoration logic. `--check-updates` explicitly checks public GitHub release metadata without opening the GUI.

The application needs the signed complete bundle for elevated VPN use. `cargo run` is useful for interface development, but is not a replacement for a signed installation.

Every VPN session runs a Rust worker statically linked to the pinned, unmodified `libopenconnect`. The authorized helper starts it from the verified runtime. The worker forwards authentication requests through the session's nonce-framed terminal channel. Libopenconnect configures and cleans up the tunnel with the bundled network script.

### Linux and Windows x86_64

Build on x86_64 Linux. Use Ubuntu 22.04 to match the Linux release baseline of glibc 2.35. Packages built on newer distributions can require newer system libraries.

```sh
sudo apt-get update
sudo apt-get install -y build-essential python3 perl cmake pkg-config \
  libgtk-3-dev libayatana-appindicator3-dev libxkbcommon-dev libegl1-mesa-dev \
  libsecret-tools desktop-file-utils squashfs-tools fonts-dejavu-core \
  gcc-mingw-w64-x86-64 nsis
rustup target add x86_64-pc-windows-gnu
python3 scripts/bundle_portable.py
python3 scripts/bundle_portable.py --windows
```

The AppImage, NSIS installer and SHA-256 sidecars appear in `dist/`. `--offline` is supported with complete source and Cargo caches. Linux and Windows builds statically link OpenSSL, libxml2 and zlib into the worker. Optional engine features requiring PKCS#11, libstoken, PSKC, PC/SC, GSSAPI/Kerberos, libproxy and LZ4 are disabled. Browser SSO and hardware-token flows remain unverified.

Every distributed package contains the applicable licenses and corresponding engine source archives with build recipes. Do not remove those resources from binary distributions.

## GitHub builds and publication

Project repository: [eldarsudden/openconnect-ez](https://github.com/eldarsudden/openconnect-ez).

The Desktop builds workflow runs on pushes, pull requests and manual dispatch. It checks publication contents, validates workflows with actionlint and scans the complete Git history with Gitleaks. It builds Apple Silicon and Intel macOS packages and runs formatting, Clippy, tests and AppImage packaging on Ubuntu 22.04 x86_64. The Ubuntu job verifies extraction, relocation and the VPN worker with a loopback fixture. The Fedora check exercises engine and helper lookups from the same image. Version tags build Windows, and manual runs can include it with `build_portable`. A native Windows job installs the release installer and checks the engine, helper and Wintun signature. The diagnostics run without connecting to a VPN or accessing real credentials. macOS tests use `python3 scripts/test_macos.py` to ad-hoc sign test executables for the helper signature checks.

Actions are pinned by commit SHA, the workflow token has read-only contents permission, and checkout does not persist Git credentials. Build jobs use GitHub-hosted runners and require no repository secrets. CI artifacts expire after 14 days. Version tags matching Cargo.toml publish both macOS DMGs, the Linux x86_64 AppImage, the Windows x86_64 installer and their checksums after the platform checks pass. The release job receives contents-write permission. Keep engine licenses and sources in every artifact.

To prepare a clean source archive without caches, local notes, profiles or built applications:

```sh
python3 scripts/prepare_publication.py --check
python3 scripts/prepare_publication.py
```

`dist/OpenConnect-EZ-source.zip` contains only allowlisted source files, including Cargo lockfiles, icons and licenses. The guard checks common token/private-key patterns, local home paths, tracked files outside the allowlist, download checksums/HTTPS and Action SHA pins. It is not a comprehensive secret scanner or security audit. Run an independent secret/dependency scan and review the staged diff before publishing. See [CONTRIBUTING.md](../CONTRIBUTING.md).

## Development checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
python3 scripts/test_macos.py
python3 scripts/prepare_publication.py --check
```

Use `cargo test --locked` for Linux tests. The macOS runner signs test executables before checking helper identity, including on Intel.

Tests use fixture processes and environment inspection without changing host routes or DNS. PTY tests use `/usr/bin/python3`; they do not invoke sudo or start a real VPN. Cyrillic fixtures intentionally verify UTF-8 and font handling. `--check-engine` and `--check-helper` are headless packaging checks; `--check-authorization` is a separate manual diagnostic that requests real OS authorization. `--check-keychain` uses a disposable credential and may prompt for access. UI previews should use an isolated configuration/home.

On Unix, pass the path to the packaged worker to `scripts/test_library_worker.py` to check the library frontend with a loopback TLS gateway. The fixture checks AnyConnect password, retry, OTP, group selection, username entry, both certificate decisions and cancellation. It also checks GlobalProtect password authentication. It ends before tunnel setup.

The GUI version comes from Cargo.toml and is shown in Settings and `--version`. macOS packaging copies it into CFBundleShortVersionString and checks the match; CFBundleVersion is incremented separately. See [CHANGELOG.md](../CHANGELOG.md).

GitHub release descriptions come directly from the matching version section in CHANGELOG.md. Preview the current description with `python3 scripts/release_notes.py`; CI rejects missing, empty or duplicate sections. Include all changes since the last published release in that section.

## Experimental Linux and Windows installation

### Linux AppImage

The x86_64 AppImage targets systems with glibc 2.35 or newer and uses the host's GTK 3 and desktop graphics stack. For the tray, install an AppIndicator or Ayatana AppIndicator library and use a desktop with StatusNotifierItem support. GNOME may need an AppIndicator extension. VPN use requires `pkexec`, a graphical polkit agent, TUN support and network utilities such as `ip`. Saving VPN passwords requires `secret-tool` and a Secret Service provider such as GNOME Keyring.

To open the interface directly, verify the release checksum, run `chmod +x` on the AppImage and launch it as your user. Use `--appimage-extract-and-run` when FUSE is unavailable.

For VPN use, extract the verified release under a root-owned directory and run the installed entrypoint as your user. The temporary polkit helper checks the ownership and permissions of the installed executable and engine. In the directory containing the download and its checksum, set `version` to the release version and use a fresh installation directory:

```sh
version=0.4.7
image="OpenConnect-EZ-${version}-linux-x86_64.AppImage"
checksum="$PWD/$image.sha256"
install_dir="/opt/openconnect-ez-$version"
sha256sum --check "$checksum" &&
  sudo mkdir -m 0755 "$install_dir" &&
  sudo install -o root -g root -m 0755 "$image" "$install_dir/$image" &&
  (cd "$install_dir" && sha256sum --check "$checksum") &&
  sudo sh -c 'cd "$1" && "./$2" --appimage-extract >/dev/null' sh "$install_dir" "$image"
```

Launch `/opt/openconnect-ez-0.4.7/squashfs-root/AppRun` as your normal user. Quit before switching versions so the current network session can clean up. Native VPN and desktop integration remain experimental.

### Windows installer

Run the x86_64 NSIS installer and keep the installation in a protected directory such as Program Files. Open the installed app as your normal user. The app uses a temporary UAC helper and stores VPN credentials in Credential Manager. The engine uses a hidden native console, checks `ENABLE_ECHO_INPUT` before secret input, and disconnects with Ctrl+C. Wintun is included. The installer is unsigned, and native VPN and UAC behavior remain experimental.
