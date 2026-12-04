# Icon assets

SVG sources are from [Material Design Icons by Pictogrammers](https://pictogrammers.com/library/mdi/), distributed under Apache-2.0. See `MaterialDesign-LICENSE.txt` and `Apache-2.0.txt`.

- `mdi-vpn.svg`: application icon, generated as PNG, ICNS and ICO. The PNG is also explicitly supplied to eframe at runtime.
- `mdi-link-variant.svg` and `mdi-link-variant-off.svg`: connected/disconnected tray symbols, and Connect/Disconnect buttons. The optional color-coded tray setting uses different colors for tunnel states.
- `mdi-content-save-outline.svg`, `mdi-trash-can-outline.svg`, `mdi-plus.svg` and `mdi-cog-outline.svg`: Save profile, Delete profile, Add profile and Settings.
- `mdi-send.svg`, `mdi-keyboard.svg` and `mdi-broom.svg`: Send, Use VPN password and Clear session output.
- `mdi-information-outline.svg`: reference geometry for the vector help icon drawn by egui at 16 logical points; no PNG textures are needed.
- `mdi-menu-open.svg` and `mdi-menu-close.svg`: reference geometry for the vector profiles sidebar toggle drawn by egui at 24 logical points; no PNG textures are needed.

Button PNGs are generated at 48 × 48 in white and tinted with the current theme's text color. Run `sh scripts/generate_icons.sh` to regenerate assets using `tools/icons`; the generator is not linked into the GUI. Intermediate PNGs are generated under `target/icon-assets/AppIcon.iconset`, outside the source assets and publication set.
