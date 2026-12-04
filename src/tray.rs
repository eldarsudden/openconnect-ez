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
}

impl Tray {
    pub fn new(ctx: &egui::Context) -> Result<Self> {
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
            .with_icon(icon_for(ConnectionState::Disconnected)?)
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
        })
    }

    pub fn update(
        &mut self,
        state: ConnectionState,
        process_running: bool,
        can_connect: bool,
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
        if self.state != state {
            self.icon.set_icon_with_as_template(
                Some(icon_for(state)?),
                state == ConnectionState::Disconnected,
            )?;
            self.state = state;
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

fn icon_for(state: ConnectionState) -> Result<Icon> {
    let bytes: &[u8] = match state {
        ConnectionState::Disconnected => include_bytes!("../assets/tray-idle.png"),
        ConnectionState::Connected => include_bytes!("../assets/tray-connected.png"),
        ConnectionState::Failed => include_bytes!("../assets/tray-error.png"),
        _ => include_bytes!("../assets/tray-working.png"),
    };
    let image = eframe::icon_data::from_png_bytes(bytes)?;
    Ok(Icon::from_rgba(image.rgba, image.width, image.height)?)
}

#[cfg(test)]
mod tests {
    use super::{Action, connection_item};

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
