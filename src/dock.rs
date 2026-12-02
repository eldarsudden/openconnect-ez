#[cfg(target_os = "macos")]
#[path = "platform/dock_macos.rs"]
mod platform;
#[cfg(target_os = "macos")]
pub use platform::*;

#[cfg(not(target_os = "macos"))]
pub fn install(_: &eframe::egui::Context) -> anyhow::Result<()> {
    Ok(())
}
#[cfg(not(target_os = "macos"))]
pub fn take_reopen() -> bool {
    false
}
#[cfg(not(target_os = "macos"))]
pub fn show(ctx: &eframe::egui::Context) {
    for command in [
        eframe::egui::ViewportCommand::Visible(true),
        eframe::egui::ViewportCommand::Minimized(false),
        eframe::egui::ViewportCommand::Focus,
    ] {
        ctx.send_viewport_cmd(command);
    }
}
