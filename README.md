# OpenConnect EZ

A native Rust desktop interface for [OpenConnect](https://www.infradead.org/openconnect/), built with egui/eframe. The application bundles the unchanged VPN engine, its runtime dependencies, network scripts, CA certificates, licenses and corresponding sources. End users do not need Homebrew or a separate OpenConnect installation.

macOS is the primary tested platform. Linux and Windows support in **0.3.0 is experimental**: build workflows are prepared, but native VPN connections, UAC/polkit, OTP and tray behavior still need testing on those operating systems. Version 0.3.1 publishes macOS packages; Linux and Windows are not included in that release. A successful CI build is not a VPN interoperability or security certification.

## Features

- Saved profiles for AnyConnect, GlobalProtect, Pulse, Network Connect, Fortinet, F5 and Array.
- Username, authentication group, client certificates, private-key files, custom CA files and optional DTLS disabling.
- One VPN session at a time, interactive terminal output, manual authentication and graceful disconnect.
- VPN passwords in macOS Keychain, Linux Secret Service or Windows Credential Manager; no plaintext password storage.
- Optional Batch mode with exact password/OTP prompts and an optional OTP message; passwords are sent once, OTP is entered manually.
- Startup connection using a saved Batch mode profile and optional minimization after confirmed tunnel setup.
- Independent server-provided or manual routes and DNS settings per profile.
- System, light and dark themes; UTF-8 output and Cyrillic support.
- Tray controls, connection duration and tunnel-state indicators.

The app icon is `mdi-vpn`; tray icons use `mdi-link-variant` and `mdi-link-variant-off`. Neutral means disconnected, yellow means connecting/authenticating/reconnecting/stopping, green means tunnel setup succeeded, and red means failure. Tunnel state comes from session-specific network-script events, not process startup or a connectivity probe.

## Getting started

### macOS

The package targets macOS 12 or later. Native arm64 builds have been checked locally; Intel and macOS 12 runtime compatibility have not yet been verified. CI builds for the architecture of its macOS runner. Download the matching Actions artifact and extract the enclosed `.tar.gz` to preserve executable permissions. Move `OpenConnect EZ.app` to Applications and open it.

**First launch:** macOS packages are ad-hoc signed, without Developer ID or notarization. Follow [Installing and opening on macOS](MACOS.md) for checksum verification and the per-app Privacy & Security → Open Anyway procedure. `START-HERE.txt` is also included in each archive. The project does not disable Gatekeeper automatically.

1. Approve the system authorization dialog for the temporary helper. The GUI itself stays unprivileged. The dialog may identify `osascript`, Apple's authorization launcher.
2. Add a profile with a full HTTPS URL such as `https://vpn.example.com`; select the protocol and fill in the login fields.
3. To remember the VPN password, enable its credential-storage checkbox and save the profile. Otherwise the password is held temporarily in memory.
4. Click Connect. Answer authentication requests in Session output, or use Batch mode. Use Send saved VPN password only at the VPN password prompt. Clear Secret for nonsecret choices such as a group number or `yes/no`; secret input requires terminal echo to be disabled.
5. Closing the main window hides it in the tray and keeps the VPN running. Use the tray menu or Dock icon to show it. Disconnect interrupts OpenConnect; Quit and Command-Q wait for its network cleanup before exiting.

Authorization is scoped to the lifetime of the temporary helper. Subsequent connections in the same app session use that helper. No permanent service or sudoers rule is installed; the administrator password is handled by the OS and never stored by the GUI. A stalled OpenConnect process can delay shutdown; there is no unconditional forced kill.

### Linux and Windows

Linux packages install into `/opt/openconnect-ez`. Install the `.deb` with `sudo apt install ./OpenConnect-EZ-<version>-linux-x86_64.deb`. A graphical polkit agent and a Secret Service provider, such as GNOME Keyring, are needed for authorization and password storage. GNOME also needs AppIndicator shell support for the tray. Without an available tray the app must not hide into an inaccessible window.

Windows packages use an administrator-run NSIS installer and a temporary UAC helper. Keep the installation in a protected directory such as Program Files: the elevated helper rejects a user-writable application/runtime. The GUI stays unprivileged; VPN credentials use Credential Manager. The engine uses a hidden native console, checks `ENABLE_ECHO_INPUT` before secret input, and disconnects with Ctrl+C. Wintun is included; the application's installer is not currently Authenticode-signed.

## Authentication

Batch mode settings belong to each profile. Default Password prompt is `Password:` and default OTP prompt is `Response:`. They must differ. Matching ignores case and surrounding whitespace but otherwise requires the whole prompt. Existing saved settings are not silently migrated.

If the server prints an instruction such as `Enter OTP code` before `Response:`, set OTP message to `Enter OTP code` and OTP prompt to `Response:`. A nonempty OTP message must match the immediately preceding nonempty line. Old messages elsewhere in the log do not qualify. With an empty OTP message only the prompt is matched; use a message when `Response:` is also used for other authentication steps.

The username and group are passed to OpenConnect as normal arguments. Batch mode sends the VPN password once, only at the configured prompt with echo disabled. Unknown prompts, PINs and password changes remain manual. The administrator password is never part of Batch mode.

An OTP request restores the main window and opens a masked modal input. Send OTP or Enter submits it; Cancel, Escape or closing the main window cancels the connection. Sending OTP alone does not hide the window. Settings → Minimize on successful connect hides it once after confirmed tunnel setup when enabled; showing it manually does not trigger repeated hiding.

Settings → Startup connection selects a saved Batch mode profile. Startup makes one connection attempt after helper authorization and hides the window if a tray is available. OTP restores it; connection failure shows diagnostics. Removing the profile or disabling its Batch mode/password storage disables startup connection when saved.

## Certificates, routes and DNS

OpenConnect checks certificates against the bundled Mozilla CA set. `--no-system-trust` prevents accidental dependence on OpenSSL trust files on the build machine. A profile's custom CA file replaces the bundled set. Certificates from macOS Keychain are not imported automatically.

Always trust this server's certificate is **off by default**. Enabling it automatically accepts OpenConnect's exact untrusted-certificate prompt only for the profile hostname. This can accept expired, untrusted or hostname-mismatched certificates. Redirects to other hostnames still require manual confirmation. Prefer a valid certificate or an explicit corporate CA.

Routes and DNS each default to receiving server settings. For manual routes, enter IPv4/IPv6 CIDRs separated by whitespace or commas, for example `10.20.0.0/16` and `2001:db8::/32`. Networks are normalized. An empty manual route list suppresses server/default routes while retaining required tunnel/gateway routes. Explicit `0.0.0.0/0` and `::/0` request full-tunnel routing.

Manual DNS accepts IP addresses and optional search domains. An empty manual DNS list preserves system DNS. DNS servers must be reachable through the chosen routes. One validated settings snapshot is applied before the unchanged upstream network script for connect, reconnect and disconnect.

## Data and security boundaries

Configuration paths:

| Platform | Profile file |
| --- | --- |
| macOS | `~/Library/Application Support/OpenConnect EZ/profiles.json` |
| Linux | `$XDG_CONFIG_HOME/openconnect-ez/profiles.json`, or `~/.config/openconnect-ez/profiles.json` |
| Windows | `%APPDATA%/OpenConnect EZ/profiles.json` |

Unix directories/files use modes `0700`/`0600`. Windows uses the user's inherited ACL and atomic replacement. Corrupt or unknown configuration is not overwritten. Passwords are excluded from JSON and bound in the system credential store to the profile UUID, server, username, group and protocol. Renaming a profile preserves that binding; changing login parameters requires saving a new password. Deleting a profile or clearing password storage and saving removes its stored credential.

Session output is kept only in a bounded in-memory terminal screen (48 × 120). Display timestamps use the local time zone and do not alter prompts. Server output may contain sensitive information. The application does not promise complete erasure of every secret copy in process memory or protection from a compromised OS.

The privileged helper accepts validated profiles, not arbitrary binaries or commands. Unix IPC uses private sockets and peer checks; macOS also checks signatures and runs a protected copy of the signed app. Linux checks root ownership and write permissions of the installed runtime. Windows uses local named pipes with ACLs, peer PID checks, nonces and a protected runtime snapshot. Loss of the GUI initiates graceful cleanup. A helper/system crash can leave cleanup incomplete or a temporary runtime snapshot behind. Quit before updating the application.

See [SECURITY.md](SECURITY.md) for reporting and remaining limitations.

## Building locally

Pinned components are recorded in `packaging/engine.lock.json` and `packaging/engine-portable.lock.json`: OpenConnect 9.21, OpenSSL 3.5.10, the upstream network scripts and the CA bundle dated 2026-11-05. Windows additionally includes pinned libxml2, zlib and the official Wintun 0.14.1 binary. Downloads, including cache hits, are SHA-256 checked. Upstream engine sources are not modified; executable code is never downloaded at application startup.

### macOS

Install Xcode Command Line Tools, Python 3.9+, Perl, make and stable Rust with edition 2024 support. Homebrew is not used.

```sh
sh scripts/bundle.sh
open "dist/OpenConnect EZ.app"
```

The script builds the engine and GUI, signs the bundle ad-hoc, checks signatures, checksums, CA parsing and system-only dylib linkage, and tests relocation to a path containing spaces and an apostrophe. It replaces the previous package only after verification. OpenSSL is static; libxml2, zlib, iconv and other system libraries come from the macOS SDK.

With all sources and Cargo dependencies cached:

```sh
CARGO_NET_OFFLINE=true sh scripts/bundle.sh --offline
```

The application needs the signed complete bundle for elevated VPN use. `cargo run` is useful for interface development, but is not a replacement for a signed installation.

### Linux and Windows x86_64

Build on Linux; Debian 12 is a useful baseline for older glibc compatibility. Packages built on newer distributions can require newer system libraries.

```sh
sudo apt-get update
sudo apt-get install -y build-essential python3 perl cmake pkg-config \
  libgtk-3-dev libayatana-appindicator3-dev libxml2-dev libsecret-tools \
  gcc-mingw-w64-x86-64 nsis
rustup target add x86_64-pc-windows-gnu
python3 scripts/bundle_portable.py
python3 scripts/bundle_portable.py --windows
```

Output packages and SHA-256 sidecars appear in `dist/`. `--offline` is supported with complete source and Cargo caches. Windows builds statically link OpenSSL, libxml2 and zlib. Optional engine features requiring PKCS#11, libstoken, PSKC, PC/SC, GSSAPI/Kerberos, libproxy and LZ4 are disabled. Browser SSO and hardware-token flows remain unverified.

Every distributed package contains the applicable licenses and corresponding engine source archives with build recipes. Do not remove those resources from binary distributions.

## GitHub builds and publication

Project repository: [eldarsudden/openconnect-ez](https://github.com/eldarsudden/openconnect-ez).

The Desktop builds workflow runs on pushes, pull requests and manual dispatch. It checks publication contents, validates workflows with actionlint and scans the complete Git history with Gitleaks before building Apple Silicon and Intel macOS packages. Experimental Linux/Windows jobs run only when explicitly selected during manual dispatch. Scanner binaries are version-pinned and SHA-256 checked. A native Windows job checks the engine and helper diagnostics, resource relocation and the Wintun signature. It does not initiate a VPN, request elevation or access real credentials. macOS tests use `python3 scripts/test_macos.py`, which ad-hoc signs each test executable before the helper signature checks (required on Intel too).

Actions are pinned by commit SHA, the workflow token has read-only contents permission, and checkout does not persist Git credentials. Build jobs use GitHub-hosted runners and require no repository secrets. CI artifacts expire after 14 days. Version tags matching Cargo.toml publish verified macOS packages and checksums to GitHub Releases after both architectures pass; only the release job receives contents-write permission. The macOS artifact contains a tar archive to preserve executable permissions and signatures. Keep engine licenses and sources in every artifact.

To prepare a clean source archive without caches, local notes, profiles or built applications:

```sh
python3 scripts/prepare_publication.py --check
python3 scripts/prepare_publication.py
```

`dist/OpenConnect-EZ-source.zip` contains only allowlisted source files, including Cargo lockfiles, icons and licenses. The guard checks common token/private-key patterns, local home paths, tracked files outside the allowlist, download checksums/HTTPS and Action SHA pins. It is not a comprehensive secret scanner or security audit. Run an independent secret/dependency scan and review the staged diff before publishing. See [CONTRIBUTING.md](CONTRIBUTING.md).

## Development checks

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
python3 scripts/prepare_publication.py --check
```

Tests use fixture processes and environment inspection without changing host routes or DNS. PTY tests use `/usr/bin/python3`; they do not invoke sudo or start a real VPN. Cyrillic fixtures intentionally verify UTF-8 and font handling. `--check-engine` and `--check-helper` are headless packaging checks; `--check-authorization` is a separate manual diagnostic that requests real OS authorization. `--check-keychain` uses a disposable credential and may prompt for access. UI previews should use an isolated configuration/home.

The GUI version comes from Cargo.toml and is shown in Settings and `--version`. macOS packaging copies it into CFBundleShortVersionString and checks the match; CFBundleVersion is incremented separately. See [CHANGELOG.md](CHANGELOG.md).

## License

The GUI is GPL-2.0-only; see [LICENSE](LICENSE). OpenConnect, OpenSSL, network scripts, CA data, Wintun and icon assets retain their respective licenses. Icon attribution is in [assets/README.md](assets/README.md) and the bundled license files.
