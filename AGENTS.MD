# OpenConnect EZ

Use English for repository documentation and user-facing text. Cyrillic test
fixtures are allowed and must continue to verify UTF-8 support. Communicate with
the user in their preferred language. Do not spawn agents unless requested.

## Architecture

- Rust edition 2024, egui/eframe, native GUI without Qt or a web frontend.
- Keep OpenConnect unchanged. Do not reimplement VPN protocols, TLS,
  authentication or tunnel management in Rust.
- Ship the engine, dependencies, CA bundle, unmodified upstream vpnc-script,
  applicable licenses and corresponding sources in every application package.
  End users must not need Homebrew or a separate OpenConnect installation.
- Pin versions, URLs and SHA-256 in packaging/engine*.lock.json. Verify official
  upstream releases before updating. Never download code at GUI startup.
- Run the GUI without elevation and use a temporary elevated system helper.
  Preserve UID/PID/signature/ACL checks, session nonces, bounded IPC frames and
  the protected runtime snapshot. No arbitrary command RPC, permanent service,
  setuid or sudoers changes.
- Launch the session worker with argv, without shell interpolation. Use the
  bundled libopenconnect for every protocol. On Unix libopenconnect interprets
  the network script as a shell command: POSIX-quote every script argument,
  including paths containing spaces and apostrophes.
- Disconnect using SIGINT/Ctrl+C and wait for network cleanup. Closing the window
  hides it in the tray; Quit waits for shutdown. No unconditional SIGKILL.
- Report Connected only after a successful tunnel-setup event from the upstream
  script wrapper with the current session UUID, never merely on process startup.

## Credentials and behavior

- Never serialize passwords or pass them in argv. Use macOS Keychain, Linux
  Secret Service or Windows Credential Manager, with no plaintext fallback.
  Bind credentials to UUID/server/username/group/protocol. Do not save system
  administrator passwords or MFA. Require terminal echo off for secret input.
- Batch mode sends the VPN password to a matching prompt and retries it at most
  once after `Login error.` immediately precedes the same prompt. OTP stays manual.
  When OTP message is configured, require the immediately preceding matching
  nonempty line; Response: alone is insufficient. Leave unknown prompts manual.
- Always trust certificate is an explicit per-profile opt-in, default false.
  Confirm only the exact OpenConnect prompt for that profile's hostname. Do not
  disable TLS validation globally. Use the bundled CA set by default.
- Routes and DNS have independent server/manual modes. Validate CIDR, IP and
  domains; use one settings snapshot for all hooks. Do not modify upstream.
- Save configuration atomically with Unix directory/file modes 0700/0600. Do not
  overwrite corrupt or unknown configuration. Keep session output bounded in
  memory and off disk; do not promise complete erasure of all memory copies.
- Preserve UTF-8/ANSI streaming, Cyrillic support, light/dark/system themes,
  hidden-window updates and graceful network cleanup. Do not use LC_ALL=C for
  VPN sessions. Set the runtime application icon through ViewportBuilder too.
- Do not introduce names, links, identifiers or provenance references to the
  previous GUI project in source, documentation, metadata or resources.
  Preserve all applicable license obligations.

## UI style requirements

- Use `Profile - Window title` for all profile-related dialog headings (for
  example, `Connection - Login failed`). Keep the heading on one line with
  truncation and a full-title tooltip, using the shared heading helper.

- Treat these rules as requirements for all future UI changes. Use shared
  constants and helpers for repeated dimensions instead of per-widget offsets.
  Dimensions below are egui logical pixels and must scale with display DPI.
- Use a consistent 28 px height for buttons throughout the application, including
  profile actions, session controls, settings, confirmation dialogs and OTP.
  Use the same height for all single-line text inputs, including passwords,
  numeric overrides and OTP; center their text vertically. Multiline inputs may
  grow with their content. Keep labels and controls centered on the same row.
- Use a 12 px top inset above the sidebar footer actions and Session output
  header. Match the sidebar footer bottom inset to its top inset; calculate its
  height from actual content without surplus blank space. Align connection
  buttons, status/error text and settings fields to the same right content inset.
- Center the sidebar title and menu icon on the same horizontal axis. Use vector
  menu-open/menu-close icons. Collapsing the sidebar must reclaim its width for
  connection settings and Session output; expanding must restore its prior width.
- The compact sidebar is 44 px wide and hides the application title, profile
  list and footer caption. Keep Add profile and Settings as vertically stacked
  28 x 28 px icon buttons, matching the menu button. In expanded mode, retain
  their visible text labels and full-width button layout. Each icon-only control
  needs an accessible label and exactly one hover tooltip.
- Keep sidebar actions pinned while long profile lists scroll. Reserve space
  for the scrollbar with a 4 px gap from profile buttons. Inset profile buttons
  and expanded footer buttons by 2 px on each side so hover and focus outlines
  remain fully visible; do not widen the compact sidebar to accommodate this.
- Bound and scroll settings independently of Session output. Section headings,
  expanded content and hover/focus outlines must not overlap adjacent panels or
  be clipped at their sides. Keep consistent gaps around panel dividers.
- Show the connection heading as `Connection - <profile name>`; use the active
  session's profile name while connected. Format the connection timer HH:MM:SS.
- Keep Connection behavior collapsed by default inside Connection settings.
  Optional numeric overrides use empty fields with default-value hints, without
  a separate Custom checkbox. Keep the Debug checkbox in Session output and
  persist its value per profile.
- Preserve the same geometry in light, dark and system themes and across native
  platforms. Check expanded/compact sidebars, narrow windows, long profile names,
  overflowing lists, hover/focus outlines and OTP when changing shared styles.
  UI previews must use isolated test profiles without starting a real VPN.

## Builds and publication

- Cargo.toml is the GUI version source; update Cargo.lock with version changes.
  Increase CFBundleVersion in packaging/Info.plist for each release and maintain
  CHANGELOG.md. Generate GitHub release descriptions from that version's
  CHANGELOG.md section using scripts/release_notes.py. Engine and GUI versions are independent.
- Build macOS with scripts/bundle.sh without Homebrew or system package changes.
  Only macOS system dylibs are allowed for the engine; link OpenSSL statically.
- Build Linux and Windows using scripts/bundle_portable.py on Linux, with MinGW
  for Windows x86_64. Native VPN/UAC/polkit scenarios remain unverified. A passing
  build alone does not make these experimental ports a tested release.
- Exclude target, dist, local notes, profiles, logs and secrets from Git. Local
  work history is kept in ignored .local/ and is not public documentation.
- Run cargo fmt --check; cargo clippy --locked --all-targets -- -D warnings;
  cargo test --locked; python3 scripts/prepare_publication.py --check.
- After macOS packaging changes run verify_bundle.py (bundle.sh invokes it).
  Ad-hoc signing does not replace Developer ID and notarization. Do not initiate
  a real VPN connection without a user request.
