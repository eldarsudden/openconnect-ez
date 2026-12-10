# Configuration and behavior

For installation, first-launch approval and system authorization, see [macOS setup](../MACOS.md).

## Profiles and manual input

Add a profile with a full HTTPS URL such as `https://vpn.example.com`; select the protocol and fill in the login fields. To remember the VPN password, enable its credential-storage checkbox and save the profile. Otherwise the password is held temporarily in memory.

Use the menu button beside OpenConnect EZ to collapse the profiles sidebar into a narrow icon rail. Connection settings and Session output expand into the freed space. The menu button restores the previous sidebar width; Add profile and Settings remain stacked at the bottom, with text labels in the expanded sidebar and icon-only buttons with hover labels in compact mode. Compact mode hides the title and caption.

Click Connect and follow the sign-in dialogs. Passwords and other secrets are masked. Choose a group from the options supplied by the gateway. The VPN password dialog offers the profile password when one is available. Session output displays diagnostic messages.

Closing the main window hides it in the tray and keeps the VPN running. Use the tray menu or Dock icon to show it. Disconnect interrupts OpenConnect; Quit and Command-Q wait for its network cleanup before exiting. A stalled engine can delay shutdown; there is no unconditional forced kill.

In **Settings → Appearance**, choose how to color-code the tray icon.

- **None** uses monochrome symbols and is the default.
- **Icon** colors the connection symbol.
- **Background** places a white symbol on a rounded, colored background.

The active colors are amber while connecting, authenticating, reconnecting or stopping, green for a connected tunnel, and red for failure. **Background** uses gray while disconnected. Tunnel state follows session-specific network-script events.

## Application information and updates

**Settings → About & updates** shows the app and bundled libopenconnect versions, the profiles path and links to GitHub and Releases. The **System authorization** section shows whether the temporary helper is ready. **Check for updates** makes one bounded HTTPS metadata request for the latest stable GitHub release. It runs in a worker thread only when clicked; no check or download happens at startup. No GitHub token, VPN profile or credentials are sent.

When a newer version is available, Settings shows release notes and the matching macOS DMG and SHA-256 links. Downloads open in the browser. Verify the checksum, use Quit OpenConnect EZ and wait for VPN cleanup, then replace the app from the DMG. Profiles and Keychain credentials stay in their existing locations. This is a manual installation; the application does not replace itself or request updater administrator privileges. Network errors leave the current application usable, with the Releases link available as a fallback.

The connection clock uses `HH:MM:SS` in the window and tray; hours continue past 24. On macOS, Metal uses a short frame queue and memory-oriented allocations. Hidden/minimized windows release their Metal surfaces and renderer resources, and skip building profile, settings and output widgets, while session output, helper/tray events, OTP and graceful shutdown continue in the background. Opening the window restores the renderer and live textures; OTP also restores and focuses the interface.

## Authentication

Batch mode settings belong to each profile. Default Password prompt is `Password:` and default OTP prompt is `Response:`. They must differ. Matching ignores case and surrounding whitespace but otherwise requires the whole prompt. Existing saved settings are not silently migrated.

If the server prints an instruction such as `Enter OTP code` before `Response:`, set OTP message to `Enter OTP code` and OTP prompt to `Response:`. A nonempty OTP message must match the immediately preceding nonempty line. Old messages elsewhere in the log do not qualify. With an empty OTP message only the prompt is matched; use a message when `Response:` is also used for other authentication steps.

The username and group are passed to the VPN session without shell interpolation. Batch mode matches the password and OTP fields reported by libopenconnect for the selected protocol. Batch mode sends the VPN password at the configured prompt with echo disabled. If OpenConnect reports `Login error.` immediately before asking for the VPN password again, Batch mode retries once automatically. A further rejection opens a dialog for manual entry. Unknown prompts, PINs and password changes remain manual. The administrator password is never part of Batch mode.

Sign-in requests restore the main window. An OTP request opens a masked dialog. Send OTP or Enter submits it; Cancel, Escape or closing the main window cancels the connection. Sending OTP alone does not hide the window. Settings → Connection → Minimize on successful connect hides it once after confirmed tunnel setup when enabled; showing it manually does not trigger repeated hiding.

In Settings → Connection, select a saved Batch mode profile under Startup profile and enable Connect automatically on startup. Startup makes one connection attempt after helper authorization and hides the window if a tray is available. A sign-in request that needs a response restores the window. Connection failure shows diagnostics. Removing the profile or disabling its Batch mode/password storage disables startup connection when saved.

## Connection behavior

The **Connection behavior** section is inside **Connection settings** and collapsed by default. Settings belong to each profile and can be changed while disconnected. Leave a numeric field empty to use its displayed OpenConnect/server default. Enter a number to override it, or clear the field to restore the default. Existing profiles keep their behavior.

| Setting | Default | Custom values and effect |
| --- | --- | --- |
| DPD interval | Server default | 2–3600 seconds; passes `--force-dpd` to check peer reachability at the chosen interval. |
| Reconnect timeout | 300 seconds | 0–86400 seconds; passes `--reconnect-timeout` to set the retry window after a recoverable connection loss. Zero allows one immediate attempt without further retries. |
| Tunnel MTU | Automatic | 576–65535 bytes; passes `--mtu` to request a tunnel packet size from the server. IPv6 requires at least 1280. Reduce only when troubleshooting stalled transfers or unreachable sites. |
| Disable DTLS / UDP | Off | Passes `--no-dtls` to disable DTLS/ESP and use TLS when UDP is blocked or unstable. This may reduce performance. |

DPD and transport keepalive are different from user traffic. A custom DPD interval does not guarantee prevention of a server idle timeout. OpenConnect uses the server's transport keepalive settings; there is no separate keepalive-interval option in the bundled version. Server idle/session limits remain under the VPN administrator's control. A server disconnect such as `Idle Timeout` followed by `BYE` / `Server request` can require a new login and OTP; the reconnect timeout does not force a new authenticated session.

These controls use the unchanged bundled engine. See the [OpenConnect manual](https://www.infradead.org/openconnect/manual.html) and [Cisco's explanation of DPD, keepalive and inactivity timers](https://www.cisco.com/c/en/us/support/docs/security/anyconnect-secure-mobility-client/116312-qanda-anyconnect-00.html).

## Certificates, routes and DNS

OpenConnect checks certificates against the bundled Mozilla CA set. The worker disables the OpenSSL system trust store for the VPN session. A profile's custom CA file replaces the bundled set. Certificates from macOS Keychain are not imported automatically.

Always trust this server's certificate is **off by default**. Enabling it automatically accepts OpenConnect's exact untrusted-certificate prompt only for the profile hostname. This can accept expired, untrusted or hostname-mismatched certificates. For manual confirmation, the certificate dialog shows the server, verification error and fingerprint. Accept for this session grants trust for the current connection. Reject stops authentication. Redirects to other hostnames require their own confirmation. Prefer a valid certificate or an explicit corporate CA.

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

The Debug checkbox in the Session output header enables OpenConnect verbose output (`--verbose`, equivalent to `-v`). It defaults to off and is saved with each profile using Save or Connect. Change it while disconnected; it applies to subsequent connections and does not enable HTTP traffic dumps. The same in-memory output limit applies.

The privileged helper accepts validated profiles, not arbitrary binaries or commands. Unix IPC uses private sockets and peer checks; macOS also checks signatures and runs a protected copy of the signed app. Linux checks root ownership and write permissions of the installed runtime. Windows uses local named pipes with ACLs, peer PID checks, nonces and a protected runtime snapshot. Loss of the GUI initiates graceful cleanup. A helper/system crash can leave cleanup incomplete or a temporary runtime snapshot behind. Quit before updating the application.

See [SECURITY.md](../SECURITY.md) for reporting and remaining limitations.
