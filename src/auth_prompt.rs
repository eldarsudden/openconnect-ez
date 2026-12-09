use eframe::egui;
use zeroize::Zeroizing;

use crate::batch::Prompt;

fn activate_application() {
    #[cfg(target_os = "macos")]
    if let Some(main_thread) = objc2::MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(main_thread);
        // Focusing an NSWindow alone is insufficient when the whole app is
        // hidden. Restore the application before presenting the prompt.
        app.unhideWithoutActivation();
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

#[derive(Clone, Copy)]
pub enum Action {
    Submit,
    Cancel,
}

pub struct Dialog {
    pub prompt: Prompt,
    pub response: Zeroizing<String>,
    pub error: String,
    focus: bool,
    presentation_pending: bool,
}
impl Dialog {
    pub fn new(prompt: Prompt) -> Self {
        Self {
            prompt,
            response: Zeroizing::new(String::new()),
            error: String::new(),
            focus: true,
            presentation_pending: true,
        }
    }
    fn content(&mut self, ui: &mut egui::Ui, name: &str, submit: &str) -> Option<Action> {
        let (heading, hint) = match self.prompt {
            Prompt::Otp => ("One-time password", "OTP code"),
            Prompt::PasswordRetry => ("Login failed", "VPN password"),
        };
        ui.heading(heading);
        ui.add(egui::Label::new(format!("Profile: {name}")).truncate());
        let response = ui.add(
            crate::singleline(&mut *self.response)
                .password(true)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
        if self.focus {
            response.request_focus();
            self.focus = false;
        }
        if !self.error.is_empty() {
            ui.colored_label(egui::Color32::from_rgb(196, 72, 48), &self.error);
        }
        let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
        let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
        let can_submit = !self.response.trim().is_empty();
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() || escape {
                return Some(Action::Cancel);
            }
            if ui
                .add_enabled(can_submit, egui::Button::new(submit))
                .clicked()
                || (enter && can_submit)
            {
                return Some(Action::Submit);
            }
            None
        })
        .inner
    }
    pub fn show(&mut self, ctx: &egui::Context, name: &str) -> Option<Action> {
        // Restore the main window itself for the authentication overlay.
        // Keep requesting presentation until the OS confirms focus.
        if self.presentation_pending {
            activate_application();
            for command in [
                egui::ViewportCommand::Visible(true),
                egui::ViewportCommand::Minimized(false),
                egui::ViewportCommand::Focus,
            ] {
                ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, command);
            }
            if ctx.input(|input| input.viewport().focused == Some(true)) {
                self.presentation_pending = false;
                self.focus = true;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
        let style = ctx.style();
        let font = egui::TextStyle::Button.resolve(&style);
        let submit = match self.prompt {
            Prompt::Otp => "Send OTP",
            Prompt::PasswordRetry => "Retry login",
        };
        let buttons_width: f32 = ["Cancel", submit]
            .iter()
            .map(|label| {
                ctx.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap((*label).into(), font.clone(), egui::Color32::WHITE)
                        .size()
                        .x
                }) + 2.0 * style.spacing.button_padding.x
            })
            .sum();
        let response = egui::Modal::new(egui::Id::new("vpn_auth_prompt")).show(ctx, |ui| {
            ui.set_width((buttons_width + style.spacing.item_spacing.x).ceil());
            self.content(ui, name, submit)
        });
        // A click used to bring the app forward must not dismiss authentication.
        // Cancel and Escape are handled explicitly by the form.
        response.inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_restore_root_and_use_an_overlay_without_a_child_window() {
        for prompt in [Prompt::Otp, Prompt::PasswordRetry] {
            assert_restores_root(prompt);
        }
    }

    fn assert_restores_root(prompt: Prompt) {
        let ctx = egui::Context::default();
        let mut dialog = Dialog::new(prompt);
        for focused in [false, true, true] {
            let mut input = egui::RawInput::default();
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .focused = Some(focused);
            let pending = dialog.presentation_pending;
            let output = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.label("Connection");
                });
                assert!(dialog.show(ctx, "Test profile").is_none());
            });
            assert_eq!(
                output.viewport_output.len(),
                1,
                "The prompt must share the main native window"
            );
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            if pending {
                assert!(
                    commands
                        .iter()
                        .any(|c| matches!(c, egui::ViewportCommand::Visible(true)))
                );
                assert!(
                    commands
                        .iter()
                        .any(|c| matches!(c, egui::ViewportCommand::Minimized(false)))
                );
                assert!(
                    commands
                        .iter()
                        .any(|c| matches!(c, egui::ViewportCommand::Focus))
                );
            } else {
                assert!(
                    !commands
                        .iter()
                        .any(|c| matches!(c, egui::ViewportCommand::Focus))
                );
            }
        }
        assert!(!dialog.presentation_pending);
    }
}
