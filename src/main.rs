#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth_prompt;
mod batch;
mod certificate;
mod config;
mod connection;
mod credentials;
mod dock;
mod engine;
mod fonts;
mod helper;
mod network;
mod optional_number;
mod profile;
mod session;
mod session_log;
mod startup;
mod tray;
mod updates;
mod window_activity;

use config::{Config, Theme, TrayColorMode};
use connection::ConnectionState;
use eframe::egui::{self, Color32, RichText};
use session::{Output, Session};
use std::time::{Duration, Instant};
use zeroize::Zeroize;

const SECTION_TOP_INSET: i8 = 12;
const BUTTON_HEIGHT: f32 = 28.0;
const ACTION_ICON_SIZE: f32 = 20.0;
const HELP_ICON_SIZE: f32 = 16.0;

fn singleline(text: &mut dyn egui::TextBuffer) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .min_size(egui::vec2(0.0, BUTTON_HEIGHT))
        .vertical_align(egui::Align::Center)
}

fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60
    )
}

fn load_action_icon(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let icon =
        eframe::icon_data::from_png_bytes(bytes).expect("the bundled MDI icon must be valid");
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        ),
        egui::TextureOptions::LINEAR,
    )
}

fn action_button<'a>(label: &'static str, icon: &'a egui::TextureHandle) -> egui::Button<'a> {
    egui::Button::new((
        label,
        egui::Image::new(icon).fit_to_exact_size(egui::Vec2::splat(ACTION_ICON_SIZE)),
    ))
    .image_tint_follows_text_color(true)
}

fn help_hint(ui: &mut egui::Ui, text: &str) {
    let (rect, response) =
        ui.allocate_exact_size(egui::Vec2::splat(HELP_ICON_SIZE), egui::Sense::hover());
    // mdi-information-outline's 24x24 geometry: a ring (radii 8/10) and
    // two rectangles for the "i". Keep it vector at every display scale.
    let scale = rect.width() / 24.0;
    let color = ui.visuals().text_color();
    ui.painter().circle_stroke(
        rect.center(),
        9.0 * scale,
        egui::Stroke::new(2.0 * scale, color),
    );
    for (top, bottom) in [(7.0, 9.0), (11.0, 17.0)] {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                rect.min + egui::vec2(11.0, top) * scale,
                rect.min + egui::vec2(13.0, bottom) * scale,
            ),
            0.0,
            color,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Image, ui.is_enabled(), "Information")
    });
    response.on_hover_text(text).on_disabled_hover_text(text);
}

fn icon_button(icon: &egui::TextureHandle) -> egui::Button<'_> {
    egui::Button::image(
        egui::Image::new(icon).fit_to_exact_size(egui::Vec2::splat(ACTION_ICON_SIZE)),
    )
    .image_tint_follows_text_color(true)
}

fn compact_button(ui: &mut egui::Ui, button: egui::Button<'_>, label: &str) -> egui::Response {
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(4.0, 4.0);
            ui.add_sized([BUTTON_HEIGHT, BUTTON_HEIGHT], button.frame(false))
        })
        .inner;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_text(label).on_disabled_hover_text(label)
}

fn sidebar_action(
    ui: &mut egui::Ui,
    icon: &egui::TextureHandle,
    label: &'static str,
    compact: bool,
) -> egui::Response {
    if compact {
        compact_button(ui, icon_button(icon), label)
    } else {
        ui.scope(|ui| {
            ui.spacing_mut().button_padding = egui::vec2(4.0, 4.0);
            ui.add_sized(
                [ui.available_width(), BUTTON_HEIGHT],
                action_button(label, icon),
            )
        })
        .inner
    }
}

fn sidebar_toggle(ui: &mut egui::Ui, collapsed: bool) -> egui::Response {
    let label = if collapsed {
        "Show profiles"
    } else {
        "Hide profiles"
    };
    let response = compact_button(ui, egui::Button::new(""), label);
    let rect = response.rect;
    let color = ui.style().interact(&response).fg_stroke.color;
    let origin = rect.center() - egui::vec2(12.0, 12.0);
    // MDI menu-open/menu-close reference geometry, kept as vectors at every scale.
    let (outer_width, middle_width) = if collapsed {
        (13.0, 15.0)
    } else {
        (16.0, 13.0)
    };
    for (right, top) in [
        (outer_width, 6.0),
        (middle_width, 11.0),
        (outer_width, 16.0),
    ] {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                origin + egui::vec2(3.0, top),
                origin + egui::vec2(right, top + 2.0),
            ),
            0.0,
            color,
        );
    }
    let arrow = if collapsed {
        [
            [[16.0, 7.0], [14.58, 8.39], [18.14, 12.0], [21.0, 12.0]],
            [[18.14, 12.0], [14.58, 15.61], [16.0, 17.0], [21.0, 12.0]],
        ]
    } else {
        [
            [[21.0, 8.39], [19.59, 7.0], [14.58, 12.0], [17.44, 12.0]],
            [[14.58, 12.0], [19.59, 17.0], [21.0, 15.61], [17.44, 12.0]],
        ]
    };
    for polygon in arrow {
        ui.painter().add(egui::Shape::convex_polygon(
            polygon
                .into_iter()
                .map(|[x, y]| origin + egui::vec2(x, y))
                .collect(),
            color,
            egui::Stroke::NONE,
        ));
    }
    response
}

fn form_row(ui: &mut egui::Ui, label: &str, field: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width();
    let label_width = (width * 0.25).clamp(90.0, 160.0);
    let row_height = ui.spacing().interact_size.y.max(
        ui.text_style_height(&egui::TextStyle::Body)
            .max(ui.text_style_height(&egui::TextStyle::Button))
            + 2.0 * ui.spacing().button_padding.y,
    );
    ui.horizontal(|ui| {
        ui.add_sized([label_width, row_height], egui::Label::new(label).wrap());
        let field_width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(field_width, row_height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                // Nested horizontal layouts (including ComboBox) start at
                // interact_size.y; give them the same height as the label.
                ui.spacing_mut().interact_size.y = row_height;
                field(ui);
            },
        );
    });
}

struct App {
    config: Config,
    selected: usize,
    profiles_collapsed: bool,
    reveal_selected_profile: bool,
    pending_delete: Option<String>,
    delete_icon: egui::TextureHandle,
    connect_icon: egui::TextureHandle,
    disconnect_icon: egui::TextureHandle,
    save_icon: egui::TextureHandle,
    add_icon: egui::TextureHandle,
    settings_icon: egui::TextureHandle,
    send_icon: egui::TextureHandle,
    vpn_password_icon: egui::TextureHandle,
    clear_icon: egui::TextureHandle,
    load_failed: bool,
    dirty: bool,
    message: String,
    session: Option<Session>,
    helper: helper::Manager,
    batch: Option<batch::Login>,
    focus_reply: bool,
    startup: startup::Once,
    startup_hidden: bool,
    startup_error: String,
    auth_prompt: Option<auth_prompt::Dialog>,
    session_name: String,
    started: Option<Instant>,
    terminal: session_log::SessionLog,
    reply: String,
    secret: bool,
    settings: bool,
    quitting: bool,
    tray: Option<tray::Tray>,
    state: ConnectionState,
    otp_preview_at: Option<Instant>,
    minimize_on_connect_pending: bool,
    memory_probe: Option<(Instant, u8, u8)>,
    isolated_preview: bool,
    updates: updates::Checker,
}

fn configure_style(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 4.0);
        style.spacing.interact_size.y = BUTTON_HEIGHT;
    });
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        fonts::install(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);
        let memory_probe = std::env::args_os().any(|arg| {
            arg == "--check-memory-ui"
                || arg == "--check-memory-cycles"
                || arg == "--check-graphics-ui"
                || arg == "--check-profiles-ui"
        });
        let (config, mut message, load_failed) = match if memory_probe {
            Ok(Config::default())
        } else {
            Config::load()
        } {
            Ok(config) => (config, String::new(), false),
            Err(error) => (Config::default(), format!("{error:#}"), true),
        };
        cc.egui_ctx.set_theme(config.theme.preference());
        let tray = match tray::Tray::new(&cc.egui_ctx, config.tray_color_mode) {
            Ok(tray) => Some(tray),
            Err(error) => {
                message.push_str(&format!("\nMenu bar icon unavailable: {error:#}"));
                None
            }
        };
        let mut app = Self::from_config(&cc.egui_ctx, config, load_failed, message, tray);
        app.isolated_preview = memory_probe;
        if std::env::args_os().any(|arg| arg == "--check-profiles-ui") {
            app.config.profiles = (1..=80)
                .map(|number| profile::Profile {
                    name: format!("Connection {number:02}"),
                    ..Default::default()
                })
                .collect();
        }
        if let Err(error) = dock::install(&cc.egui_ctx) {
            app.message = format!("Dock: {error:#}");
        }
        // A non-network UI smoke mode used with an isolated HOME during testing.
        if std::env::args_os().any(|arg| arg == "--check-ui") {
            app.terminal.process("Проверка UTF-8: кириллица отображается корректно.\r\nИмя пользователя: тестовый_пользователь\r\nГруппа аутентификации: сотрудники\r\n".as_bytes());
        }
        let delayed_otp = std::env::args_os().any(|arg| arg == "--check-otp-ui-delayed");
        let preview = delayed_otp
            || memory_probe
            || std::env::args_os().any(|arg| arg == "--check-ui" || arg == "--check-otp-ui");
        if preview {
            app.startup.cancel();
            if memory_probe
                && !std::env::args_os()
                    .any(|arg| arg == "--check-graphics-ui" || arg == "--check-profiles-ui")
            {
                let finish = if std::env::args_os().any(|arg| arg == "--check-memory-cycles") {
                    13
                } else {
                    5
                };
                app.memory_probe = Some((Instant::now(), 0, finish));
                println!("Memory probe: visible");
            }
        } else {
            app.helper.begin(&cc.egui_ctx);
        }
        if std::env::args_os().any(|arg| arg == "--check-otp-ui") {
            app.session_name = "UI preview".into();
            app.auth_prompt = Some(auth_prompt::Dialog::new(batch::Prompt::Otp));
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        if delayed_otp {
            app.session_name = "UI preview".into();
            // Leave time to hide/minimize the preview before the asynchronous
            // request arrives, like terminal output during a real connection.
            let delay = if app.memory_probe.is_some() { 17 } else { 30 };
            app.otp_preview_at = Some(Instant::now() + Duration::from_secs(delay));
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(delay));
                ctx.request_repaint();
            });
        }
        app
    }

    fn from_config(
        ctx: &egui::Context,
        config: Config,
        load_failed: bool,
        message: String,
        tray: Option<tray::Tray>,
    ) -> Self {
        let startup = startup::Once::new(&config.auto_connect);
        let selected = config
            .profiles
            .iter()
            .position(|p| Some(&p.id) == config.auto_connect.profile_id.as_ref())
            .unwrap_or(0);
        Self {
            config,
            selected,
            profiles_collapsed: false,
            reveal_selected_profile: false,
            pending_delete: None,
            delete_icon: load_action_icon(
                ctx,
                "delete-profile",
                include_bytes!("../assets/delete-profile.png"),
            ),
            connect_icon: load_action_icon(
                ctx,
                "connect-profile",
                include_bytes!("../assets/connect-profile.png"),
            ),
            disconnect_icon: load_action_icon(
                ctx,
                "disconnect-profile",
                include_bytes!("../assets/disconnect-profile.png"),
            ),
            save_icon: load_action_icon(
                ctx,
                "save-profile",
                include_bytes!("../assets/save-profile.png"),
            ),
            add_icon: load_action_icon(
                ctx,
                "add-profile",
                include_bytes!("../assets/add-profile.png"),
            ),
            settings_icon: load_action_icon(
                ctx,
                "settings",
                include_bytes!("../assets/settings.png"),
            ),
            send_icon: load_action_icon(
                ctx,
                "send-response",
                include_bytes!("../assets/send-response.png"),
            ),
            vpn_password_icon: load_action_icon(
                ctx,
                "use-vpn-password",
                include_bytes!("../assets/use-vpn-password.png"),
            ),
            clear_icon: load_action_icon(
                ctx,
                "clear-output",
                include_bytes!("../assets/clear-output.png"),
            ),
            load_failed,
            dirty: false,
            message,
            session: None,
            helper: helper::Manager::default(),
            batch: None,
            focus_reply: false,
            startup,
            startup_hidden: false,
            startup_error: String::new(),
            auth_prompt: None,
            session_name: String::new(),
            started: None,
            terminal: session_log::SessionLog::new(),
            reply: String::new(),
            secret: true,
            settings: false,
            quitting: false,
            tray,
            state: ConnectionState::Disconnected,
            otp_preview_at: None,
            minimize_on_connect_pending: false,
            memory_probe: None,
            isolated_preview: false,
            updates: updates::Checker::default(),
        }
    }

    fn save_profiles(&mut self) -> bool {
        if self.isolated_preview {
            self.dirty = false;
            self.message = "Preview changes are not saved".into();
            return true;
        }
        if self.load_failed {
            return false;
        }
        for profile in &mut self.config.profiles {
            if let Err(error) = credentials::save(profile) {
                self.message = format!("{error:#}");
                return false;
            }
        }
        let auto_was_enabled = self.config.auto_connect.enabled;
        self.config.auto_connect.repair(&self.config.profiles);
        match self.config.save() {
            Ok(()) => {
                self.dirty = false;
                self.message = if auto_was_enabled && !self.config.auto_connect.enabled {
                    "Profiles saved; startup connection disabled because its profile is no longer eligible".into()
                } else {
                    "Profiles saved".into()
                };
                true
            }
            Err(error) => {
                self.message = format!("{error:#}");
                false
            }
        }
    }

    fn can_connect(&self) -> bool {
        self.session.is_none()
            && !self.quitting
            && !self.load_failed
            && !self.config.profiles.is_empty()
    }

    fn connect(&mut self, ctx: &egui::Context) {
        if !self.can_connect() {
            return;
        }
        if self.isolated_preview {
            self.message = "VPN connections are disabled in this preview".into();
            return;
        }
        self.startup.cancel();
        let Some(profile) = self.config.profiles.get(self.selected) else {
            return;
        };
        if let Err(error) = profile.args() {
            self.message = format!("{error:#}");
            return;
        }
        if self.helper.client.is_none() {
            self.message =
                "System authorization is required. Use Settings → Authorize for this app session."
                    .into();
            return;
        }
        let name = profile.name.clone();
        let trust_host = if profile.always_trust_certificate {
            url::Url::parse(profile.server.trim())
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
        } else {
            None
        };
        if !self.save_profiles() {
            return;
        }
        let batch = match self
            .config
            .profiles
            .get(self.selected)
            .map(batch::Login::for_profile)
            .transpose()
        {
            Ok(batch) => batch.flatten(),
            Err(error) => {
                self.message = format!("{error:#}");
                return;
            }
        };
        let profile = &self.config.profiles[self.selected];
        match Session::start(
            profile,
            self.helper.client.as_mut().expect("authorized helper"),
            trust_host,
            ctx,
        ) {
            Ok(session) => {
                self.terminal = session_log::SessionLog::new();
                self.reply.zeroize();
                self.secret = true;
                self.session = Some(session);
                self.minimize_on_connect_pending = true;
                if batch.is_some()
                    && let Some(profile) = self.config.profiles.get_mut(self.selected)
                {
                    profile.password.zeroize();
                }
                self.batch = batch;
                self.focus_reply = false;
                self.state = ConnectionState::Connecting;
                self.session_name = name;
                self.started = Some(Instant::now());
                self.message.clear();
            }
            Err(error) => {
                self.helper.client = None;
                self.state = ConnectionState::Failed;
                self.message = format!("{error:#}");
            }
        }
    }

    fn disconnect(&mut self) {
        self.minimize_on_connect_pending = false;
        self.startup.cancel();
        self.auth_prompt = None;
        self.batch = None;
        if let Some(session) = &mut self.session {
            match session.interrupt() {
                Ok(()) => {
                    self.state = ConnectionState::Stopping;
                    self.message =
                        "Waiting for OpenConnect to exit and restore network settings…".into()
                }
                Err(error) => self.message = format!("Cannot interrupt session: {error:#}"),
            }
        }
        self.reply.zeroize();
    }

    fn poll(&mut self) {
        self.updates.poll();
        if let Some(message) = self.helper.poll() {
            self.message = message;
        }
        let mut exited = None;
        if let Some(session) = &mut self.session {
            let mut approve_certificate = false;
            for output in session.output.try_iter().take(128) {
                match output {
                    Output::Bytes(bytes) => self.terminal.process(&bytes),
                    Output::Error(error) => self.message = format!("Terminal: {error}"),
                    Output::State(state) => {
                        if !session.stopping
                            || matches!(
                                state,
                                ConnectionState::Disconnected | ConnectionState::Failed
                            )
                        {
                            if self.state != state {
                                self.message.clear();
                            }
                            self.state = state;
                        }
                    }
                    Output::CertificatePrompt => approve_certificate = true,
                }
            }
            if approve_certificate && !session.stopping {
                match session.send("yes", false) {
                    Ok(()) => {
                        self.message =
                            "Server certificate accepted by this profile's Always trust setting"
                                .into()
                    }
                    Err(error) => {
                        self.message = format!("Cannot confirm server certificate: {error:#}")
                    }
                }
            }
            match session.poll_exit() {
                Ok(status) => exited = status,
                Err(error) => self.message = format!("Cannot inspect process: {error:#}"),
            }
        }
        if let Some(status) = exited {
            // Read any already queued final diagnostics before dropping the receiver.
            if let Some(session) = &self.session {
                for output in session.output.try_iter() {
                    if let Output::Bytes(bytes) = output {
                        self.terminal.process(&bytes);
                    }
                }
            }
            let requested_stop = self.session.as_ref().is_some_and(|s| s.stopping);
            self.session = None;
            self.batch = None;
            self.focus_reply = false;
            self.auth_prompt = None;
            self.state = if status.success() || requested_stop {
                ConnectionState::Disconnected
            } else {
                ConnectionState::Failed
            };
            self.reply.zeroize();
            self.started = None;
            self.message = format!("OpenConnect exited: {status}");
        }
        if self.state == ConnectionState::Connected
            && self.batch.is_some()
            && matches!(
                self.message.as_str(),
                "Enter OTP to continue"
                    | "Login failed. Enter the VPN password to try again."
                    | "Batch mode: VPN password sent automatically"
                    | "Batch mode: VPN password retried automatically"
            )
        {
            self.message.clear();
            self.focus_reply = false;
        }
        if matches!(
            self.state,
            ConnectionState::Connected | ConnectionState::Failed
        ) {
            self.batch = None;
            self.auth_prompt = None;
        }
        if let (Some(batch), Some(session)) = (&mut self.batch, &mut self.session)
            && !session.stopping
        {
            let screen = self.terminal.screen().contents();
            match batch.advance(&screen, |password| session.send_secret_if_hidden(password)) {
                Ok(batch::Event::PasswordSent) => {
                    self.message = "Batch mode: VPN password sent automatically".into()
                }
                Ok(batch::Event::PasswordRetried) => {
                    self.message = "Batch mode: VPN password retried automatically".into()
                }
                Ok(batch::Event::ManualPrompt(prompt)) => {
                    self.message = match prompt {
                        batch::Prompt::Otp => "Enter OTP to continue",
                        batch::Prompt::PasswordRetry => {
                            "Login failed. Enter the VPN password to try again."
                        }
                    }
                    .into();
                    self.reply.zeroize();
                    self.secret = true;
                    self.auth_prompt = Some(auth_prompt::Dialog::new(prompt));
                }
                Ok(batch::Event::None) => {
                    if self
                        .auth_prompt
                        .as_ref()
                        .is_some_and(|dialog| batch.manual_prompt(&screen) != Some(dialog.prompt))
                    {
                        self.auth_prompt = None;
                        self.message.clear();
                    }
                }
                Err(error) => {
                    self.message = format!("Batch mode: {error:#}");
                    self.batch = None;
                }
            }
        }
    }

    fn try_startup(&mut self, ctx: &egui::Context) {
        if self.load_failed || self.dirty || self.helper.error.is_some() {
            self.startup.cancel();
        }
        let Some(id) = self.startup.ready(
            self.helper.client.is_some(),
            self.session.is_some(),
            self.quitting,
        ) else {
            return;
        };
        if let Err(error) = self.config.auto_connect.validate(&self.config.profiles) {
            self.message = format!("Startup connection: {error:#}");
            return;
        }
        let Some(index) = self.config.profiles.iter().position(|p| p.id == id) else {
            return;
        };
        self.selected = index;
        self.connect(ctx);
        if self.session.is_some() && self.tray.is_some() {
            self.startup_hidden = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
    }

    fn show_auth_prompt(&mut self, ctx: &egui::Context) {
        if self.auth_prompt.is_some() {
            self.startup_hidden = false;
        }
        let Some(dialog) = &mut self.auth_prompt else {
            return;
        };
        match dialog.show(ctx, &self.session_name) {
            Some(auth_prompt::Action::Cancel) => {
                self.disconnect();
                self.startup_hidden = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            Some(auth_prompt::Action::Submit) => {
                let screen = self.terminal.screen().contents();
                if self
                    .batch
                    .as_ref()
                    .and_then(|batch| batch.manual_prompt(&screen))
                    != Some(dialog.prompt)
                {
                    dialog.error = "The authentication prompt is no longer active".into();
                    return;
                }
                let result = self
                    .session
                    .as_mut()
                    .ok_or_else(|| anyhow::anyhow!("No active VPN session"))
                    .and_then(|session| session.send(&dialog.response, true));
                match result {
                    Ok(()) => {
                        if let Some(batch) = &mut self.batch {
                            batch.manual_response(&screen);
                        }
                        self.auth_prompt = None;
                        self.message.clear();
                    }
                    Err(error) => dialog.error = format!("{error:#}"),
                }
            }
            None => {}
        }
    }

    fn profiles(
        &mut self,
        ctx: &egui::Context,
    ) -> egui::InnerResponse<(
        Option<egui::scroll_area::ScrollAreaOutput<()>>,
        egui::Rect,
        egui::Rect,
    )> {
        let compact = self.profiles_collapsed;
        let panel = if compact {
            egui::SidePanel::left("profiles_compact")
                .exact_width(44.0)
                .resizable(false)
        } else {
            let heading = egui::TextStyle::Heading.resolve(&ctx.style());
            let title_width = ctx.fonts_mut(|fonts| {
                fonts
                    .layout_no_wrap("OpenConnect EZ".into(), heading, Color32::WHITE)
                    .size()
                    .x
            });
            let min_width =
                (title_width + BUTTON_HEIGHT + ctx.style().spacing.item_spacing.x + 16.0).ceil();
            egui::SidePanel::left("profiles")
                .default_width(min_width)
                .min_width(min_width)
                .max_width((ctx.content_rect().width() - 520.0).max(min_width))
                .resizable(true)
        };
        panel.show(ctx, |ui| {
            // Keep the compact actions reachable independently of list scrolling.
            let caption_height = if compact {
                0.0
            } else {
                ui.fonts_mut(|fonts| {
                    fonts
                        .layout(
                            "Rust interface · OpenConnect engine".into(),
                            egui::TextStyle::Small.resolve(ui.style()),
                            Color32::GRAY,
                            ui.available_width(),
                        )
                        .size()
                        .y
                })
            };
            let actions_top_padding = f32::from(SECTION_TOP_INSET);
            let action_spacing = ui.spacing().item_spacing.y;
            let caption_spacing = if compact { 0.0 } else { actions_top_padding };
            let footer_height = 2.0 * actions_top_padding
                + 2.0 * BUTTON_HEIGHT
                + action_spacing
                + caption_spacing
                + caption_height;
            let footer = egui::TopBottomPanel::bottom("profiles_footer")
                .frame(egui::Frame::NONE)
                .exact_height(footer_height)
                .show_inside(ui, |ui| {
                    // Count each gap explicitly; implicit row spacing left an extra bottom inset.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(actions_top_padding);
                    let alignment = if compact {
                        egui::Align::Center
                    } else {
                        egui::Align::Min
                    };
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(if compact { 0 } else { 2 }, 0))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(ui.available_width(), 0.0),
                                egui::Layout::top_down(alignment),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = action_spacing;
                                    ui.add_enabled_ui(
                                        self.session.is_none() && !self.load_failed,
                                        |ui| {
                                            if sidebar_action(
                                                ui,
                                                &self.add_icon,
                                                "Add profile",
                                                compact,
                                            )
                                            .clicked()
                                            {
                                                self.config
                                                    .profiles
                                                    .push(profile::Profile::default());
                                                self.selected = self.config.profiles.len() - 1;
                                                self.dirty = true;
                                                self.message = "Unsaved changes".into();
                                                self.reveal_selected_profile = true;
                                            }
                                        },
                                    );
                                    if sidebar_action(ui, &self.settings_icon, "Settings", compact)
                                        .clicked()
                                    {
                                        self.settings = !self.settings;
                                    }
                                },
                            );
                        });
                    if !compact {
                        ui.add_space(caption_spacing);
                        ui.label(
                            RichText::new("Rust interface · OpenConnect engine")
                                .small()
                                .color(Color32::GRAY),
                        );
                    }
                    ui.add_space(actions_top_padding);
                });
            ui.add_space(16.0);
            let header = ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), BUTTON_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let toggle = sidebar_toggle(ui, compact);
                    if !compact {
                        ui.heading("OpenConnect EZ");
                    }
                    toggle
                },
            );
            let toggle = header.inner;
            if toggle.clicked() {
                self.profiles_collapsed = !compact;
                ctx.request_repaint();
            }
            if compact {
                return (None, footer.response.rect, toggle.rect);
            }
            ui.add_space(24.0);
            ui.label(RichText::new("PROFILES").small().strong());
            let list_bottom = footer.response.rect.top() - 10.0;
            let mut clip = ui.clip_rect();
            clip.max.y = clip.max.y.min(list_bottom);
            ui.set_clip_rect(clip);
            let list_height = (list_bottom - ui.cursor().top()).max(0.0);
            // Reserve a gutter so the scrollbar never covers profile buttons.
            ui.spacing_mut().scroll.floating = false;
            ui.spacing_mut().scroll.bar_width = 4.0;
            ui.spacing_mut().scroll.bar_inner_margin = 4.0;
            ui.spacing_mut().scroll.bar_outer_margin = 0.0;
            let list = egui::ScrollArea::vertical()
                .id_salt("profile_list")
                .auto_shrink([false, false])
                .max_height(list_height)
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::same(2))
                        .show(ui, |ui| {
                            ui.add_enabled_ui(self.session.is_none() && !self.load_failed, |ui| {
                                for (index, profile) in self.config.profiles.iter().enumerate() {
                                    let response = ui.add_sized(
                                        [ui.available_width(), ui.spacing().interact_size.y],
                                        egui::Button::selectable(
                                            index == self.selected,
                                            &profile.name,
                                        )
                                        .truncate(),
                                    );
                                    if response.clicked() {
                                        self.selected = index;
                                    }
                                    if self.reveal_selected_profile && index == self.selected {
                                        response.scroll_to_me(Some(egui::Align::BOTTOM));
                                    }
                                }
                            });
                        });
                });
            self.reveal_selected_profile = false;
            (Some(list), footer.response.rect, toggle.rect)
        })
    }

    fn delete_profile(&mut self, id: &str) {
        if self.session.is_some() || self.load_failed || self.config.profiles.is_empty() {
            return;
        }
        let Some(index) = self.config.profiles.iter().position(|p| p.id == id) else {
            return;
        };
        let old_auto_connect = self.config.auto_connect.clone();
        let removed = self.config.profiles.remove(index);
        self.dirty = true;
        if self.save_profiles() {
            if !self.isolated_preview
                && let Err(error) = credentials::remove(&removed.id)
            {
                self.message = format!("Profile deleted, but {error:#}");
            }
            self.selected = index.saturating_sub(1);
        } else {
            self.config.profiles.insert(index, removed);
            self.config.auto_connect = old_auto_connect;
        }
    }

    // Called in a right-to-left header: deletion stays at the outer right.
    fn profile_actions(&mut self, ui: &mut egui::Ui) {
        let editable =
            self.session.is_none() && !self.load_failed && !self.config.profiles.is_empty();
        ui.spacing_mut().button_padding = egui::vec2(6.0, 4.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        if ui
            .add_enabled(editable, action_button("Delete profile", &self.delete_icon))
            .clicked()
        {
            self.pending_delete = self
                .config
                .profiles
                .get(self.selected)
                .map(|p| p.id.clone());
        }
        if ui
            .add_enabled(
                editable && self.dirty,
                action_button("Save profile", &self.save_icon),
            )
            .clicked()
        {
            self.save_profiles();
        }
        if self.session.is_some() {
            let stopping = self.session.as_ref().is_some_and(|s| s.stopping);
            let hint = if stopping {
                "Send interrupt again while waiting for network cleanup"
            } else {
                "Disconnect VPN"
            };
            if ui
                .add(action_button("Disconnect", &self.disconnect_icon))
                .on_hover_text(hint)
                .clicked()
            {
                self.disconnect();
            }
        } else if ui
            .add_enabled(
                self.can_connect(),
                action_button("Connect", &self.connect_icon),
            )
            .clicked()
        {
            self.connect(ui.ctx());
        }
    }

    fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(id) = self.pending_delete.clone() else {
            return;
        };
        let Some(name) = self
            .config
            .profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.clone())
        else {
            self.pending_delete = None;
            return;
        };
        if self.session.is_some() || self.load_failed {
            self.pending_delete = None;
            return;
        }
        let response = egui::Modal::new(egui::Id::new("confirm_delete_profile")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.heading("Delete profile?");
            ui.label(format!("Delete ‘{name}’ and its saved VPN password?"));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    return Some(false);
                }
                if ui
                    .add(egui::Button::new("Delete profile").fill(Color32::from_rgb(170, 45, 45)))
                    .clicked()
                {
                    return Some(true);
                }
                None
            })
            .inner
        });
        if response.inner == Some(true) {
            self.pending_delete = None;
            self.delete_profile(&id);
        } else if response.inner == Some(false) || response.should_close() {
            self.pending_delete = None;
        }
    }

    fn editor(&mut self, ui: &mut egui::Ui) {
        let Some(profile) = self.config.profiles.get_mut(self.selected) else {
            ui.label("Add a profile to get started.");
            return;
        };
        let mut changed = false;
        let editable = self.session.is_none() && !self.load_failed;
        egui::CollapsingHeader::new("Connection settings")
            .id_salt(("connection_settings", profile.id.clone()))
            .default_open(true)
            .show(ui, |ui| {
                ui.add_enabled_ui(editable, |ui| {
                    for (label, value, hint) in [
                        ("Name", &mut profile.name, "Work VPN"),
                        ("Server", &mut profile.server, "https://vpn.example.com"),
                        ("Username", &mut profile.username, "Ask during login"),
                        (
                            "Authentication group",
                            &mut profile.authgroup,
                            "Server default",
                        ),
                    ] {
                        form_row(ui, label, |ui| {
                            changed |= ui
                                .add(
                                    singleline(value)
                                        .desired_width(f32::INFINITY)
                                        .hint_text(hint),
                                )
                                .changed();
                        });
                        if label == "Username" {
                            let input_height = ui.spacing().interact_size.y;
                            form_row(ui, "Password", |ui| {
                                let width = ui.available_width();
                                let save_label = if cfg!(target_os = "macos") {
                                    "Save VPN password in Keychain"
                                } else {
                                    "Save VPN password in system keyring"
                                };
                                let natural_save_width = ui
                                    .painter()
                                    .layout_no_wrap(
                                        save_label.into(),
                                        egui::TextStyle::Body.resolve(ui.style()),
                                        ui.visuals().text_color(),
                                    )
                                    .size()
                                    .x
                                    + ui.spacing().icon_width
                                    + ui.spacing().icon_spacing;
                                let gap = ui.spacing().item_spacing.x;
                                let save_width =
                                    natural_save_width.min((width - 80.0 - gap).max(0.0));
                                let password_width = (width - save_width - gap).max(0.0);
                                ui.horizontal(|ui| {
                                    let hint = if profile.remember_password {
                                        "Enter or replace saved password"
                                    } else {
                                        "VPN password (optional)"
                                    };
                                    if ui
                                        .add_sized(
                                            [password_width, input_height],
                                            singleline(&mut *profile.password)
                                                .password(true)
                                                .hint_text(hint),
                                        )
                                        .changed()
                                    {
                                        if profile.remember_password {
                                            profile.password_changed = true;
                                        }
                                        changed = true;
                                    }
                                    if ui
                                        .add_sized(
                                            [save_width, ui.spacing().interact_size.y],
                                            egui::Checkbox::new(
                                                &mut profile.remember_password,
                                                save_label,
                                            ),
                                        )
                                        .on_hover_text(save_label)
                                        .changed()
                                    {
                                        profile.password_changed = true;
                                        changed = true;
                                    }
                                });
                            });
                        }
                    }
                    form_row(ui, "Protocol", |ui| {
                        let label = profile::PROTOCOLS
                            .iter()
                            .find(|(id, _)| *id == profile.protocol)
                            .map(|(_, label)| *label)
                            .unwrap_or("Unknown");
                        egui::ComboBox::from_id_salt("protocol")
                            .width(ui.available_width())
                            .selected_text(label)
                            .show_ui(ui, |ui| {
                                for (id, label) in profile::PROTOCOLS {
                                    changed |= ui
                                        .selectable_value(
                                            &mut profile.protocol,
                                            (*id).into(),
                                            *label,
                                        )
                                        .changed();
                                }
                            });
                    });
                });
                egui::CollapsingHeader::new("Connection behavior")
                    .id_salt(("connection_behavior", &profile.id))
                    .default_open(false)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(editable, |ui| {
                            for (label, setting, range, default_label, suffix, hint) in [
                                (
                                    "DPD interval",
                                    &mut profile.dpd_interval,
                                    2..=3600,
                                    "Server default",
                                    "s",
                                    "Check whether the VPN peer is reachable at this interval. This can help detect a lost connection, but does not guarantee prevention of a server idle timeout.",
                                ),
                                (
                                    "Reconnect timeout",
                                    &mut profile.reconnect_timeout,
                                    0..=86400,
                                    "300",
                                    "s",
                                    "How long OpenConnect retries after a recoverable connection loss. Zero allows one immediate attempt without further retries. A server-terminated or expired session may require a new login and OTP.",
                                ),
                                (
                                    "Tunnel MTU",
                                    &mut profile.mtu,
                                    576..=65535,
                                    "Automatic",
                                    "bytes",
                                    "Request this tunnel packet size from the server. A smaller value can help when some sites or large transfers stall. IPv6 requires an MTU of at least 1280. Leave automatic unless troubleshooting.",
                                ),
                            ] {
                                form_row(ui, label, |ui| {
                                    ui.horizontal(|ui| {
                                        let mut number = optional_number::Number::new(*setting);
                                        let mut field = singleline(&mut number)
                                            .hint_text(default_label)
                                            .desired_width((ui.available_width() - 80.0).max(24.0));
                                        if setting.is_some_and(|value| !range.contains(&value)) {
                                            field = field.text_color(ui.visuals().error_fg_color);
                                        }
                                        if ui.add(field).changed() {
                                            *setting = number.value();
                                            changed = true;
                                        }
                                        ui.weak(suffix);
                                        help_hint(ui, &format!("{hint}\nAccepted range: {}–{} {suffix}. Leave empty to use the default.", range.start(), range.end()));
                                    });
                                });
                            }
                            changed |= ui
                                .checkbox(&mut profile.disable_dtls, "Disable DTLS / UDP")
                                .on_hover_text("Use TLS instead of DTLS/ESP when UDP is blocked or unstable. This may reduce performance.")
                                .changed();
                            ui.weak("Server idle and session timeouts are controlled by the VPN administrator.");
                        });
                    });
            });
        egui::CollapsingHeader::new("Batch mode").id_salt(("batch_mode", &profile.id)).show(ui, |ui| {
            ui.add_enabled_ui(editable, |ui| {
                changed |= ui.checkbox(&mut profile.batch_mode.enabled, "Enable batch mode (enter OTP manually)").changed();
                form_row(ui, "Password prompt", |ui| {
                    changed |= ui.add(singleline(&mut profile.batch_mode.password_prompt).desired_width(f32::INFINITY).hint_text("Password:")).changed();
                });
                form_row(ui, "OTP prompt", |ui| {
                    changed |= ui.add(singleline(&mut profile.batch_mode.otp_prompt).desired_width(f32::INFINITY).hint_text("Response:")).changed();
                });
                form_row(ui, "OTP message", |ui| {
                    ui.horizontal(|ui| {
                        let width = (ui.available_width() - 34.0).max(24.0);
                        changed |= ui.add(singleline(&mut profile.batch_mode.otp_message).desired_width(width).hint_text("Optional server message")).changed();
                        help_hint(ui, "When set, the non-empty line immediately before OTP prompt must match this message. Leave empty to match only OTP prompt. Case and surrounding whitespace are ignored.");
                    });
                });
                ui.weak("Use complete, distinct prompt labels from your server. Username and authentication group use this profile's values. The VPN password is sent once; OTP and unknown prompts stay manual.");
            });
        });
        egui::CollapsingHeader::new("Routes and DNS").show(ui, |ui| {
            ui.add_enabled_ui(editable, |ui| {
                changed |= ui.checkbox(&mut profile.network.automatic_routes, "Receive routes from server automatically").changed();
                if !profile.network.automatic_routes {
                    ui.label("Manual VPN routes (IPv4/IPv6 CIDR, separated by spaces or newlines)");
                    changed |= ui.add(egui::TextEdit::multiline(&mut profile.network.routes).desired_width(f32::INFINITY).desired_rows(2).hint_text("10.0.0.0/8\n2001:db8::/32")).changed();
                    ui.weak("Empty: no server routes or default route. Tunnel and VPN gateway routes remain necessary.");
                }
                changed |= ui.checkbox(&mut profile.network.automatic_dns, "Receive DNS from server automatically").changed();
                if !profile.network.automatic_dns {
                    ui.label("Manual DNS servers (IPv4/IPv6 addresses)");
                    changed |= ui.add(singleline(&mut profile.network.dns_servers).desired_width(f32::INFINITY).hint_text("10.0.0.53, 2001:db8::53")).changed();
                    ui.label("DNS search domains (optional)");
                    changed |= ui.add(singleline(&mut profile.network.search_domains).desired_width(f32::INFINITY).hint_text("corp.example.com")).changed();
                    ui.weak("Empty DNS servers: keep system DNS. Ensure manual routes can reach your DNS servers.");
                }
            });
        });
        egui::CollapsingHeader::new("Certificates").show(ui, |ui| {
            ui.add_enabled_ui(editable, |ui| {
                for (label, value) in [
                    ("Client certificate", &mut profile.certificate),
                    ("Private key", &mut profile.private_key),
                    ("CA certificate", &mut profile.ca_file),
                ] {
                    form_row(ui, label, |ui| {
                        changed |= ui.add(singleline(value).desired_width(f32::INFINITY).hint_text("Absolute file path (optional)")).changed();
                    });
                }
                changed |= ui.checkbox(&mut profile.always_trust_certificate, "Always trust this server's certificate").changed();
                if profile.always_trust_certificate { ui.label("Untrusted certificates for this profile's hostname will be accepted automatically."); }
            });
        });
        if changed {
            self.dirty = true;
            self.message = "Unsaved changes".into();
        }
    }

    fn right_panel(
        &mut self,
        ctx: &egui::Context,
    ) -> egui::InnerResponse<(
        egui::scroll_area::ScrollAreaOutput<egui::Rect>,
        egui::Rect,
        egui::Rect,
        egui::Rect,
    )> {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(ui.max_rect()));
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            let output_height = (ui.available_height() * 0.38).clamp(210.0, 320.0);
            let mut output_frame = egui::Frame::side_top_panel(ui.style());
            output_frame.inner_margin.top = SECTION_TOP_INSET;
            let settings_margin = egui::Margin {
                right: output_frame.inner_margin.right,
                ..Default::default()
            };
            let terminal = egui::TopBottomPanel::bottom("session_output_panel")
                .frame(output_frame)
                .exact_height(output_height)
                .resizable(false)
                .show_inside(ui, |ui| self.terminal(ui));
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.set_max_width(
                    (ui.available_width() - f32::from(settings_margin.right)).max(0.0),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.profile_actions(ui);
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        let profile_name = if self.session.is_some() {
                            Some(self.session_name.as_str())
                        } else {
                            self.config
                                .profiles
                                .get(self.selected)
                                .map(|p| p.name.as_str())
                        };
                        let title = profile_name
                            .filter(|name| !name.trim().is_empty())
                            .map_or_else(
                                || "Connection".to_owned(),
                                |name| format!("Connection - {name}"),
                            );
                        ui.add(egui::Label::new(RichText::new(title).heading()).truncate());
                    });
                });
            });
            ui.add_space(4.0);
            let section_spacing = ui.spacing().item_spacing.y;
            ui.spacing_mut().item_spacing.y = 0.0;
            let status = egui::Frame::NONE
                .inner_margin(settings_margin)
                .show(ui, |ui| {
                    ui.with_layout(egui::Layout::top_down(egui::Align::RIGHT), |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let color = if !self.message.is_empty() {
                            Color32::from_rgb(158, 72, 30)
                        } else {
                            match self.state {
                                ConnectionState::Connected => Color32::from_rgb(32, 164, 91),
                                ConnectionState::Failed => Color32::from_rgb(196, 72, 48),
                                ConnectionState::Disconnected => ui.visuals().weak_text_color(),
                                _ => Color32::from_rgb(196, 126, 0),
                            }
                        };
                        let current_status = if !self.message.is_empty() {
                            self.message.as_str()
                        } else if self.dirty && self.session.is_none() {
                            "Unsaved changes"
                        } else {
                            self.state.label()
                        };
                        let status = if let Some(started) = self.started {
                            format!(
                                "{} · {}",
                                current_status,
                                format_duration(started.elapsed())
                            )
                        } else {
                            current_status.into()
                        };
                        let single_line =
                            status.lines().map(str::trim).collect::<Vec<_>>().join(" ");
                        ui.add(
                            egui::Label::new(RichText::new(single_line).color(color)).truncate(),
                        )
                        .on_hover_text(status);
                    });
                });
            ui.add_space(f32::from(SECTION_TOP_INSET));
            ui.spacing_mut().item_spacing.y = section_spacing;
            // The output panel is already painted. Bound the settings painter
            // too: ScrollArea normally expands its clip for widget shadows,
            // which must not let labels cross into the pinned output header.
            let settings_bottom = terminal.response.rect.top() - 12.0;
            let mut settings_clip = ui.clip_rect();
            settings_clip.max.y = settings_clip.max.y.min(settings_bottom);
            ui.set_clip_rect(settings_clip);
            let body_height = (settings_bottom - ui.cursor().top()).max(0.0);
            let settings = egui::ScrollArea::vertical()
                .id_salt("connection_body")
                .auto_shrink([false, false])
                .max_width(ui.available_width())
                .max_height(body_height)
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(settings_margin)
                        .show(ui, |ui| {
                            self.editor(ui);
                        });
                    ui.add_space(16.0);
                    ui.clip_rect()
                });
            (
                settings,
                terminal.response.rect,
                terminal.inner,
                status.response.rect,
            )
        })
    }

    fn terminal(&mut self, ui: &mut egui::Ui) -> egui::Rect {
        ui.horizontal(|ui| {
            ui.strong("Session output");
            help_hint(ui, "Read the prompt, then send a response below. Certificate decisions are handled by OpenConnect.");
            if self.session.is_none()
                && compact_button(ui, icon_button(&self.clear_icon), "Clear session output").clicked()
            {
                self.terminal = session_log::SessionLog::new();
            }
            if let Some(profile) = self.config.profiles.get_mut(self.selected) {
                let debug = ui.add_enabled(
                    self.session.is_none() && !self.load_failed,
                    egui::Checkbox::new(&mut profile.debug, "Debug"),
                );
                if debug.changed() {
                    self.dirty = true;
                }
                debug
                    .on_hover_text("Save with this profile. Enable verbose OpenConnect output for the next connection.")
                    .on_disabled_hover_text("Disconnect before changing this profile's debug output.");
            }
        });
        let batch_enabled = self
            .config
            .profiles
            .get(self.selected)
            .is_some_and(|p| p.batch_mode.enabled);
        let row_height = ui.spacing().interact_size.y.max(
            ui.text_style_height(&egui::TextStyle::Button) + 2.0 * ui.spacing().button_padding.y,
        );
        let controls_height = row_height + ui.spacing().item_spacing.y;
        let height = (ui.available_height() - controls_height - 24.0 - 8.0).max(30.0);
        egui::Frame::new()
            .fill(Color32::from_rgb(22, 28, 38))
            .inner_margin(12.0)
            .corner_radius(8.0)
            .show(ui, |ui| {
                let viewport_width = ui.available_width();
                egui::ScrollArea::both()
                    .id_salt("session_output")
                    .auto_shrink([false, false])
                    .max_width(viewport_width)
                    .max_height(height)
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.set_min_width(viewport_width);
                        let content = self.terminal.contents();
                        let content = if content.is_empty() {
                            "OpenConnect output will appear here."
                        } else {
                            content
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(content)
                                    .monospace()
                                    .size(12.0)
                                    .color(Color32::from_rgb(219, 229, 244)),
                            )
                            .wrap_mode(egui::TextWrapMode::Extend),
                        );
                        // Keep the last line clear of the overlay scrollbar
                        // while selecting and copying terminal output.
                        ui.add_space(12.0);
                    });
            });
        let can_reply = self.session.as_ref().is_some_and(|s| !s.stopping);
        let controls = ui.add_enabled_ui(can_reply, |ui| {
            let saved = self
                .config
                .profiles
                .get(self.selected)
                .is_some_and(|p| p.remember_password || !p.password.is_empty());
            let (password_label, password_hint) = if self
                .config
                .profiles
                .get(self.selected)
                .is_some_and(|p| p.remember_password)
            {
                (
                    "Send saved VPN password",
                    "Send this profile’s VPN password from the credential store. The terminal must have echo turned off.",
                )
            } else {
                (
                    "Use VPN password",
                    "Send the VPN password entered in Connection settings. The terminal must have echo turned off.",
                )
            };
            let spacing = ui.spacing();
            let button_font = egui::TextStyle::Button.resolve(ui.style());
            let text_width = |text, font| {
                ui.fonts_mut(|fonts| {
                    fonts.layout_no_wrap(text, font, Color32::WHITE).size().x
                })
            };
            let button_width = |text: &str| {
                text_width(text.into(), button_font.clone())
                    + ACTION_ICON_SIZE + spacing.icon_spacing + 2.0 * spacing.button_padding.x
            };
            let secret_width = text_width("Secret".into(), egui::TextStyle::Body.resolve(ui.style()))
                + spacing.icon_width + spacing.icon_spacing;
            let controls_width = secret_width + HELP_ICON_SIZE + button_width("Send")
                + 3.0 * spacing.item_spacing.x
                + if batch_enabled {
                    0.0
                } else {
                    button_width(password_label) + spacing.item_spacing.x
                };
            let reply_width = (ui.available_width() - controls_width).max(24.0);
            ui.horizontal(|ui| {
                let response = ui.add_sized(
                    [reply_width, BUTTON_HEIGHT],
                    singleline(&mut self.reply)
                        .password(self.secret)
                        .hint_text("Response to current prompt")
                        .desired_width(f32::INFINITY),
                );
                if self.focus_reply {
                    response.request_focus();
                    response.scroll_to_me(Some(egui::Align::Center));
                    self.focus_reply = false;
                }
                ui.checkbox(&mut self.secret, "Secret");
                help_hint(ui, "Secret input is masked and requires terminal echo to be off. Uncheck for group choices or yes/no.");
            if !batch_enabled
                && ui
                    .add_enabled(saved, action_button(password_label, &self.vpn_password_icon))
                    .on_hover_text(password_hint)
                    .on_disabled_hover_text(password_hint)
                    .clicked()
            {
                let current_prompt = self.terminal.screen().contents();
                let current_prompt = current_prompt
                    .trim_end()
                    .lines()
                    .last()
                    .unwrap_or("")
                    .to_lowercase();
                if current_prompt.contains("administrator") || current_prompt.contains("sudo") {
                    self.message =
                        "The saved VPN password cannot be used for the macOS administrator prompt."
                            .into();
                } else if let Some(profile) = self.config.profiles.get(self.selected) {
                    let password = if profile.password.is_empty() {
                        credentials::load(profile)
                    } else {
                        Ok(zeroize::Zeroizing::new(profile.password.to_string()))
                    };
                    let result = password.and_then(|password| {
                        self.session
                            .as_mut()
                            .expect("active session")
                            .send(&password, true)
                    });
                    self.message = match result {
                        Ok(()) => {
                            if let Some(profile) = self.config.profiles.get_mut(self.selected) {
                                profile.password.zeroize();
                            }
                            "VPN password sent".into()
                        }
                        Err(error) => format!("{error:#}"),
                    };
                }
            }
                let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.add(action_button("Send", &self.send_icon)).clicked() || enter)
                    && let Some(session) = &mut self.session
                {
                    match session.send(&self.reply, self.secret) {
                        Ok(()) => {
                            if let Some(batch) = &mut self.batch {
                                batch.manual_response(&self.terminal.screen().contents());
                            }
                            self.reply.zeroize();
                            self.message.clear();
                            response.request_focus();
                        }
                        Err(error) => self.message = format!("{error:#}"),
                    }
                }
            });
        });
        controls.response.rect
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if let Some((started, phase, finish)) = &mut self.memory_probe {
            let next = (started.elapsed().as_secs() / 5).min(u64::from(*finish)) as u8;
            if next != *phase {
                *phase = next;
                let (name, command) = match if next == *finish { 5 } else { next % 4 } {
                    1 => ("minimized", egui::ViewportCommand::Minimized(true)),
                    2 => ("restored", egui::ViewportCommand::Minimized(false)),
                    3 => ("hidden", egui::ViewportCommand::Visible(false)),
                    0 => ("shown", egui::ViewportCommand::Visible(true)),
                    _ => ("finished", egui::ViewportCommand::Close),
                };
                println!("Memory probe: {name}");
                if next == *finish {
                    self.quitting = true;
                }
                ctx.send_viewport_cmd(command);
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.poll();
        if self.minimize_on_connect_pending
            && matches!(
                self.state,
                ConnectionState::Connected
                    | ConnectionState::Disconnected
                    | ConnectionState::Failed
            )
        {
            self.minimize_on_connect_pending = false;
            if self.state == ConnectionState::Connected
                && self.config.minimize_on_connect
                && self.tray.is_some()
                && !self.quitting
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
        }
        if self.otp_preview_at.is_some_and(|at| Instant::now() >= at) {
            self.otp_preview_at = None;
            self.auth_prompt = Some(auth_prompt::Dialog::new(batch::Prompt::Otp));
        }
        let actions: Vec<_> = self
            .tray
            .as_ref()
            .map(|t| t.actions.try_iter().collect())
            .unwrap_or_default();
        for action in actions {
            match action {
                tray::Action::Show => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                tray::Action::Connect => {
                    if self.can_connect() {
                        dock::show(ctx);
                        self.connect(ctx);
                    }
                }
                tray::Action::Disconnect => self.disconnect(),
                tray::Action::Quit => self.request_quit(ctx),
            }
        }
        #[cfg(target_os = "linux")]
        while gtk::events_pending() {
            gtk::main_iteration_do(false);
        }
        #[cfg(target_os = "linux")]
        ctx.request_repaint_after(Duration::from_millis(100));
        if dock::take_reopen() && !self.quitting {
            self.startup_hidden = false;
            dock::show(ctx);
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Q)) {
            self.request_quit(ctx);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.auth_prompt.is_some() && !self.quitting {
                self.disconnect();
                self.startup_hidden = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            } else if !self.quitting && self.tray.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            } else if self.session.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.request_quit(ctx);
            } else if self.dirty && !self.save_profiles() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.quitting = false;
            }
        }
        self.try_startup(ctx);
        if self.startup_hidden
            && (self.state == ConnectionState::Failed
                || (self.batch.is_none() && self.message.starts_with("Batch mode:")))
        {
            self.startup_hidden = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if self.quitting && self.session.is_none() {
            if !self.dirty || self.save_profiles() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.quitting = false;
            }
        }
        let can_connect = self.can_connect();
        if let Some(tray) = &mut self.tray
            && let Err(error) = tray.update(
                self.state,
                self.session.is_some(),
                can_connect,
                self.config.tray_color_mode,
                self.started.map(|s| s.elapsed()),
            )
        {
            self.message = format!("Menu bar icon: {error:#}");
        }
        if !window_activity::should_draw(
            frame,
            ctx.input(|input| input.viewport().minimized.unwrap_or(false)),
            self.auth_prompt.is_some(),
        ) {
            // Session output, helper/tray events, shutdown and authentication still
            // run while hidden. Let text/layout caches expire without rebuilding
            // every profile row and terminal galley once a second in the tray.
            ctx.request_repaint_after(Duration::from_secs(1));
            return;
        }
        self.profiles(ctx);
        self.right_panel(ctx);
        egui::Window::new("Settings")
            .open(&mut self.settings)
            .resizable(false)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.strong(concat!("OpenConnect EZ ", env!("CARGO_PKG_VERSION")));
                ui.hyperlink_to("GitHub", updates::PROJECT);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!matches!(self.updates.status, updates::Status::Checking), egui::Button::new("Check for updates")).clicked() {
                        self.updates.start(ctx);
                    }
                    ui.hyperlink_to("Releases", updates::RELEASES);
                });
                match &self.updates.status {
                    updates::Status::Idle => { ui.weak("Check for a newer stable release on GitHub."); }
                    updates::Status::Checking => { ui.label("Checking for updates…"); }
                    updates::Status::Current => { ui.label("No newer stable release is available."); }
                    updates::Status::Error => { ui.label("Could not check for updates. Try again or open Releases."); }
                    updates::Status::Available(update) => {
                        ui.strong(format!("OpenConnect EZ {} is available", update.version));
                        ui.horizontal_wrapped(|ui| {
                            if let Some(url) = &update.dmg_url { ui.hyperlink_to("Download DMG", url); }
                            if let Some(url) = &update.checksum_url { ui.hyperlink_to("SHA-256", url); }
                            ui.hyperlink_to("View release", &update.release_url);
                        });
                        if !update.notes.is_empty() {
                            ui.collapsing("Release notes", |ui| {
                                egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| { ui.label(&update.notes); });
                            });
                        }
                        ui.weak("Quit OpenConnect EZ and wait for VPN cleanup before replacing the app from the DMG.");
                    }
                }
                ui.add_space(8.0);
                ui.label("Appearance");
                let previous = self.config.theme;
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.config.theme, Theme::System, "System");
                    ui.selectable_value(&mut self.config.theme, Theme::Light, "Light");
                    ui.selectable_value(&mut self.config.theme, Theme::Dark, "Dark");
                });
                if previous != self.config.theme {
                    ctx.set_theme(self.config.theme.preference());
                    if !self.isolated_preview && !self.load_failed && let Err(error) = Config::save_theme(self.config.theme) { self.message = format!("Cannot save appearance: {error:#}"); }
                }
                let previous_tray_mode = self.config.tray_color_mode;
                ui.add_enabled_ui(!self.load_failed, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Color-code the tray icon");
                        egui::ComboBox::from_id_salt("tray_color_mode")
                            .selected_text(self.config.tray_color_mode.label())
                            .show_ui(ui, |ui| {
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
                            });
                    });
                });
                if previous_tray_mode != self.config.tray_color_mode {
                    if !self.isolated_preview
                        && let Err(error) = Config::save_tray_color_mode(self.config.tray_color_mode)
                    {
                        self.config.tray_color_mode = previous_tray_mode;
                        self.message = format!("Cannot save tray appearance: {error:#}");
                    }
                    ctx.request_repaint();
                }
                ui.separator();
                let previous_minimize = self.config.minimize_on_connect;
                ui.add_enabled_ui(!self.load_failed, |ui| {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.config.minimize_on_connect, "Minimize on successful connect");
                        help_hint(ui, "Hide the main window in the menu bar once the VPN tunnel is connected. Applies to manual and startup connections, including after OTP. Does not hide on an error or merely after sending a response.");
                    });
                });
                if !self.isolated_preview && previous_minimize != self.config.minimize_on_connect && let Err(error) = Config::save_minimize_on_connect(self.config.minimize_on_connect) {
                    self.config.minimize_on_connect = previous_minimize;
                    self.message = format!("Cannot save window behavior: {error:#}");
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.strong("Startup connection");
                    help_hint(ui, "Select a saved profile with Batch mode enabled and its VPN password in the system keyring. After system authorization the app connects once and hides in the menu bar. An OTP or VPN password retry prompt restores the main window. This setting applies on the next launch.");
                });
                let previous_auto = self.config.auto_connect.clone();
                ui.add_enabled_ui(!self.load_failed, |ui| {
                    let selected_name = self.config.profiles.iter().find(|p| Some(&p.id) == self.config.auto_connect.profile_id.as_ref() && p.batch_mode.enabled).map(|p| p.name.chars().take(50).collect::<String>()).unwrap_or_else(|| "Select a Batch mode profile".into());
                    egui::ComboBox::from_id_salt("startup_profile").width(280.0).selected_text(selected_name).show_ui(ui, |ui| {
                        for profile in self.config.profiles.iter().filter(|p| p.batch_mode.enabled) {
                            ui.selectable_value(&mut self.config.auto_connect.profile_id, Some(profile.id.clone()), &profile.name);
                        }
                    });
                    let eligible = self.config.profiles.iter().any(|p| Some(&p.id) == self.config.auto_connect.profile_id.as_ref() && p.batch_mode.enabled);
                    ui.add_enabled(eligible, egui::Checkbox::new(&mut self.config.auto_connect.enabled, "Connect automatically on startup"));
                });
                if previous_auto != self.config.auto_connect {
                    self.startup.cancel();
                    self.startup_error.clear();
                    if !self.isolated_preview && let Err(error) = Config::save_auto_connect(&self.config.auto_connect) {
                        self.config.auto_connect = previous_auto;
                        self.startup_error = format!("Cannot save startup connection: {error:#}");
                        self.message = self.startup_error.clone();
                    }
                }
                if !self.startup_error.is_empty() { ui.colored_label(Color32::from_rgb(196,72,48), &self.startup_error); }
                ui.separator();
                ui.strong(format!("Bundled OpenConnect {}", engine::version()));
                ui.label(
                    "OpenConnect, TLS libraries, CA certificates and vpnc-script are included.",
                );
                ui.label("No separate VPN engine installation is required.");
                if let Err(error) = engine::Engine::locate() {
                    ui.colored_label(Color32::from_rgb(158, 72, 30), format!("{error:#}"));
                }
                if let Ok(path) = config::config_path() { ui.label(format!("Profiles: {}", path.display())); }
                ui.label("Passwords and session output are never written to profiles.");
                ui.separator();
                ui.label(if self.helper.client.is_some() { "System authorization: ready for this app session" } else if self.helper.authorizing() { "Waiting for system authorization…" } else { "System authorization: unavailable" });
                if let Some(error) = &self.helper.error { ui.colored_label(Color32::from_rgb(158, 72, 30), error); }
                if ui.add_enabled(!self.isolated_preview && self.helper.client.is_none() && !self.helper.authorizing(), egui::Button::new("Authorize for this app session")).clicked() { self.helper.begin(ctx); }
                ui.weak("One system confirmation starts a temporary helper. It exits when you quit; no service is installed.");
                ui.label("Closing the window hides it in the menu bar. Use the menu's Quit action to exit.");
            });
        self.confirm_delete(ctx);
        self.show_auth_prompt(ctx);
        #[cfg(windows)]
        if self.session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if self.session.is_some()
            || self.helper.client.is_some()
            || self.helper.authorizing()
            || self.auth_prompt.is_some()
        {
            // Output wakes the UI separately; only the elapsed-time label needs a
            // periodic update while the VPN is quiet.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
}

impl App {
    fn request_quit(&mut self, ctx: &egui::Context) {
        self.startup.cancel();
        if self.dirty && !self.save_profiles() {
            return;
        }
        self.quitting = true;
        if self.session.as_ref().is_some_and(|s| !s.stopping) {
            self.disconnect();
        }
        if self.session.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.reply.zeroize();
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--privileged-helper") {
        if let Err(error) = helper::run(&args[1..]) {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args_os().any(|arg| arg == "--version" || arg == "-V") {
        println!(concat!("OpenConnect EZ ", env!("CARGO_PKG_VERSION")));
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--check-updates") {
        match updates::check() {
            Ok(Some(update)) => println!(
                "Stable release available: {} ({})",
                update.version, update.release_url
            ),
            Ok(None) => println!("No newer stable release is available"),
            Err(_) => {
                eprintln!("Could not check for updates");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--check-authorization") {
        if let Err(error) = helper::authorization_check() {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        println!("System-authorized temporary helper verified; no VPN was started");
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--check-helper") {
        if let Err(error) = helper::smoke_check() {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        println!("Platform helper self-check passed without elevation");
        return Ok(());
    }
    if std::env::args_os().any(|arg| arg == "--check-keychain") {
        match credentials::smoke_check() {
            Ok(()) => {
                println!("Keychain save/read/delete verified with a disposable fixture");
                return Ok(());
            }
            Err(error) => {
                eprintln!("{error:#}");
                std::process::exit(1);
            }
        }
    }
    // Headless packaging smoke check: exercise the same resource lookup as a
    // real VPN session, including after relocating the app bundle.
    if std::env::args_os().any(|arg| arg == "--check-engine") {
        match engine::Engine::locate() {
            Ok(engine) => {
                println!(
                    "Bundled OpenConnect {}: {}",
                    engine::version(),
                    engine.binary.display()
                );
                return Ok(());
            }
            Err(error) => {
                eprintln!("{error:#}");
                std::process::exit(1);
            }
        }
    }
    #[cfg(target_os = "linux")]
    gtk::init().map_err(|error| eframe::Error::AppCreation(Box::new(error)))?;
    eframe::run_native(
        "OpenConnect EZ",
        eframe::NativeOptions {
            #[cfg(target_os = "macos")]
            renderer: eframe::Renderer::Wgpu,
            #[cfg(target_os = "macos")]
            release_wgpu_on_hide: true,
            #[cfg(target_os = "macos")]
            wgpu_options: {
                let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew {
                    power_preference: wgpu::PowerPreference::LowPower,
                    ..Default::default()
                };
                let default_descriptor = setup.device_descriptor;
                setup.device_descriptor = std::sync::Arc::new(move |adapter| {
                    let mut descriptor = default_descriptor(adapter);
                    descriptor.memory_hints = wgpu::MemoryHints::MemoryUsage;
                    descriptor
                });
                eframe::egui_wgpu::WgpuConfiguration {
                    desired_maximum_frame_latency: Some(1),
                    wgpu_setup: setup.into(),
                    ..Default::default()
                }
            },
            viewport: egui::ViewportBuilder::default()
                .with_icon(
                    eframe::icon_data::from_png_bytes(include_bytes!("../assets/app-icon.png"))
                        .expect("the bundled mdi-vpn app icon must be valid"),
                )
                .with_inner_size([1000.0, 820.0])
                .with_min_inner_size([860.0, 720.0]),
            ..Default::default()
        },
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn a_failed_connection_with_no_session_can_be_retried() {
        let ctx = egui::Context::default();
        let mut app = App::from_config(&ctx, Config::default(), false, String::new(), None);
        app.state = ConnectionState::Failed;
        assert!(app.can_connect());
        app.load_failed = true;
        assert!(!app.can_connect());
    }

    #[test]
    fn connection_clock_keeps_hours_minutes_seconds_and_does_not_wrap_at_midnight() {
        for (seconds, expected) in [
            (0, "00:00:00"),
            (59, "00:00:59"),
            (60, "00:01:00"),
            (3600, "01:00:00"),
            (90061, "25:01:01"),
        ] {
            assert_eq!(format_duration(Duration::from_secs(seconds)), expected);
        }
    }

    #[test]
    fn compact_sidebar_reclaims_width_and_restores_the_resized_panel() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        configure_style(&ctx);
        let mut app = App::from_config(&ctx, Config::default(), false, String::new(), None);
        app.terminal.process("Проверка UTF-8\r\n".as_bytes());
        let output = app.terminal.contents().to_owned();
        for size in [egui::vec2(860.0, 720.0), egui::vec2(1200.0, 900.0)] {
            let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let input = || egui::RawInput {
                screen_rect: Some(viewport),
                ..Default::default()
            };
            let _ = ctx.run(input(), |ctx| {
                egui::SidePanel::left("profiles")
                    .exact_width(330.0)
                    .show(ctx, |_| {});
            });
            let mut expanded: Option<(f32, f32, f32)> = None;
            for compact in [false, true, false] {
                app.profiles_collapsed = compact;
                let _ = ctx.run(input(), |ctx| {
                    let sidebar = app.profiles(ctx);
                    let main = app.right_panel(ctx);
                    assert_eq!(sidebar.inner.0.is_none(), compact);
                    assert_eq!(
                        sidebar.inner.2.left_top() - sidebar.response.rect.left_top(),
                        egui::vec2(8.0, 18.0),
                        "The sidebar toggle must keep its top-left inset in both layouts"
                    );
                    assert_eq!(sidebar.inner.2.size(), egui::Vec2::splat(BUTTON_HEIGHT));
                    assert!(
                        viewport.contains_rect(sidebar.inner.1),
                        "Footer outside viewport: {:?}",
                        sidebar.inner.1
                    );
                    assert!(
                        (main.response.rect.left() - sidebar.response.rect.right()).abs() < 1.0
                    );
                    assert!((main.response.rect.right() - viewport.right()).abs() < 1.0);
                    if compact {
                        assert!((sidebar.response.rect.width() - 44.0).abs() < 1.0);
                        let (width, main_width, output_width) = expanded.unwrap();
                        let freed = width - sidebar.response.rect.width();
                        assert!((main.response.rect.width() - main_width - freed).abs() < 1.0);
                        assert!((main.inner.1.width() - output_width - freed).abs() < 1.0);
                    } else if let Some((width, _, _)) = expanded {
                        assert!(
                            (sidebar.response.rect.width() - width).abs() < 1.0,
                            "Expanding must restore the user's sidebar width"
                        );
                    } else {
                        expanded = Some((
                            sidebar.response.rect.width(),
                            main.response.rect.width(),
                            main.inner.1.width(),
                        ));
                    }
                });
            }
            assert_eq!(app.terminal.contents(), output);
        }
    }

    #[test]
    fn long_profile_lists_scroll_without_moving_sidebar_actions() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        configure_style(&ctx);
        let config = Config {
            profiles: (1..=80)
                .map(|number| profile::Profile {
                    name: format!("Connection {number:02}"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut app = App::from_config(&ctx, config, false, String::new(), None);
        for size in [egui::vec2(860.0, 520.0), egui::vec2(1000.0, 820.0)] {
            let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, size);
            let mut last = None;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    ..Default::default()
                },
                |ctx| {
                    last = Some(app.profiles(ctx));
                },
            );
            let panel = last.take().unwrap();
            let (list, footer, _) = panel.inner;
            let list = list.unwrap();
            assert!(
                viewport.contains_rect(footer),
                "Sidebar actions must remain visible: {footer:?}"
            );
            assert!(
                list.inner_rect.bottom() <= footer.top() - 9.0,
                "The list must end before the fixed actions"
            );
            assert!(
                list.content_size.y > list.inner_rect.height(),
                "The fixture must overflow the list viewport"
            );
            let hover = list.inner_rect.center();
            for frame in 0..8 {
                let events = if frame == 0 {
                    vec![
                        egui::Event::PointerMoved(hover),
                        egui::Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, -600.0),
                            modifiers: egui::Modifiers::NONE,
                        },
                    ]
                } else {
                    Vec::new()
                };
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(viewport),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        last = Some(app.profiles(ctx));
                    },
                );
            }
            let (scrolled, after_footer, _) = last.take().unwrap().inner;
            let scrolled = scrolled.unwrap();
            assert!(
                scrolled.state.offset.y > 0.0,
                "Mouse wheel must scroll a long profile list"
            );
            assert_eq!(
                footer, after_footer,
                "Scrolling must not move sidebar actions"
            );
            let count = app.config.profiles.len();
            let before_add = scrolled.state.offset.y;
            let position = footer.left_top() + egui::vec2(14.0, 14.0);
            let events = vec![
                egui::Event::PointerMoved(position),
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(viewport),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    last = Some(app.profiles(ctx));
                },
            );
            assert_eq!(
                app.config.profiles.len(),
                count + 1,
                "The pinned Add profile button must remain clickable"
            );
            assert_eq!(app.selected, count, "A new profile must become selected");
            for _ in 0..20 {
                let _ = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(viewport),
                        ..Default::default()
                    },
                    |ctx| {
                        last = Some(app.profiles(ctx));
                    },
                );
            }
            assert!(
                last.take().unwrap().inner.0.unwrap().state.offset.y > before_add,
                "The new profile must be scrolled into view"
            );
        }
    }

    #[test]
    fn theme_switch_preserves_widget_sizes() {
        let ctx = egui::Context::default();
        configure_style(&ctx);
        fonts::install(&ctx);
        let mut baseline = None;
        for theme in [Theme::Light, Theme::Dark, Theme::Light, Theme::System] {
            ctx.set_theme(theme.preference());
            let mut sizes = Vec::new();
            for _ in 0..3 {
                sizes.clear();
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        sizes.push(ui.button("Connect").rect.size());
                        sizes.push(ui.add(singleline(&mut "Username".to_owned())).rect.size());
                        sizes.push(
                            ui.checkbox(&mut false, "Save VPN password in system keyring")
                                .rect
                                .size(),
                        );
                    });
                });
            }
            assert_eq!(
                sizes[0].y, BUTTON_HEIGHT,
                "Buttons share the sidebar action height"
            );
            assert_eq!(
                sizes[1].y, BUTTON_HEIGHT,
                "Text inputs share the password field height"
            );
            if let Some(expected) = &baseline {
                assert_eq!(&sizes, expected, "Theme switch must preserve geometry");
            } else {
                baseline = Some(sizes);
            }
        }
    }

    #[test]
    fn long_content_and_open_sections_stay_inside_resized_windows() {
        for (width, height, sidebar, expanded) in [
            (860.0, 720.0, 206.0, false),
            (860.0, 720.0, 340.0, true),
            (1000.0, 820.0, 480.0, true),
            (1440.0, 900.0, 600.0, true),
        ] {
            let ctx = egui::Context::default();
            fonts::install(&ctx);
            configure_style(&ctx);
            ctx.all_styles_mut(|style| {
                style.animation_time = 0.0;
            });
            ctx.memory_mut(|m| m.set_everything_is_visible(expanded));
            let mut config = Config::default();
            let profile = &mut config.profiles[0];
            profile.name = "Очень длинное имя профиля ".repeat(30);
            profile.server = format!("https://vpn.example.com/{}", "group".repeat(200));
            profile.username = "username".repeat(200);
            profile.authgroup = "group".repeat(200);
            profile.certificate = format!("/certificates/{}", "client".repeat(200));
            profile.private_key = format!("/keys/{}", "private".repeat(200));
            profile.ca_file = format!("/certificates/{}", "authorities".repeat(200));
            profile.remember_password = true;
            profile.batch_mode.enabled = expanded;
            profile.dpd_interval = expanded.then_some(30);
            profile.reconnect_timeout = expanded.then_some(86400);
            profile.mtu = expanded.then_some(1400);
            profile.network.automatic_routes = false;
            profile.network.routes = "10.20.0.0/16 ".repeat(100);
            profile.network.automatic_dns = false;
            profile.network.dns_servers = "2001:db8::53 ".repeat(20);
            profile.network.search_domains = "long.department.example.com ".repeat(20);
            let mut app = App::from_config(
                &ctx,
                config,
                false,
                format!(
                    "Network error: {}\n{}",
                    "unbroken-error-text".repeat(200),
                    "details\n".repeat(20)
                ),
                None,
            );
            app.started = Some(Instant::now() - Duration::from_secs(90_061));
            app.reply = "long interactive reply ".repeat(200);
            app.terminal
                .process(format!("{}\r\n", "Ж".repeat(120)).repeat(50).as_bytes());
            // Keep the same egui state while widening and narrowing the window.
            for (width, height) in [(width + 300.0, height + 200.0), (width, height)] {
                let viewport =
                    egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
                let input = || egui::RawInput {
                    screen_rect: Some(viewport),
                    ..Default::default()
                };
                // Seed the same persisted width that dragging the divider writes.
                let _ = ctx.run(input(), |ctx| {
                    egui::SidePanel::left("profiles")
                        .exact_width(sidebar)
                        .show(ctx, |_| {});
                });
                for _ in 0..4 {
                    let _ = ctx.run(input(), |ctx| {
                        app.profiles(ctx);
                        let panel = app.right_panel(ctx);
                        assert!(
                            viewport.expand(1.0).contains_rect(panel.response.rect),
                            "{width}x{height}, sidebar {sidebar}: panel {:?}",
                            panel.response.rect
                        );
                        let (body, terminal, controls, status) = panel.inner;
                        assert!(
                            body.inner_rect.top() - status.bottom()
                                >= f32::from(SECTION_TOP_INSET) - 0.5,
                            "Status and Connection settings must have the section inset between them"
                        );
                        assert!(viewport.expand(1.0).contains_rect(terminal));
                        assert!(terminal.expand(1.0).contains_rect(controls), "Reply controls must remain inside the pinned output panel: {controls:?} vs {terminal:?}");
                        assert!((terminal.bottom() - panel.response.rect.bottom() + 8.0).abs() <= 2.0, "Output must remain anchored to the bottom");
                        assert!(body.inner_rect.bottom() <= terminal.top() - 11.0, "Settings must leave a gap above the pinned output");
                        assert!(body.inner.bottom() <= terminal.top() - 11.0, "Settings painting must stay clipped above the pinned output, including scroll clip margins");
                        assert!(viewport.expand(1.0).contains_rect(body.inner_rect));
                        assert!(
                            body.content_size.x <= body.inner_rect.width() + 1.0,
                            "{width}x{height}, sidebar {sidebar}: body {} wider than viewport {}",
                            body.content_size.x,
                            body.inner_rect.width()
                        );
                        if expanded {
                            assert!(
                                body.content_size.y > body.inner_rect.height(),
                                "Expanded content must remain reachable by scrolling"
                            );
                        }
                        let mut scroll = body.state;
                        scroll.offset.y = if expanded { 240.0 } else { 0.0 };
                        scroll.store(ctx, body.id);
                    });
                }
            }
        }
    }
}
