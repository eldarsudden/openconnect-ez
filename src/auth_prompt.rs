use eframe::egui;
use std::borrow::Cow;
use zeroize::Zeroizing;

use crate::auth_event::{AuthEvent, Request, SecretKind};
use crate::batch::{Prompt, Settings};

const DIALOG_WIDTH: f32 = 360.0;
const CHOICE_LIST_HEIGHT: f32 = 168.0;

fn activate_application() {
    #[cfg(target_os = "macos")]
    if let Some(main_thread) = objc2::MainThreadMarker::new() {
        let app = objc2_app_kit::NSApplication::sharedApplication(main_thread);
        app.unhideWithoutActivation();
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Submit,
    UsePassword,
    Reject,
    Cancel,
}

pub struct Dialog {
    sequence: u32,
    request: Request,
    pub auto_approve: bool,
    pub error: String,
    response: Zeroizing<String>,
    selected: Option<usize>,
    focus: bool,
    presentation_pending: bool,
}

impl Dialog {
    fn new(sequence: u32, request: Request, auto_approve: bool) -> Self {
        Self {
            sequence,
            request,
            auto_approve,
            error: String::new(),
            response: Zeroizing::new(String::new()),
            selected: None,
            focus: true,
            presentation_pending: true,
        }
    }

    pub fn apply(dialog: &mut Option<Self>, event: AuthEvent, auto_approve: bool) {
        if let Some(request) = event.request {
            *dialog = Some(Self::new(event.sequence, request, auto_approve));
        } else if dialog
            .as_ref()
            .is_some_and(|d| d.sequence == event.sequence)
        {
            *dialog = None;
        }
    }

    pub fn preview_otp() -> Self {
        Self::new(
            0,
            Request::Secret {
                label: Settings::default().otp_prompt,
                context: None,
                kind: SecretKind::Vpn,
            },
            false,
        )
    }

    pub fn batch_screen(&self) -> Option<String> {
        if matches!(
            &self.request,
            Request::Secret {
                kind: SecretKind::Vpn,
                ..
            }
        ) {
            self.otp_screen()
        } else {
            None
        }
    }

    fn otp_screen(&self) -> Option<String> {
        let (label, context) = match &self.request {
            Request::Secret {
                label,
                context,
                kind,
            } if *kind != SecretKind::ClientCertificate => (label, context),
            Request::Text { label, context } => (label, context),
            _ => return None,
        };
        // Include the worker's sequence so repeated gateway forms remain distinct.
        Some(format!(
            "\0{}\n{}\n{label}",
            self.sequence,
            context.as_deref().unwrap_or_default()
        ))
    }

    pub fn reply(&self, action: Action) -> Option<Cow<'_, str>> {
        match (&self.request, action) {
            (Request::Secret { .. } | Request::Text { .. }, Action::Submit) => {
                Some(Cow::Borrowed(self.response.as_str()))
            }
            (Request::Choice { choices, .. }, Action::Submit) => {
                let index = self.selected.filter(|index| *index < choices.len())?;
                Some(Cow::Owned(index.to_string()))
            }
            (Request::Certificate { .. }, Action::Submit) => Some(Cow::Borrowed("yes")),
            (Request::Certificate { .. }, Action::Reject) => Some(Cow::Borrowed("no")),
            _ => None,
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        name: &str,
        settings: &Settings,
        manual_prompt: Option<Prompt>,
        password_action: Option<&str>,
    ) -> Option<Action> {
        // Restore the main window itself. Keep requesting presentation until
        // the operating system confirms focus.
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
        let screen = self.otp_screen();
        let otp = screen
            .as_ref()
            .is_some_and(|screen| settings.is_otp_prompt(screen));
        let (heading, submit) = match &self.request {
            Request::Secret { .. } | Request::Text { .. } if otp => {
                ("One-time password", "Send OTP")
            }
            Request::Secret { .. } if manual_prompt == Some(Prompt::PasswordRetry) => {
                ("Login failed", "Retry login")
            }
            Request::Secret {
                kind: SecretKind::ClientCertificate,
                ..
            } => ("Client certificate", "Continue"),
            Request::Secret { .. } | Request::Text { .. } | Request::Choice { .. } => {
                ("VPN sign-in", "Continue")
            }
            Request::Certificate { .. } => {
                ("Unverified server certificate", "Accept for this session")
            }
        };
        let modal =
            egui::Modal::new(egui::Id::new(("vpn_auth_prompt", self.sequence))).show(ctx, |ui| {
                ui.set_width(DIALOG_WIDTH.min((ctx.content_rect().width() - 32.0).max(0.0)));
                crate::profile_window_heading(ui, name, heading);
                let mut input_submitted = false;
                let can_submit = match &self.request {
                    Request::Secret { label, context, .. } | Request::Text { label, context } => {
                        let label_id = show_request(ui, label, context.as_deref());
                        let edit = ui
                            .add(
                                crate::singleline(&mut *self.response)
                                    .password(
                                        otp || matches!(&self.request, Request::Secret { .. }),
                                    )
                                    .desired_width(f32::INFINITY),
                            )
                            .labelled_by(label_id);
                        if self.focus {
                            edit.request_focus();
                            self.focus = false;
                        }
                        input_submitted = edit.lost_focus()
                            && ui.input(|input| input.key_pressed(egui::Key::Enter));
                        !(otp || manual_prompt == Some(Prompt::PasswordRetry))
                            || !self.response.trim().is_empty()
                    }
                    Request::Choice {
                        label,
                        context,
                        choices,
                    } => {
                        show_request(ui, label, context.as_deref());
                        egui::ScrollArea::vertical()
                            .max_height(CHOICE_LIST_HEIGHT)
                            .auto_shrink([false, true])
                            .show_rows(ui, crate::BUTTON_HEIGHT, choices.len(), |ui, rows| {
                                for index in rows {
                                    let label = &choices[index];
                                    let button = egui::Button::selectable(
                                        self.selected == Some(index),
                                        label,
                                    )
                                    .truncate();
                                    if ui
                                        .add_sized(
                                            [ui.available_width(), crate::BUTTON_HEIGHT],
                                            button,
                                        )
                                        .on_hover_text(label)
                                        .clicked()
                                    {
                                        self.selected = Some(index);
                                    }
                                }
                            });
                        self.selected.is_some()
                    }
                    Request::Certificate {
                        host,
                        port,
                        reason,
                        fingerprint,
                    } => {
                        let address = format!("{host} · port {port}");
                        ui.add(egui::Label::new(&address).truncate())
                            .on_hover_text(address);
                        ui.add(egui::Label::new(reason).truncate())
                            .on_hover_text(reason);
                        if !fingerprint.is_empty() {
                            ui.label("Certificate fingerprint");
                            ui.add(
                                egui::Label::new(egui::RichText::new(fingerprint).monospace())
                                    .wrap()
                                    .selectable(true),
                            );
                        }
                        true
                    }
                };
                if !self.error.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, &self.error);
                }
                if let Some(label) = password_action
                    && ui.button(label).clicked()
                {
                    return Some(Action::UsePassword);
                }
                let certificate = matches!(&self.request, Request::Certificate { .. });
                let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(can_submit, egui::Button::new(submit))
                        .clicked()
                        || (input_submitted && can_submit)
                    {
                        return Some(Action::Submit);
                    }
                    let cancel = if certificate { "Reject" } else { "Cancel" };
                    if ui.button(cancel).clicked() || escape {
                        return Some(if certificate {
                            Action::Reject
                        } else {
                            Action::Cancel
                        });
                    }
                    None
                })
                .inner
            });
        // Clicking the backdrop must not dismiss a pending worker request.
        modal.inner
    }
}

fn show_request(ui: &mut egui::Ui, label: &str, context: Option<&str>) -> egui::Id {
    if let Some(context) = context {
        ui.add(egui::Label::new(context).truncate())
            .on_hover_text(context);
    }
    ui.add(egui::Label::new(label).truncate())
        .on_hover_text(label)
        .id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompts_restore_root_and_use_an_overlay_without_a_child_window() {
        let ctx = egui::Context::default();
        let mut dialog = Dialog::preview_otp();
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
                assert!(
                    dialog
                        .show(
                            ctx,
                            "Test profile",
                            &Settings::default(),
                            Some(Prompt::Otp),
                            None
                        )
                        .is_none()
                );
            });
            assert_eq!(output.viewport_output.len(), 1);
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            assert_eq!(
                commands
                    .iter()
                    .any(|c| matches!(c, egui::ViewportCommand::Visible(true))),
                pending
            );
            assert_eq!(
                commands
                    .iter()
                    .any(|c| matches!(c, egui::ViewportCommand::Minimized(false))),
                pending
            );
            assert_eq!(
                commands
                    .iter()
                    .any(|c| matches!(c, egui::ViewportCommand::Focus)),
                pending
            );
        }
        assert!(!dialog.presentation_pending);
    }

    #[test]
    fn sign_in_dialogs_fit_a_small_window_in_both_themes() {
        let ctx = egui::Context::default();
        crate::configure_style(&ctx);
        let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(440.0, 360.0));
        let input = || egui::RawInput {
            screen_rect: Some(viewport),
            ..Default::default()
        };
        let settings = Settings::default();
        let long = "Длинная подпись поля ".repeat(9);
        let dialogs = [
            Dialog::preview_otp(),
            Dialog::new(
                1,
                Request::Text {
                    label: long.clone(),
                    context: None,
                },
                false,
            ),
            Dialog::new(
                2,
                Request::Choice {
                    label: "VPN group".into(),
                    context: None,
                    choices: (0..256).map(|i| format!("{i} {long}")).collect(),
                },
                false,
            ),
            Dialog::new(
                3,
                Request::Certificate {
                    host: "vpn.example.com".into(),
                    port: 443,
                    reason: "Unable to verify the server certificate".into(),
                    fingerprint: "pin-sha256:".to_owned() + &"0123456789".repeat(4),
                },
                false,
            ),
        ];
        for mut dialog in dialogs {
            for theme in [egui::Theme::Light, egui::Theme::Dark] {
                ctx.set_theme(theme);
                for _ in 0..3 {
                    let _ = ctx.run(input(), |ctx| {
                        dialog.show(ctx, &long, &settings, None, None);
                    });
                }
                let rect = ctx.memory(|memory| {
                    memory
                        .area_rect(egui::Id::new(("vpn_auth_prompt", dialog.sequence)))
                        .unwrap()
                });
                assert!(
                    viewport.contains_rect(rect),
                    "{rect:?} exceeds {viewport:?}"
                );
            }
        }
    }

    #[test]
    fn secondary_and_client_certificate_secrets_are_never_batch_passwords() {
        for kind in [SecretKind::Additional, SecretKind::ClientCertificate] {
            let dialog = Dialog::new(
                1,
                Request::Secret {
                    label: "Password:".into(),
                    context: Some("Login error.".into()),
                    kind,
                },
                false,
            );
            assert!(dialog.batch_screen().is_none());
        }
    }

    #[test]
    fn text_with_matching_otp_context_uses_the_otp_dialog_only() {
        let settings = Settings {
            otp_message: "Enter the code".into(),
            ..Settings::default()
        };
        let request = Dialog::new(
            1,
            Request::Text {
                label: "Response:".into(),
                context: Some("Enter the code".into()),
            },
            false,
        );
        assert!(settings.is_otp_prompt(&request.otp_screen().unwrap()));
        assert!(request.batch_screen().is_none());
    }

    #[test]
    fn stale_completion_keeps_the_current_dialog_and_choice_replies_use_indices() {
        let mut dialog = Some(Dialog::new(
            2,
            Request::Choice {
                label: "Group".into(),
                context: None,
                choices: vec!["Users".into(), "Users".into()],
            },
            false,
        ));
        Dialog::apply(
            &mut dialog,
            AuthEvent {
                sequence: 1,
                request: None,
            },
            false,
        );
        let choice = dialog.as_mut().unwrap();
        assert_eq!(choice.reply(Action::Submit), None);
        choice.selected = Some(1);
        assert_eq!(choice.reply(Action::Submit).as_deref(), Some("1"));
        Dialog::apply(
            &mut dialog,
            AuthEvent {
                sequence: 2,
                request: None,
            },
            false,
        );
        assert!(dialog.is_none());
    }
}
