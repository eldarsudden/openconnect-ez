# Changelog

## Unreleased

## 0.4.8 — 2026-12-21

- Distribute Linux x86_64 as an AppImage built on Ubuntu 22.04. Bundle libxml2 and zlib with the VPN worker. VPN authorization uses a root-owned extraction of the AppImage.
- Include the experimental Windows x86_64 installer and its SHA-256 checksum in GitHub releases. The release workflow checks the installed engine, helper and Wintun signature on Windows.
- Put Connect and Disconnect above Show OpenConnect EZ in the tray menu.
- Download the same pinned zlib archive from its versioned upstream GitHub release.

## 0.4.6 — 2026-12-15

- Include the dialog improvements prepared in 0.4.5: use one-line `Profile - Window title` headings and right-aligned authentication actions with the shared control style.

- Store the experimental Windows helper runtime under the machine-wide ProgramData folder resolved through Windows, retaining its administrator-only ACL and cleanup on helper exit. Linux continues to use its protected installed runtime.

- Keep the privileged macOS runtime snapshot under `/private/var/run` instead of temporary storage so long-running sessions retain their disconnect scripts. Preserve root-only permissions, signature verification, and cleanup when the helper exits.

## 0.4.5 — 2026-12-11

- Format all profile-related dialog headings, including deletion confirmation, as "Profile - Window title" on one row, with truncation and a full-title tooltip.
- Align authentication dialog actions to the right, with Cancel or Reject before the primary action, using the shared application control style.

## 0.4.4 — 2026-12-10

- Run all seven supported VPN protocols through bundled libopenconnect 9.21. Installers include the session worker, the CA bundle, the upstream network script, and corresponding sources.
- Open dedicated dialogs for VPN sign-in fields, group choices, and certificate decisions. Session output displays the log. Batch mode offers one matching password retry and keeps OTP manual.
- Organize Settings into Appearance, Connection, System authorization, and About & updates. The window is draggable, Close stays visible while settings scroll, and About & updates shows the bundled libopenconnect version.
- Order the connection header actions as Delete profile, Save profile, and Connect or Disconnect.
- Publish packages for Apple Silicon and Intel macOS and Linux x86_64. Windows remains experimental.

## 0.4.3 — 2026-12-10

- Organize Settings into Appearance, Connection, System authorization, and About & updates. Align controls with the rest of the app and keep Close visible while settings scroll.

## 0.4.2 — 2026-12-10

- Show VPN sign-in fields, group options and server certificate decisions in dedicated dialogs. Session output displays the log.
- Offer the profile VPN password from the matching password dialog and keep OTP and other secondary fields manual.

## 0.4.1 — 2026-12-10

- Run all supported VPN protocols through the bundled libopenconnect 9.21. Installers no longer include the OpenConnect command-line executable.
- Use library authentication callbacks for password, OTP and certificate prompts across VPN protocols.

## 0.4.0 — 2026-12-09

- Run Cisco AnyConnect sessions through the bundled libopenconnect 9.21 in a Rust process launched by the temporary system helper. Other VPN protocols continue to use the bundled OpenConnect command-line client.
- Read AnyConnect authentication requests from library callbacks. Batch mode retries the VPN password once after a matching login rejection, then offers manual entry. OTP remains manual.
- Include the session process and its source and build instructions in installers. The release workflow publishes macOS and Linux packages. Windows builds remain experimental.

## 0.3.10 — 2026-12-09

- Retry the VPN password once in Batch mode when OpenConnect reports a login error and repeats the configured password prompt. Open a manual password dialog if the retry is rejected and the password prompt returns.

## 0.3.9 — 2026-12-04

- Offer None, Icon, and Background tray color modes. Background uses a white symbol on a rounded status-colored pill.
- Keep the profiles sidebar toggle at the same top-left position when collapsing or expanding the panel.

## 0.3.8 — 2026-12-04

- Add Material Design Icons to Send, Use VPN password and Clear session output. Place the Clear icon before Debug and add a tooltip to the VPN password action.
- Use a monochrome tray icon by default. Allow color-coded states in Settings.

## 0.3.7 — 2026-12-04

- Show Connect in the tray menu when no VPN session is running. It uses the selected profile and follows the same availability rules as the Connect button in the main window. The tray switches to Disconnect while a session is running.
- Add a 12 px gap between the connection status and Connection settings.

## 0.3.6 — 2026-12-03

- Isolate macOS process/PTY tests and retry transient disk-image service busy errors during DMG creation.

- Add a collapsible profiles sidebar with vector menu-open/menu-close controls. Connection settings and Session output fill the freed width; expanding restores the previous sidebar width.
- Keep Add profile and Settings stacked vertically, with text labels in expanded mode and compact icons in the 44 px rail. Hide the title and caption in compact mode and show one tooltip per icon button.
- Standardize buttons and single-line text inputs at 28 px high, center field text vertically, and align form labels, the sidebar title and menu icon.
- Use matching 12 px top/bottom sidebar footer insets and a 12 px top inset above Session output. Align settings, status/error text and connection buttons to the same right inset.
- Reserve a scrollbar gutter with a 4 px gap beside profiles and inset sidebar buttons so hover/focus outlines remain fully visible.
- Include the profile name in the Connection heading and preserve the active session name while connected.
- Record UI style requirements directly in AGENTS.MD.
- Update pinned CI actions, SVG tooling and the vendored renderer locking dependency.

## 0.3.5 — 2026-12-03

- Load DejaVu Sans and Mono on Linux and declare the font package dependency to preserve Cyrillic and interface symbols.
- Build and test Linux x86_64 on Ubuntu 24.04 in regular CI, verify installation of the bundled .deb, and publish it with SHA-256 checksums alongside macOS release packages. Native VPN, polkit and desktop integration remain unverified.
- The Linux package added to this release was built from [18a1165](https://github.com/eldarsudden/openconnect-ez/commit/18a11651b4ad96ebd1f9f7b386b4b5326d18d6dd); the original macOS packages remain unchanged.
- Nest the collapsed Connection behavior section inside Connection settings.
- Add a per-profile Debug checkbox in Session output to enable verbose OpenConnect logging for subsequent connections; default to off.

## 0.3.4 — 2026-12-03

- Make long profile lists vertically scrollable, keep sidebar actions pinned, and reveal newly added profiles.
- Use Metal on macOS with a shorter frame queue, low-power adapter preference and memory-oriented allocations; retain OpenGL on Linux and Windows.
- Release macOS Metal surfaces, renderer and device resources while hidden/minimized, and restore cached textures when reopened.
- Skip building hidden or minimized profile/settings/output widgets while continuing VPN, helper, tray, OTP and shutdown processing.
- Add GitHub/Release links and an on-demand stable-version check in Settings, with architecture-specific DMG downloads through the browser.
- Keep settings text clipped above the pinned Session output panel, with a clear gap between the sections.
- Replace Custom checkboxes with optional numeric fields and default placeholders; vertically align form labels and fields.
- Keep the Password field at the same height as the other text fields.
- Display connection duration as HH:MM:SS, including durations longer than 24 hours.
- Generate intermediate icon PNGs under the ignored target directory instead of source assets.

Packages are ad-hoc signed, without Developer ID or notarization. See the [macOS installation instructions](https://github.com/eldarsudden/openconnect-ez/blob/main/MACOS.md) for checksum verification and first launch.

## 0.3.3 — 2026-12-03

Publication was cancelled before packages were released; its changes ship in 0.3.4.

## 0.3.2 — 2026-12-03

- Add a collapsed per-profile Connection behavior section for DPD interval, reconnect timeout, tunnel MTU and DTLS/UDP control, preserving existing defaults.
- Distribute macOS builds as compressed read-only DMG images with an Applications shortcut, first-launch instructions and SHA-256 checksums.
- Verify the app inside the mounted image before publishing the package.

## 0.3.1 — 2026-12-02

- Sign macOS test binaries ad-hoc before running helper identity checks, including on Intel; preserve the signature checks themselves.
- Allow a bounded 15 seconds for the fixture cleanup process to exit on loaded CI runners.
- Document the per-app `xattr` quarantine-removal alternative alongside Open Anyway.

## 0.3.0 — 2026-12-02

The initial tag's Intel checks failed before package publication; no binary release was published.

- Add experimental Linux adapters for polkit, Secret Service and GTK/AppIndicator, and Windows adapters for UAC, Credential Manager and a hidden console.
- Add platform-specific configuration paths and bundled unchanged OpenConnect engine builds, Linux `.deb` and Windows NSIS packaging, and GitHub CI. Native connections and complete target-platform behavior remain unverified.
- Prepare public source export, publication checks, English documentation and restricted, SHA-pinned build workflows. Keep local work history and build output outside the publication set.
- Add Apple Silicon/Intel macOS release builds, checksum files and first-launch instructions for ad-hoc signed packages. Update the bundle helper diagnostic check.
- Keep settings text clipped above the pinned Session output panel, with a clear gap between the sections.
- Replace Custom checkboxes with optional numeric fields and default placeholders; vertically align form labels and fields.
- Display connection duration using English day/hour/minute/second abbreviations.

## 0.2.9 — 2026-12-02

- Use theme-aware `mdi-information-outline` help icons, drawn as vectors without scale-specific PNG textures.
- Restore the main window from hidden or minimized state when the Dock icon is clicked.
- Add 8 px of right padding around the top action buttons.
- Move the VPN password button beside Send; label stored credentials Send saved VPN password.
- Add space below session output so the horizontal scrollbar does not obstruct selection of the last line.

## 0.2.8 — 2026-12-02

- Show profile messages and connection status in one top-right line, with full text on hover.
- Replace Profiles saved with Unsaved changes when editing; remove the duplicate bottom message.

## 0.2.7 — 2026-12-02

- Add Minimize on successful connect, hiding the window once after confirmed tunnel setup.
- Apply identical widget spacing to light and dark themes.

## 0.2.6 — 2026-12-02

- Add optional per-profile OTP message matching immediately before the OTP prompt.
- Reject stale OTP context from earlier output; preserve prompt-only matching when the message is empty.

## 0.2.5 — 2026-12-02

- Change the default OTP prompt to `Response:` without migrating explicitly saved prompts.

## 0.2.4 — 2026-12-02

- Restore and focus the main window for OTP and use a masked modal input inside it.
- Cancel connection when the main window is closed while waiting for OTP.

## 0.2.3 — 2026-12-02

- Retry OTP activation until focus is confirmed and explicitly unhide the macOS app.
- Keep a consistent shared font-atlas limit across viewports to prevent text corruption.
- Add a delayed isolated UI preview for hidden/minimized authentication flows.

## 0.2.2 — 2026-12-02

- Reduce spacing between connection status and profile settings.
- Add a startup connection setting for a saved Batch mode profile, with one attempt after system authorization and separate persistence from profile drafts.
- Add an OTP dialog with cancellation, repeat-request handling and content-based sizing; later moved into the main window in 0.2.4.
- Make profile buttons fill the sidebar width and align settings/output right margins.

## 0.2.1 — 2026-12-02

- Pin Session output and the response field to the bottom; scroll profile settings independently.
- Keep terminal scrolling inside its panel and move Secret help into a tooltip.

## 0.2.0 — 2026-12-02

- Authorize a temporary root helper at app startup and reuse it for connections during the GUI session.
- Preserve PTY interaction, Batch mode, manual OTP and graceful interruption without a permanent service.
- Check IPC peer signatures/UID/PID, use a protected runtime snapshot, acknowledge terminal transfer and clean up when the GUI disappears.
- Add authorization status/retry controls and diagnostics that do not start a VPN.

## 0.1.6 — 2026-12-02

- Preserve automatic VPN password submission after manually answering the fixed administrator prompt.
- Exercise the same manual-answer handler in the PTY regression test.

## 0.1.5 — 2026-12-02

- Add per-profile Batch mode with configurable password and OTP prompts.
- Send a VPN password once from memory or Keychain with terminal echo checks; keep OTP and unknown prompts manual.
- Test prompt matching, secret-free serialization and fixture PTY authentication.

## 0.1.4 — 2026-12-02

- Group primary profile fields in Connection settings, separate from Routes and DNS and Certificates and transport.
- Allow sections to collapse during a session while keeping their fields read-only.

## 0.1.3 — 2026-12-02

- Constrain form width and scroll expanded settings, long fields, output and messages within the window.
- Place the timer beside connection status and test narrow layouts with long content.

## 0.1.2 — 2026-12-02

- Replace Connect with Disconnect in the top-right action area while a session is active.
- Show session messages and duration beside the connection status.
- Allow repeated graceful interruption while stopping, without forced termination.

## 0.1.1 — 2026-12-02

- Add a persistent password field with optional Keychain storage and temporary in-memory use.
- Show the app version in Settings, CLI output and macOS metadata.
- Place Connect, Save profile and Delete profile in the header, with text before MDI icons.
- Confirm deletion by profile name; support Cancel and Escape.
- Add a resizable sidebar, width-adaptive fields and collapsible read-only sections during VPN use.
- Add local timestamps and readable connection duration in the window and tray.
- Reduce unused font loading, font-atlas size and idle repaints.
