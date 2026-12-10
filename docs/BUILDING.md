# Building and development

Run commands from the repository root. To install a ready-made macOS package, see [macOS setup](../MACOS.md).

## Building locally

Pinned components are recorded in `packaging/engine.lock.json` and `packaging/engine-portable.lock.json`: OpenConnect 9.21, OpenSSL 3.5.10, the upstream network scripts and the CA bundle dated 2026-11-05. Windows additionally includes pinned libxml2, zlib and the official Wintun 0.14.1 binary. Downloads, including cache hits, are SHA-256 checked. Upstream engine sources are not modified; executable code is never downloaded at application startup.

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

Build on Linux; Debian 12 is a useful baseline for older glibc compatibility. Packages built on newer distributions can require newer system libraries.

```sh
sudo apt-get update
sudo apt-get install -y build-essential python3 perl cmake pkg-config \
  libgtk-3-dev libayatana-appindicator3-dev libxml2-dev libsecret-tools fonts-dejavu-core \
  gcc-mingw-w64-x86-64 nsis
rustup target add x86_64-pc-windows-gnu
python3 scripts/bundle_portable.py
python3 scripts/bundle_portable.py --windows
```

Output packages and SHA-256 sidecars appear in `dist/`. `--offline` is supported with complete source and Cargo caches. Windows builds statically link OpenSSL, libxml2 and zlib. Optional engine features requiring PKCS#11, libstoken, PSKC, PC/SC, GSSAPI/Kerberos, libproxy and LZ4 are disabled. Browser SSO and hardware-token flows remain unverified.

Every distributed package contains the applicable licenses and corresponding engine source archives with build recipes. Do not remove those resources from binary distributions.

## GitHub builds and publication

Project repository: [eldarsudden/openconnect-ez](https://github.com/eldarsudden/openconnect-ez).

The Desktop builds workflow runs on pushes, pull requests and manual dispatch. It checks publication contents, validates workflows with actionlint and scans the complete Git history with Gitleaks before building Apple Silicon and Intel macOS packages. Linux x86_64 also runs formatting, Clippy, tests and .deb packaging on Ubuntu 24.04 for every push, pull request and manual dispatch. The package is installed on the disposable runner and its engine/helper diagnostics are checked without a VPN connection. Windows jobs run only when explicitly selected during manual dispatch with build_portable. Scanner binaries are version-pinned and SHA-256 checked. A native Windows job checks the engine and helper diagnostics, resource relocation and the Wintun signature. It does not initiate a VPN, request elevation or access real credentials. macOS tests use `python3 scripts/test_macos.py`, which ad-hoc signs each test executable before the helper signature checks (required on Intel too).

Actions are pinned by commit SHA, the workflow token has read-only contents permission, and checkout does not persist Git credentials. Build jobs use GitHub-hosted runners and require no repository secrets. CI artifacts expire after 14 days. Version tags matching Cargo.toml publish macOS DMGs, the experimental Linux x86_64 .deb and their checksums to GitHub Releases after both macOS architectures and Linux pass; only the release job receives contents-write permission. The macOS artifact contains a DMG and its SHA-256 sidecar; the disk image preserves executable permissions and signatures. Keep engine licenses and sources in every artifact.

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

CI Linux packages target Ubuntu 24.04 x86_64; older distributions are not supported by these binaries. Linux packages install into `/opt/openconnect-ez` and depend on DejaVu fonts for Cyrillic and interface symbols. Install the `.deb` with `sudo apt install ./OpenConnect-EZ-<version>-linux-x86_64.deb`. A graphical polkit agent and a Secret Service provider, such as GNOME Keyring, are needed for authorization and password storage. GNOME also needs AppIndicator shell support for the tray. Without an available tray the app must not hide into an inaccessible window.

Windows packages use an administrator-run NSIS installer and a temporary UAC helper. Keep the installation in a protected directory such as Program Files: the elevated helper rejects a user-writable application/runtime. The GUI stays unprivileged; VPN credentials use Credential Manager. The engine uses a hidden native console, checks `ENABLE_ECHO_INPUT` before secret input, and disconnects with Ctrl+C. Wintun is included; the application's installer is not currently Authenticode-signed.
