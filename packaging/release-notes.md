macOS release with separate **Apple Silicon (arm64)** and **Intel (x86_64)** packages, built and verified in GitHub Actions.

**First launch:** these packages are ad-hoc signed, without Developer ID or Apple notarization. Follow the [macOS installation instructions](https://github.com/eldarsudden/openconnect-ez/blob/main/MACOS.md), or `START-HERE.txt` inside the archive, to verify the checksum and approve the app in Privacy & Security → Open Anyway. No global Gatekeeper change is needed.

Download the `.tar.gz` matching your Mac and its `.sha256` file. GitHub's Source code downloads are not installable applications.

- Native Rust interface, profile storage, Batch mode and manual OTP, routes/DNS controls and tray operation.
- Bundled unchanged OpenConnect 9.21, static OpenSSL 3.5.10, network scripts, CA bundle, applicable licenses and corresponding sources. No Homebrew requirement.
- English interface/documentation and preserved UTF-8 support.
- Graceful disconnect and a temporary system-authorized helper; the GUI stays unprivileged.

CI checks formatting, Clippy, tests, bundle signatures, checksums, CA parsing, system-only dynamic linkage, helper diagnostics and relocation. It does not connect to a real VPN. macOS 12 is the deployment target, not a separately tested runtime. Linux and Windows ports remain experimental and are not included in this release.
