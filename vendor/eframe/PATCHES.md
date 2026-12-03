# Local eframe patch

Based on the crates.io `eframe` 0.33.3 release from
https://github.com/emilk/egui/tree/0.33.3/crates/eframe.
The original `.crate` SHA-256 is
`457481173e6db5ca9fa2be93a58df8f4c7be639587aeb4853b526c6cf87db4e6`.
The upstream MIT and Apache-2.0 licenses are included here.

OpenConnect EZ adds the opt-in `NativeOptions::release_wgpu_on_hide` setting.
On macOS this keeps the root native window and application state alive while
releasing the wgpu painter, device resources and the owned root CAMetalLayer
when the window is hidden or minimized. The app must not retain custom GPU
resources or create additional viewports when this option is enabled.

A CPU cache of live egui textures merges complete and partial image updates,
removes freed textures, and uploads the remaining images when the painter is
recreated. Background application updates continue without GPU painting.
The default is false; other backends and platforms retain upstream behavior.

Modified upstream files: `Cargo.toml`, `src/epi.rs`, `src/native/mod.rs`, and
`src/native/wgpu_integration.rs`. Added `src/native/wgpu_suspension.rs`.
`src/native/glow_integration.rs` also uses the existing viewport callback type
alias to pass Clippy when building the Linux/Windows OpenGL backend.

Example home paths in `src/native/file_storage.rs` and
`src/web/web_logger.rs` are anonymized for the publication guard.

Lint names and narrowly scoped annotations are updated for current Rust/Clippy;
viewport callback signatures use the existing upstream type alias.
