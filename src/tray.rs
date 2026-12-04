use crate::connection::ConnectionState;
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
    color_tray_icon: bool,
}

impl Tray {
    pub fn new(ctx: &egui::Context, color_tray_icon: bool) -> Result<Self> {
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
            .with_icon(icon_for(ConnectionState::Disconnected, color_tray_icon)?)
            .with_icon_as_template(true)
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
            color_tray_icon,
        })
    }

    pub fn update(
        &mut self,
        state: ConnectionState,
        process_running: bool,
        can_connect: bool,
        color_tray_icon: bool,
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
        if self.state != state || self.color_tray_icon != color_tray_icon {
            let icon = Some(icon_for(state, color_tray_icon)?);
            #[cfg(target_os = "macos")]
            self.icon.set_icon_with_as_template(
                icon,
                !color_tray_icon || state == ConnectionState::Disconnected,
            )?;
            #[cfg(not(target_os = "macos"))]
            self.icon.set_icon(icon)?;
            self.state = state;
            self.color_tray_icon = color_tray_icon;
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

fn icon_for(state: ConnectionState, color_tray_icon: bool) -> Result<Icon> {
    let image = icon_image(state, color_tray_icon)?;
    Ok(Icon::from_rgba(image.rgba, image.width, image.height)?)
}

fn icon_image(state: ConnectionState, color_tray_icon: bool) -> Result<egui::IconData> {
    let bytes: &[u8] = match state {
        ConnectionState::Disconnected => include_bytes!("../assets/tray-idle.png"),
        ConnectionState::Connected => include_bytes!("../assets/tray-connected.png"),
        ConnectionState::Failed => include_bytes!("../assets/tray-error.png"),
        _ => include_bytes!("../assets/tray-working.png"),
    };
    let mut image = eframe::icon_data::from_png_bytes(bytes)?;
    if !color_tray_icon {
        let gray = if cfg!(target_os = "macos") { 0 } else { 128 };
        for pixel in image.rgba.as_chunks_mut::<4>().0 {
            pixel[..3].fill(gray);
        }
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::{Action, ConnectionState, connection_item, icon_image};

    #[test]
    fn monochrome_tray_icons_keep_the_state_symbol_and_transparency() {
        for state in [
            ConnectionState::Disconnected,
            ConnectionState::Connecting,
            ConnectionState::Connected,
            ConnectionState::Failed,
        ] {
            let mono = icon_image(state, false).unwrap();
            let color = icon_image(state, true).unwrap();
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
        let color = icon_image(ConnectionState::Connected, true).unwrap();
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
