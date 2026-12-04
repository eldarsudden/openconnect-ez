use crate::{config::TrayColorMode, connection::ConnectionState};
use anyhow::Result;
use eframe::egui;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::Duration,
};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Show,
    Connect,
    Disconnect,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
    connection: MenuItem,
    pub actions: Receiver<Action>,
    state: ConnectionState,
    status_text: String,
    process_running: Arc<AtomicBool>,
    connection_enabled: bool,
    color_mode: TrayColorMode,
}

impl Tray {
    pub fn new(ctx: &egui::Context, color_mode: TrayColorMode) -> Result<Self> {
        #[cfg(target_os = "linux")]
        {
            use gtk::glib::variant::ToVariant;
            let bus =
                gtk::gio::bus_get_sync(gtk::gio::BusType::Session, None::<&gtk::gio::Cancellable>)?;
            let owner = bus.call_sync(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus",
                "NameHasOwner",
                Some(&("org.kde.StatusNotifierWatcher",).to_variant()),
                None,
                gtk::gio::DBusCallFlags::NONE,
                1000,
                None::<&gtk::gio::Cancellable>,
            )?;
            anyhow::ensure!(
                owner.get::<(bool,)>() == Some((true,)),
                "System tray unavailable: enable AppIndicator support in your desktop shell"
            );
        }
        let menu = Menu::new();
        let status = MenuItem::new("Disconnected", false, None);
        let show = MenuItem::new("Show OpenConnect EZ", true, None);
        let connection = MenuItem::new("Connect", false, None);
        let quit = MenuItem::new("Quit OpenConnect EZ", true, None);
        menu.append_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &show,
            &connection,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("OpenConnect EZ — Disconnected")
            .with_menu(Box::new(menu))
            .with_icon(icon_for(ConnectionState::Disconnected, color_mode)?)
            .with_icon_as_template(uses_template(ConnectionState::Disconnected, color_mode))
            .build()?;
        let (sender, actions) = mpsc::channel();
        let (show_id, connection_id, quit_id) = (
            show.id().clone(),
            connection.id().clone(),
            quit.id().clone(),
        );
        let ctx = ctx.clone();
        let process_running = Arc::new(AtomicBool::new(false));
        let running_at_click = Arc::clone(&process_running);
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            let action = if event.id == show_id {
                Some(Action::Show)
            } else if event.id == connection_id {
                Some(connection_item(running_at_click.load(Ordering::Relaxed), false).0)
            } else if event.id == quit_id {
                Some(Action::Quit)
            } else {
                None
            };
            if let Some(action) = action {
                let _ = sender.send(action);
                // Wake the native event loop even when the window is hidden.
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }));
        Ok(Self {
            icon,
            status,
            connection,
            actions,
            state: ConnectionState::Disconnected,
            status_text: "Disconnected".into(),
            process_running,
            connection_enabled: false,
            color_mode,
        })
    }

    pub fn update(
        &mut self,
        state: ConnectionState,
        process_running: bool,
        can_connect: bool,
        color_mode: TrayColorMode,
        elapsed: Option<Duration>,
    ) -> Result<()> {
        let (_, title, enabled) = connection_item(process_running, can_connect);
        if self
            .process_running
            .swap(process_running, Ordering::Relaxed)
            != process_running
        {
            self.connection.set_text(title);
        }
        if self.connection_enabled != enabled {
            self.connection.set_enabled(enabled);
            self.connection_enabled = enabled;
        }
        if self.state != state || self.color_mode != color_mode {
            let icon = Some(icon_for(state, color_mode)?);
            #[cfg(target_os = "macos")]
            self.icon
                .set_icon_with_as_template(icon, uses_template(state, color_mode))?;
            #[cfg(not(target_os = "macos"))]
            self.icon.set_icon(icon)?;
            self.state = state;
            self.color_mode = color_mode;
        }
        let text = if state == ConnectionState::Connected {
            format!(
                "Connected · {}",
                crate::format_duration(elapsed.unwrap_or_default())
            )
        } else {
            state.label().into()
        };
        if self.status_text != text {
            self.icon
                .set_tooltip(Some(format!("OpenConnect EZ — {text}")))?;
            self.status.set_text(&text);
            self.status_text = text;
        }
        Ok(())
    }
}

fn connection_item(process_running: bool, can_connect: bool) -> (Action, &'static str, bool) {
    if process_running {
        (Action::Disconnect, "Disconnect", true)
    } else {
        (Action::Connect, "Connect", can_connect)
    }
}

fn uses_template(state: ConnectionState, mode: TrayColorMode) -> bool {
    mode == TrayColorMode::None
        || (mode == TrayColorMode::Icon && state == ConnectionState::Disconnected)
}

fn icon_for(state: ConnectionState, color_mode: TrayColorMode) -> Result<Icon> {
    let image = icon_image(state, color_mode)?;
    Ok(Icon::from_rgba(image.rgba, image.width, image.height)?)
}

fn icon_image(state: ConnectionState, color_mode: TrayColorMode) -> Result<egui::IconData> {
    let bytes: &[u8] = match state {
        ConnectionState::Disconnected => include_bytes!("../assets/tray-idle.png"),
        ConnectionState::Connected => include_bytes!("../assets/tray-connected.png"),
        ConnectionState::Failed => include_bytes!("../assets/tray-error.png"),
        _ => include_bytes!("../assets/tray-working.png"),
    };
    let mut image = eframe::icon_data::from_png_bytes(bytes)?;
    match color_mode {
        TrayColorMode::None => {
            let gray = if cfg!(target_os = "macos") { 0 } else { 128 };
            for pixel in image.rgba.as_chunks_mut::<4>().0 {
                pixel[..3].fill(gray);
            }
            Ok(image)
        }
        TrayColorMode::Icon => Ok(image),
        TrayColorMode::Background => {
            let background = match state {
                ConnectionState::Disconnected => [88, 92, 102],
                ConnectionState::Connected => [22, 126, 67],
                ConnectionState::Failed => [192, 49, 53],
                _ => [192, 90, 12],
            };
            Ok(round_badge(&image, background))
        }
    }
}

fn round_badge(symbol: &egui::IconData, background: [u8; 3]) -> egui::IconData {
    const WIDTH: u32 = 68;
    const HEIGHT: u32 = 44;
    const INSET: f32 = 2.0;
    const SYMBOL_SIZE: u32 = 32;

    let radius = HEIGHT as f32 / 2.0 - INSET;
    let half_straight = WIDTH as f32 / 2.0 - INSET - radius;
    let symbol_x = (WIDTH - SYMBOL_SIZE) / 2;
    let symbol_y = (HEIGHT - SYMBOL_SIZE) / 2;
    let mut rgba = Vec::with_capacity((WIDTH * HEIGHT * 4) as usize);

    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let dx = ((x as f32 + 0.5 - WIDTH as f32 / 2.0).abs() - half_straight).max(0.0);
            let dy = y as f32 + 0.5 - HEIGHT as f32 / 2.0;
            let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
            let white = if (symbol_x..symbol_x + SYMBOL_SIZE).contains(&x)
                && (symbol_y..symbol_y + SYMBOL_SIZE).contains(&y)
            {
                let source_x = (x - symbol_x) as f32 + 0.5;
                let source_y = (y - symbol_y) as f32 + 0.5;
                sample_alpha(
                    symbol,
                    source_x * symbol.width as f32 / SYMBOL_SIZE as f32 - 0.5,
                    source_y * symbol.height as f32 / SYMBOL_SIZE as f32 - 0.5,
                ) / 255.0
            } else {
                0.0
            };
            rgba.extend(
                background
                    .map(|channel| egui::lerp(f32::from(channel)..=255.0, white).round() as u8),
            );
            rgba.push((coverage * 255.0).round() as u8);
        }
    }
    egui::IconData {
        rgba,
        width: WIDTH,
        height: HEIGHT,
    }
}

fn sample_alpha(symbol: &egui::IconData, x: f32, y: f32) -> f32 {
    let x = x.clamp(0.0, (symbol.width - 1) as f32);
    let y = y.clamp(0.0, (symbol.height - 1) as f32);
    let left = x as u32;
    let top = y as u32;
    let right = (left + 1).min(symbol.width - 1);
    let bottom = (top + 1).min(symbol.height - 1);
    let alpha = |x, y| f32::from(symbol.rgba[((y * symbol.width + x) * 4 + 3) as usize]);
    let upper = egui::lerp(alpha(left, top)..=alpha(right, top), x.fract());
    let lower = egui::lerp(alpha(left, bottom)..=alpha(right, bottom), x.fract());
    egui::lerp(upper..=lower, y.fract())
}

#[cfg(test)]
mod tests {
    use super::{
        Action, ConnectionState, TrayColorMode, connection_item, icon_image, uses_template,
    };

    #[test]
    fn monochrome_tray_icons_keep_the_state_symbol_and_transparency() {
        for state in [
            ConnectionState::Disconnected,
            ConnectionState::Connecting,
            ConnectionState::Connected,
            ConnectionState::Failed,
        ] {
            let mono = icon_image(state, TrayColorMode::None).unwrap();
            let color = icon_image(state, TrayColorMode::Icon).unwrap();
            assert_eq!((mono.width, mono.height), (color.width, color.height));
            for (mono, color) in mono
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(color.rgba.as_chunks::<4>().0)
            {
                assert_eq!(mono[0], mono[1]);
                assert_eq!(mono[1], mono[2]);
                assert_eq!(mono[3], color[3]);
            }
        }
        let color = icon_image(ConnectionState::Connected, TrayColorMode::Icon).unwrap();
        assert!(
            color
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[3] != 0 && p[1] > p[0])
        );
    }

    #[test]
    fn background_mode_draws_a_colored_capsule_and_white_symbol() {
        for (state, color) in [
            (ConnectionState::Disconnected, [88, 92, 102]),
            (ConnectionState::Connecting, [192, 90, 12]),
            (ConnectionState::Connected, [22, 126, 67]),
            (ConnectionState::Failed, [192, 49, 53]),
        ] {
            let image = icon_image(state, TrayColorMode::Background).unwrap();
            let (width, height) = (image.width as usize, image.height as usize);
            let pixels = image.rgba.as_chunks::<4>().0;
            assert_eq!(pixels.len(), width * height);
            assert!(width > height);
            assert_eq!(pixels[0][3], 0);
            assert_eq!(pixels[width / 2][3], 0);
            assert_eq!(
                pixels[height / 2 * width + 5],
                [color[0], color[1], color[2], 255]
            );
            assert!(pixels.contains(&[255, 255, 255, 255]));
            assert!(!uses_template(state, TrayColorMode::Background));
        }
        assert!(uses_template(
            ConnectionState::Connected,
            TrayColorMode::None
        ));
        assert!(uses_template(
            ConnectionState::Disconnected,
            TrayColorMode::Icon
        ));
        assert!(!uses_template(
            ConnectionState::Connected,
            TrayColorMode::Icon
        ));
    }

    #[test]
    fn tray_connection_action_switches_with_the_session() {
        assert_eq!(
            connection_item(true, false),
            (Action::Disconnect, "Disconnect", true)
        );
        assert_eq!(
            connection_item(false, true),
            (Action::Connect, "Connect", true)
        );
        assert_eq!(
            connection_item(false, false),
            (Action::Connect, "Connect", false)
        );
    }
}
