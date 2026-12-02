macOS release with separate **Apple Silicon (arm64)** and **Intel (x86_64)** DMG images, built and verified in GitHub Actions. Open the image and drag the app onto the Applications shortcut.

This release reduces macOS graphics memory usage with Metal, a shorter frame queue and memory-oriented allocations. Hidden/minimized windows release their Metal surfaces and renderer resources, then restore live textures when reopened. VPN, OTP, tray and graceful cleanup continue in the background.

Settings now includes GitHub links and **Check for updates**. Checking is manual; matching DMG/checksum downloads open in the browser. Quit the app and wait for VPN cleanup before replacing it. The connection clock now uses **HH:MM:SS**.

Long profile lists now scroll vertically while Add profile and Settings remain pinned at the bottom. Newly added profiles are scrolled into view.

Connection behavior uses optional numeric fields with default placeholders instead of Custom checkboxes. Form labels and controls are vertically aligned, Password keeps the same height as the other text fields, and settings text stays clipped above Session output.

**First launch:** these packages are ad-hoc signed, without Developer ID or Apple notarization. Follow the [macOS installation instructions](https://github.com/eldarsudden/openconnect-ez/blob/main/MACOS.md), or `START-HERE.txt` inside the disk image, to verify the checksum and approve the app in Privacy & Security → Open Anyway. No global Gatekeeper change is needed.

Download the `.dmg` matching your Mac and its `.sha256` file. GitHub's Source code downloads are not installable applications.

- Native Rust interface, profile storage, Batch mode and manual OTP, routes/DNS controls and tray operation.
- Bundled unchanged OpenConnect 9.21, static OpenSSL 3.5.10, network scripts, CA bundle, applicable licenses and corresponding sources. No Homebrew requirement.
- English interface/documentation and preserved UTF-8 support.
- Graceful disconnect and a temporary system-authorized helper; the GUI stays unprivileged.

CI checks formatting, Clippy, tests, bundle signatures, checksums, CA parsing, system-only dynamic linkage, helper diagnostics and relocation. It does not connect to a real VPN. macOS 12 is the deployment target, not a separately tested runtime. Linux and Windows ports remain experimental and are not included in this release.
