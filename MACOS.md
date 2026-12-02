# Installing and opening OpenConnect EZ on macOS

The macOS packages are **ad-hoc signed, without Developer ID or notarization**. macOS can block the first launch. Ad-hoc signing checks bundle integrity; it does not verify the publisher's identity or constitute Apple approval. Only make an exception if you trust this project's release.

## Download and verify

1. Open the project's [Releases page](https://github.com/eldarsudden/openconnect-ez/releases).
2. In Apple menu → About This Mac, check the chip/processor. Download the `.dmg` labeled `macOS-arm64` for Apple Silicon (M-series), or `macOS-x86_64` for Intel. Download the matching `.sha256` file too. GitHub's automatic Source code archives are for developers, not installable apps.
3. Put both files in the same folder and verify the checksum in Terminal. For the Apple Silicon 0.3.2 package:

   ```sh
   cd ~/Downloads
   shasum -a 256 -c OpenConnect-EZ-0.3.2-macOS-arm64.dmg.sha256
   ```

   For Intel, replace `arm64` with `x86_64`. Continue only if the result is `OK`. A checksum verifies the download against the release's file; it does not prove that the publisher or repository is trustworthy.

4. Double-click the `.dmg` to mount it. Drag `OpenConnect EZ.app` onto the Applications shortcut, then eject the disk image. The image also contains `START-HERE.txt`. Keep the complete app intact; do not extract or replace its internal helper/resources. OpenConnect, CA certificates, licenses and corresponding sources are included. Homebrew is not required.

You can optionally check the installed bundle's internal signature:

```sh
/usr/bin/codesign --verify --deep --strict --verbose=2 "/Applications/OpenConnect EZ.app"
```

This should succeed for an intact app. It is an integrity check, not notarization. An assessment tool such as `spctl` may still reject an ad-hoc signed app under Gatekeeper policy.

## Allow the first launch

For an ordinary warning that the developer cannot be verified or Apple cannot check the app:

1. Try to open `OpenConnect EZ.app` once and dismiss the warning.
2. Open Apple menu → System Settings → Privacy & Security. Scroll to Security and find the notice for OpenConnect EZ.
3. Click **Open Anyway**, confirm using your Mac login or Touch ID, and choose **Open** if another confirmation appears.
4. Open the app normally on later launches. A newly downloaded update may require approval again.

On macOS 12, use System Preferences → Security & Privacy → General → Open Anyway. These steps follow [Apple's instructions for opening an unnotarized app](https://support.apple.com/en-us/102445). The wording can vary by macOS version. This is a per-app exception; there is no need to disable Gatekeeper globally or remove quarantine from every downloaded file.

If Open Anyway is absent, repeat the blocked launch and check the settings promptly. A managed/work Mac may prohibit exceptions; ask its administrator. If macOS says the application will damage your computer, has known malware or was moved to the Trash, stop and investigate rather than treating that as the usual developer warning.

## Terminal alternative: remove quarantine for this app

After verifying the release checksum and trusting the download, you can remove the quarantine attribute from this specific app instead of using Open Anyway:

```sh
xattr -r -d com.apple.quarantine "/Applications/OpenConnect EZ.app"
open "/Applications/OpenConnect EZ.app"
```

This changes only the quarantine attribute for the named app and its contents; it does not disable Gatekeeper system-wide. If the attribute is already absent, `xattr` may report `No such xattr`. A managed Mac can still enforce restrictions.

Developer ID and notarization are not required for this manual procedure. The distributed app retains its free ad-hoc signature: the helper uses it for peer/bundle validation. Removing quarantine does not create, repair or replace that signature. Do not remove all extended attributes or re-sign the bundle to work around an integrity failure.

## Administrator authorization and VPN login

After the GUI opens, macOS requests administrator approval for the temporary privileged VPN helper. The dialog may identify `osascript`, the system authorization launcher. This is separate from Gatekeeper approval and from your VPN login. The GUI remains unprivileged; no permanent service or sudoers rule is installed.

Enter your Mac administrator password only in the macOS authorization dialog. Enter the VPN password and MFA/OTP in the app. The app does not save the administrator password. Keychain access may produce a separate system dialog, especially after updating an ad-hoc signed build.

Add a profile, select the protocol and server, fill in the login fields and connect. A saved VPN password is optional. See the [authentication instructions](docs/CONFIGURATION.md#authentication) for Batch mode and OTP.

Closing the window keeps the VPN running in the tray. Use Disconnect to stop the session. Use Quit OpenConnect EZ before replacing or removing the application, and wait for network cleanup.

## Troubleshooting

- **Wrong CPU type / incompatible architecture:** download the package matching your Mac's chip.
- **Damaged or incomplete bundle / signature failure:** verify the download, remove that incomplete copy and copy the app again from the verified DMG. Do not repair it by re-signing or editing the bundle; the helper checks signatures.
- **Authorization cancelled:** open Settings in the app and retry Authorize for this app session.
- **Keychain access denied after an update:** review the macOS Keychain prompt for this app. Never paste passwords into issue reports.
- **Certificate rejected:** check the server name, certificate validity and your corporate CA. The Always trust option weakens validation and is off by default.
- **Cannot connect:** inspect Session output and redact server addresses, usernames and authentication details before sharing it. A green icon confirms tunnel setup, not access to every VPN resource.

The deployment target is macOS 12.0. CI validates each build on its runner OS; running on macOS 12 and real VPN interoperability still need separate testing.
