use eframe::egui;

struct AtlasLimit;
impl egui::Plugin for AtlasLimit {
    fn debug_name(&self) -> &'static str {
        "Shared font atlas limit"
    }
    fn input_hook(&mut self, input: &mut egui::RawInput) {
        // Immediate viewports bypass eframe::App::raw_input_hook. All windows
        // must agree, or opening OTP rebuilds the shared atlas while the parent
        // still holds glyph UVs for its previous dimensions.
        input.max_texture_side = Some(input.max_texture_side.unwrap_or(2048).min(2048));
    }
}

fn definitions() -> egui::FontDefinitions {
    #[cfg(target_os = "macos")]
    let sources = [
        ("system-ui", "/System/Library/Fonts/Supplemental/Arial.ttf"),
        ("system-log", "/System/Library/Fonts/Menlo.ttc"),
    ];
    #[cfg(target_os = "linux")]
    let sources = [
        (
            "system-ui",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ),
        (
            "system-log",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ),
    ];
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let sources: [(&str, &str); 0] = [];
    let loaded: Vec<_> = sources
        .iter()
        .filter_map(|(name, path)| std::fs::read(path).ok().map(|data| (*name, data)))
        .collect();
    // Avoid parsing four unused bundled fonts (including two emoji fonts) on
    // top of the system fonts. Retain the bundled fallback if a system font is
    // unavailable, so installation differences never leave the UI without text.
    let mut fonts = if !sources.is_empty() && loaded.len() == sources.len() {
        egui::FontDefinitions::empty()
    } else {
        egui::FontDefinitions::default()
    };
    for (name, data) in loaded {
        fonts
            .font_data
            .insert(name.into(), egui::FontData::from_owned(data).into());
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, name.into());
        }
    }
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional)
        && let Some(index) = family.iter().position(|name| name == "system-ui")
    {
        let ui_font = family.remove(index);
        family.insert(0, ui_font);
    }
    fonts
}

pub fn install(ctx: &egui::Context) {
    ctx.add_plugin(AtlasLimit);
    ctx.set_fonts(definitions());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otp_viewport_keeps_the_parent_font_atlas() {
        let ctx = egui::Context::default();
        install(&ctx);
        let child = egui::ViewportId::from_hash_of("otp_font_regression");
        let _ = ctx.run(
            egui::RawInput {
                max_texture_side: Some(2048),
                ..Default::default()
            },
            |ctx| {
                let parent = ctx.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(
                        "Connection · Проверка".into(),
                        egui::FontId::proportional(14.0),
                        egui::Color32::WHITE,
                    )
                });
                let mut input = egui::RawInput {
                    viewport_id: child,
                    max_texture_side: Some(16384),
                    ..Default::default()
                };
                input.viewports.insert(
                    child,
                    egui::ViewportInfo {
                        parent: Some(egui::ViewportId::ROOT),
                        ..Default::default()
                    },
                );
                let _ = ctx.run(input, |ctx| {
                    assert_eq!(ctx.input(|input| input.max_texture_side), 2048);
                    assert_eq!(ctx.fonts(|fonts| fonts.max_texture_side()), 2048);
                });
                let after = ctx.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(
                        "Connection · Проверка".into(),
                        egui::FontId::proportional(14.0),
                        egui::Color32::WHITE,
                    )
                });
                assert!(
                    std::sync::Arc::ptr_eq(&parent, &after),
                    "OTP must not rebuild the parent's cached glyph atlas"
                );
            },
        );
    }

    #[test]
    fn lean_system_fonts_keep_cyrillic_and_ui_symbols() {
        let fonts = definitions();
        #[cfg(target_os = "macos")]
        assert_eq!(fonts.font_data.len(), 2);
        let ctx = egui::Context::default();
        ctx.set_fonts(fonts);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts_mut(|fonts| {
                for font in [
                    egui::FontId::proportional(14.0),
                    egui::FontId::monospace(12.0),
                ] {
                    assert!(fonts.has_glyphs(&font, "Проверка UTF-8: пользователь · → ×"));
                }
            });
        });
    }
}
