//! Opt-in lifecycle for the single macOS root window used by `OpenConnect EZ`.
//! Keep egui/IPC alive while releasing the painter and its owned Metal layer.

use std::sync::Arc;

use egui::{ImageData, TextureId, TexturesDelta};
use egui_wgpu::{RendererOptions, WgpuConfiguration, winit::Painter};
use objc2::{class, msg_send, msg_send_id, rc::Retained, runtime::AnyObject};
use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
use winit::window::Window;

pub(super) struct Suspension {
    configuration: WgpuConfiguration,
    options: RendererOptions,
    transparent: bool,
    textures: std::collections::BTreeMap<TextureId, egui::epaint::ImageDelta>,
    suspended: bool,
}

impl Suspension {
    pub fn new(
        configuration: WgpuConfiguration,
        options: RendererOptions,
        transparent: bool,
    ) -> Self {
        Self {
            configuration,
            options,
            transparent,
            textures: Default::default(),
            suspended: false,
        }
    }

    pub fn is_suspended(&self) -> bool {
        self.suspended
    }

    pub fn remember(&mut self, delta: &TexturesDelta) {
        for (id, patch) in &delta.set {
            if let Some([x, y]) = patch.pos {
                let full = self
                    .textures
                    .get_mut(id)
                    .expect("partial update of unknown texture");
                let ImageData::Color(image) = &mut full.image;
                let ImageData::Color(part) = &patch.image;
                let image = Arc::make_mut(image);
                assert!(
                    x + part.width() <= image.width() && y + part.height() <= image.height(),
                    "partial texture update exceeds cached image bounds"
                );
                for row in 0..part.height() {
                    let start = (y + row) * image.width() + x;
                    image.pixels[start..start + part.width()].copy_from_slice(
                        &part.pixels[row * part.width()..(row + 1) * part.width()],
                    );
                }
                full.options = patch.options;
            } else {
                self.textures.insert(*id, patch.clone());
            }
        }
        for id in &delta.free {
            self.textures.remove(id);
        }
    }

    pub fn suspend(&mut self, painter: &mut Painter, ctx: &egui::Context, window: &Window) {
        if self.suspended {
            return;
        }
        // Frame's RenderState must be dropped by the caller first. Wait for any
        // outstanding commands before dropping device, textures and surfaces.
        if let Some(state) = painter.render_state() {
            let _ = state.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(1)),
            });
        }
        let empty = pollster::block_on(Painter::new(
            ctx.clone(),
            self.configuration.clone(),
            self.transparent,
            self.options,
        ));
        drop(std::mem::replace(painter, empty));
        set_metal_layer(window, false);
        self.suspended = true;
    }

    pub fn restore(
        &mut self,
        painter: &mut Painter,
        window: &Arc<Window>,
    ) -> Result<(), egui_wgpu::WgpuError> {
        if !self.suspended {
            return Ok(());
        }
        set_metal_layer(window, true);
        pollster::block_on(painter.set_window(egui::ViewportId::ROOT, Some(window.clone())))?;
        if let Some(state) = painter.render_state() {
            let mut renderer = state.renderer.write();
            for (id, image) in &self.textures {
                renderer.update_texture(&state.device, &state.queue, *id, image);
            }
        }
        self.suspended = false;
        Ok(())
    }
}

/// Install our own root `CAMetalLayer` before wgpu sees the view. This avoids
/// wgpu creating observer sublayers retained by `AppKit` after surface disposal.
/// The owned root layer is detached only after the painter has been dropped.
#[allow(unsafe_code, clippy::allow_attributes)]
pub(super) fn set_metal_layer(window: &Window, enabled: bool) {
    let handle = window.window_handle().expect("live macOS window");
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return;
    };
    // SAFETY: this is winit's live NSView and all native integration callbacks
    // run on the AppKit main thread. NSView retains its layer. Retained owns the
    // +1 result of +new until setLayer has retained it. No surface is using the
    // previous layer when this function is called.
    unsafe {
        let view = raw.ns_view.as_ptr().cast::<AnyObject>();
        if enabled {
            let layer: Retained<AnyObject> = msg_send_id![class!(CAMetalLayer), new];
            let bounds: objc2_foundation::NSRect = msg_send![view, bounds];
            let _: () = msg_send![&*layer, setFrame: bounds];
            let _: () = msg_send![&*layer, setContentsScale: window.scale_factor()];
            let _: () = msg_send![view, setLayer: &*layer];
            let _: () = msg_send![view, setWantsLayer: true];
        } else {
            let _: () = msg_send![view, setLayer: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![view, setWantsLayer: false];
        }
    }
}

pub(super) fn visible(window: &Window) -> bool {
    window.is_visible() != Some(false) && window.is_minimized() != Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, ColorImage, TextureOptions, epaint::ImageDelta};

    #[test]
    fn cached_textures_survive_partial_updates_and_free() {
        let mut state = Suspension::new(Default::default(), Default::default(), false);
        let id = TextureId::Managed(1);
        let mut delta = TexturesDelta::default();
        delta.set.push((
            id,
            ImageDelta::full(
                ColorImage::filled([3, 2], Color32::BLACK),
                TextureOptions::LINEAR,
            ),
        ));
        state.remember(&delta);
        delta.set = vec![(
            id,
            ImageDelta::partial(
                [1, 1],
                ColorImage::filled([2, 1], Color32::WHITE),
                TextureOptions::NEAREST,
            ),
        )];
        state.remember(&delta);
        let cached = &state.textures[&id];
        let ImageData::Color(image) = &cached.image;
        assert_eq!(
            image.pixels,
            vec![
                Color32::BLACK,
                Color32::BLACK,
                Color32::BLACK,
                Color32::BLACK,
                Color32::WHITE,
                Color32::WHITE
            ]
        );
        assert_eq!(cached.pos, None);
        assert_eq!(cached.options, TextureOptions::NEAREST);
        // A complete replacement may resize the atlas.
        delta.set = vec![(
            id,
            ImageDelta::full(
                ColorImage::filled([1, 1], Color32::RED),
                TextureOptions::LINEAR,
            ),
        )];
        state.remember(&delta);
        assert_eq!(state.textures[&id].image.size(), [1, 1]);
        delta.set.clear();
        delta.free.push(id);
        state.remember(&delta);
        assert!(state.textures.is_empty());
    }
}
