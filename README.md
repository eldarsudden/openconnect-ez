# OpenConnect EZ

A native Rust desktop client for [OpenConnect](https://www.infradead.org/openconnect/). The app bundles libopenconnect and its dependencies for every supported protocol. No Homebrew or separate OpenConnect installation is needed.

Releases include macOS packages for Apple Silicon and Intel, an experimental Linux x86_64 AppImage, and an experimental Windows x86_64 installer. See the [Linux and Windows installation instructions](docs/BUILDING.md#experimental-linux-and-windows-installation) for VPN setup.

## Features

- Saved profiles for AnyConnect, GlobalProtect, Pulse, Network Connect, Fortinet, F5 and Array.
- Password storage in the system credential store, optional Batch mode and manual MFA/OTP.
- Per-profile routes, DNS, client certificates and CA settings.
- Tray controls, connection status and duration, and light/dark/system themes.
- UTF-8 support.

OpenConnect handles VPN protocols, TLS and tunnel management without modifications.

## Download and documentation

- [Releases](https://github.com/eldarsudden/openconnect-ez/releases) — macOS, Linux and Windows packages and checksums.
- [macOS setup](MACOS.md) — installation, first launch without notarization, `xattr` and troubleshooting.
- [Configuration](docs/CONFIGURATION.md) — profiles, authentication, certificates, routes, DNS and stored data.
- [Building and development](docs/BUILDING.md) — local builds, GitHub Actions and experimental ports.
- [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md).

## License

GPL-2.0-only. See [LICENSE](LICENSE). Bundled components retain their licenses; icon attribution is in [assets/README.md](assets/README.md).
