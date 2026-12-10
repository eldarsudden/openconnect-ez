use eframe::egui;

use crate::{
    App, BUTTON_HEIGHT, Config, SECTION_TOP_INSET,
    config::{Theme, TrayColorMode},
    engine, form_row, help_hint, updates,
};

const WIDTH: f32 = 460.0;
const BODY_MAX_HEIGHT: f32 = 550.0;

impl App {
    pub(crate) fn show_settings(&mut self, ctx: &egui::Context) {
        if !self.settings {
            return;
        }

        let viewport = ctx.content_rect();
        let inset = f32::from(SECTION_TOP_INSET);
        let width = WIDTH.min((viewport.width() - 4.0 * inset).max(0.0));
        let chrome_height = 2.0 * BUTTON_HEIGHT + 6.0 * inset;
        let body_height = BODY_MAX_HEIGHT.min((viewport.height() - chrome_height).max(0.0));
        let mut open = true;
        let window = egui::Window::new("Settings")
            .id(egui::Id::new("app_settings"))
            .open(&mut open)
            .default_width(width)
            .default_height(body_height + BUTTON_HEIGHT)
            .collapsible(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(viewport.center())
            .resizable(false)
            .show(ctx, |ui| {
                ui.set_width(width);
                ui.spacing_mut().scroll.floating = false;
                ui.spacing_mut().scroll.bar_inner_margin = 4.0;
                egui::ScrollArea::vertical()
                    .id_salt("settings_body")
                    .auto_shrink([false, true])
                    .max_height(body_height)
                    .show(ui, |ui| {
                        // Leave room inside the scroll clip for control outlines.
                        egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(4, 2))
                            .show(ui, |ui| {
                                self.appearance_settings(ui);
                                ui.separator();
                                self.connection_preferences(ui);
                                ui.separator();
                                self.authorization_settings(ui);
                                ui.separator();
                                self.about_settings(ui);
                            });
                    });
                ui.separator();
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), BUTTON_HEIGHT),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        let close = ui.button("Close").clicked();
                        if !self.settings_error.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&self.settings_error)
                                        .color(ui.visuals().error_fg_color),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&self.settings_error);
                        }
                        close
                    },
                )
                .inner
            });

        self.settings = open && !window.is_some_and(|window| window.inner == Some(true));
    }

    fn appearance_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Appearance");
        let previous_theme = self.config.theme;
        form_row(ui, "Theme", |ui| {
            let label = match self.config.theme {
                Theme::System => "System",
                Theme::Light => "Light",
                Theme::Dark => "Dark",
            };
            settings_combo(ui, "theme", label, |ui| {
                for (theme, name) in [
                    (Theme::System, "System"),
                    (Theme::Light, "Light"),
                    (Theme::Dark, "Dark"),
                ] {
                    ui.selectable_value(&mut self.config.theme, theme, name);
                }
            });
        });
        if previous_theme != self.config.theme {
            ui.ctx().set_theme(self.config.theme.preference());
            self.settings_error.clear();
            if !self.isolated_preview
                && !self.load_failed
                && let Err(error) = Config::save_theme(self.config.theme)
            {
                self.settings_error = format!("Cannot save appearance. {error:#}");
            }
        }

        let previous_tray_mode = self.config.tray_color_mode;
        ui.add_enabled_ui(!self.load_failed, |ui| {
            form_row(ui, "Tray icon color", |ui| {
                settings_combo(
                    ui,
                    "tray_color_mode",
                    self.config.tray_color_mode.label(),
                    |ui| {
                        for mode in [
                            TrayColorMode::None,
                            TrayColorMode::Icon,
                            TrayColorMode::Background,
                        ] {
                            ui.selectable_value(
                                &mut self.config.tray_color_mode,
                                mode,
                                mode.label(),
                            );
                        }
                    },
                );
            });
        });
        if previous_tray_mode != self.config.tray_color_mode {
            self.settings_error.clear();
            if !self.isolated_preview
                && let Err(error) = Config::save_tray_color_mode(self.config.tray_color_mode)
            {
                self.config.tray_color_mode = previous_tray_mode;
                self.settings_error = format!("Cannot save tray appearance. {error:#}");
            }
            ui.ctx().request_repaint();
        }
    }

    fn connection_preferences(&mut self, ui: &mut egui::Ui) {
        ui.heading("Connection");
        let previous_minimize = self.config.minimize_on_connect;
        ui.add_enabled_ui(!self.load_failed, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut self.config.minimize_on_connect,
                    "Minimize on successful connect",
                );
                help_hint(
                    ui,
                    "Hide the window in the tray after the VPN tunnel is connected.",
                );
            });
        });
        if previous_minimize != self.config.minimize_on_connect {
            self.settings_error.clear();
            if !self.isolated_preview
                && let Err(error) =
                    Config::save_minimize_on_connect(self.config.minimize_on_connect)
            {
                self.config.minimize_on_connect = previous_minimize;
                self.settings_error = format!("Cannot save window behavior. {error:#}");
            }
        }

        let previous_auto = self.config.auto_connect.clone();
        ui.add_enabled_ui(!self.load_failed, |ui| {
            form_row(ui, "Startup profile", |ui| {
                let profile_id = &mut self.config.auto_connect.profile_id;
                let profiles = self.config.profiles.iter().filter(|p| p.batch_mode.enabled);
                let name = profiles.clone().find(|p| Some(&p.id) == profile_id.as_ref())
                    .map_or("Select a Batch mode profile", |p| p.name.as_str());
                let name = name.to_owned();
                settings_combo(ui, "startup_profile", &name, |ui| {
                    for profile in profiles {
                        let selected = Some(&profile.id) == profile_id.as_ref();
                        if ui.add(egui::Button::selectable(selected, &profile.name).truncate())
                            .on_hover_text(&profile.name)
                            .clicked()
                        {
                            *profile_id = Some(profile.id.clone());
                        }
                    }
                }).on_hover_text(name);
            });
            let eligible = self.config.profiles.iter().any(|p| {
                Some(&p.id) == self.config.auto_connect.profile_id.as_ref() && p.batch_mode.enabled
            });
            ui.horizontal(|ui| {
                ui.add_enabled(
                    eligible,
                    egui::Checkbox::new(&mut self.config.auto_connect.enabled, "Connect automatically on startup"),
                );
                help_hint(ui, "Requires a saved Batch mode profile with its VPN password in the system keyring. Applies on the next launch, after system authorization.");
            });
        });
        if previous_auto != self.config.auto_connect {
            self.startup.cancel();
            self.settings_error.clear();
            if !self.isolated_preview
                && let Err(error) = Config::save_auto_connect(&self.config.auto_connect)
            {
                self.config.auto_connect = previous_auto;
                self.settings_error = format!("Cannot save startup connection. {error:#}");
            }
        }
    }

    fn authorization_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("System authorization");
        let ready = self.helper.client.is_some();
        let waiting = self.helper.authorizing();
        let status = if ready {
            "Ready for this app session"
        } else if waiting {
            "Waiting for system confirmation…"
        } else {
            "Authorization required to connect"
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(status);
            if ui
                .add_enabled(
                    !self.isolated_preview && !ready && !waiting,
                    egui::Button::new("Authorize"),
                )
                .on_hover_text("Start the temporary system helper for this app session.")
                .clicked()
            {
                self.helper.begin(ui.ctx());
            }
        });
        if let Some(error) = &self.helper.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
    }

    fn about_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("About & updates");
        ui.label(concat!("OpenConnect EZ ", env!("CARGO_PKG_VERSION")));
        ui.label(format!("Bundled libopenconnect {}", engine::version()));
        if !self.isolated_preview
            && let Err(error) = engine::Engine::locate()
        {
            ui.colored_label(ui.visuals().error_fg_color, format!("{error:#}"));
        }
        if !self.isolated_preview
            && let Ok(path) = crate::config::config_path()
        {
            ui.horizontal(|ui| {
                ui.label("Profiles");
                let path = path.display().to_string();
                ui.add(egui::Label::new(&path).truncate().selectable(true))
                    .on_hover_text(path);
            });
        }
        ui.horizontal_wrapped(|ui| {
            let checking = matches!(self.updates.status, updates::Status::Checking);
            if ui
                .add_enabled(
                    !checking && !self.isolated_preview,
                    egui::Button::new("Check for updates"),
                )
                .clicked()
            {
                self.updates.start(ui.ctx());
            }
            ui.hyperlink_to("GitHub", updates::PROJECT);
            ui.hyperlink_to("Releases", updates::RELEASES);
        });
        match &self.updates.status {
            updates::Status::Idle => {}
            updates::Status::Checking => {
                ui.label("Checking for updates…");
            }
            updates::Status::Current => {
                ui.label("No newer stable release is available.");
            }
            updates::Status::Error => {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "Could not check for updates. Try again or open Releases.",
                );
            }
            updates::Status::Available(update) => {
                ui.strong(format!("OpenConnect EZ {} is available", update.version));
                ui.horizontal_wrapped(|ui| {
                    if let Some(url) = &update.dmg_url {
                        ui.hyperlink_to("Download DMG", url);
                    }
                    if let Some(url) = &update.checksum_url {
                        ui.hyperlink_to("SHA-256", url);
                    }
                    ui.hyperlink_to("View release", &update.release_url);
                });
                if !update.notes.is_empty() {
                    ui.collapsing("Release notes", |ui| {
                        ui.label(&update.notes);
                    });
                }
                if update.dmg_url.is_some() {
                    ui.weak("Quit OpenConnect EZ and wait for VPN cleanup before replacing the app from the DMG.");
                }
            }
        }
    }
}

fn settings_combo(
    ui: &mut egui::Ui,
    id: &str,
    selected: &str,
    contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    egui::ComboBox::from_id_salt(id)
        .width(ui.available_width())
        .wrap_mode(egui::TextWrapMode::Truncate)
        .selected_text(selected)
        .show_ui(ui, contents)
        .response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_fit_narrow_windows_with_long_profile_names_and_release_notes() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        crate::configure_style(&ctx);
        ctx.all_styles_mut(|style| style.animation_time = 0.0);

        let mut config = Config::default();
        let profile = &mut config.profiles[0];
        profile.name = "Длинное имя профиля ".repeat(100);
        profile.batch_mode.enabled = true;
        config.auto_connect.profile_id = Some(profile.id.clone());
        let mut app = App::from_config(&ctx, config, false, String::new(), None);
        app.isolated_preview = true;
        app.settings = true;
        app.updates.status = updates::Status::Available(updates::Available {
            version: "0.5.0".into(),
            release_url: updates::RELEASES.into(),
            notes: format!(
                "{}\n{}",
                "Unbroken".repeat(120),
                "Release notes.\n".repeat(500)
            ),
            dmg_url: Some(updates::RELEASES.into()),
            checksum_url: Some(updates::RELEASES.into()),
        });
        for size in [[860.0, 720.0], [380.0, 385.0]] {
            let viewport =
                egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0], size[1]));
            let mut reference = None;
            for theme in [Theme::Light, Theme::Dark, Theme::System] {
                ctx.set_theme(theme.preference());
                for _ in 0..8 {
                    let _ = ctx.run(
                        egui::RawInput {
                            screen_rect: Some(viewport),
                            ..Default::default()
                        },
                        |ctx| app.show_settings(ctx),
                    );
                }
                let rect =
                    ctx.memory(|memory| memory.area_rect(egui::Id::new("app_settings")).unwrap());
                assert!(
                    viewport.contains_rect(rect),
                    "{rect:?} exceeds {viewport:?}"
                );
                if let Some(expected) = reference {
                    assert_eq!(rect, expected, "Theme must preserve window geometry");
                }
                reference = Some(rect);
            }
            ctx.memory_mut(|memory| memory.set_everything_is_visible(true));
            for _ in 0..8 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(viewport),
                        ..Default::default()
                    },
                    |ctx| app.show_settings(ctx),
                );
            }
            let expanded =
                ctx.memory(|memory| memory.area_rect(egui::Id::new("app_settings")).unwrap());
            assert!(
                viewport.contains_rect(expanded),
                "{expanded:?} exceeds {viewport:?}"
            );
            ctx.memory_mut(|memory| memory.set_everything_is_visible(false));
        }
    }

    #[test]
    fn settings_window_moves_when_its_title_bar_is_dragged() {
        let ctx = egui::Context::default();
        crate::configure_style(&ctx);
        let mut app = App::from_config(&ctx, Config::default(), false, String::new(), None);
        app.isolated_preview = true;
        app.settings = true;
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 850.0));
        let mut run = |events| {
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    events,
                    ..Default::default()
                },
                |ctx| app.show_settings(ctx),
            );
            ctx.memory(|memory| memory.area_rect(egui::Id::new("app_settings")).unwrap())
        };

        run(vec![]);
        let before = run(vec![]);
        let start = egui::pos2(before.center().x, before.top() + BUTTON_HEIGHT / 2.0);
        let end = start + egui::vec2(65.0, 40.0);
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(vec![egui::Event::PointerMoved(start)]);
        run(vec![button(start, true)]);
        run(vec![egui::Event::PointerMoved(end)]);
        run(vec![button(end, false)]);
        let after = run(vec![]);
        assert!(after.left() > before.left() + 40.0);
        assert!(after.top() > before.top() + 25.0);
        assert!(viewport.contains_rect(after));
    }

    #[test]
    fn settings_dropdown_height_matches_buttons() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        crate::configure_style(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(WIDTH);
                form_row(ui, "Theme", |ui| {
                    let combo = settings_combo(ui, "theme_height", "System", |_| {});
                    assert_eq!(combo.rect.height(), BUTTON_HEIGHT);
                });
                assert_eq!(ui.button("Close").rect.height(), BUTTON_HEIGHT);
            });
        });
    }
}
