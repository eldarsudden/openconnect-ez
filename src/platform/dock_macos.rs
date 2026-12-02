use anyhow::{Context, Result, ensure};
use eframe::egui;
use objc2::{
    Encode, MainThreadMarker,
    runtime::{AnyObject, Bool, Imp, Sel},
    sel,
};
use objc2_app_kit::NSApplication;
use std::{
    ffi::CString,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

static CONTEXT: OnceLock<egui::Context> = OnceLock::new();
static REOPEN: AtomicBool = AtomicBool::new(false);

unsafe extern "C-unwind" fn reopen(
    _delegate: *mut AnyObject,
    _selector: Sel,
    _application: *mut AnyObject,
    _has_visible_windows: Bool,
) -> Bool {
    REOPEN.store(true, Ordering::Release);
    if let Some(ctx) = CONTEXT.get() {
        // Wake a hidden root viewport; update consumes REOPEN after any
        // automatic minimize, so a user's Dock click takes precedence.
        show(ctx);
        ctx.request_repaint();
    }
    Bool::YES
}

pub fn show(ctx: &egui::Context) {
    for command in [
        egui::ViewportCommand::Visible(true),
        egui::ViewportCommand::Minimized(false),
        egui::ViewportCommand::Focus,
    ] {
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, command);
    }
}

pub fn take_reopen() -> bool {
    REOPEN.swap(false, Ordering::AcqRel)
}

pub fn install(ctx: &egui::Context) -> Result<()> {
    let main_thread = MainThreadMarker::new().context("Dock handler requires the main thread")?;
    let app = NSApplication::sharedApplication(main_thread);
    let delegate = app
        .delegate()
        .context("Application delegate is unavailable")?;
    let object: &AnyObject = (*delegate).as_ref();
    register_handler(object.class(), ctx)
}

fn register_handler(class: &objc2::runtime::AnyClass, ctx: &egui::Context) -> Result<()> {
    let selector = sel!(applicationShouldHandleReopen:hasVisibleWindows:);
    // Keep winit's existing delegate and all of its lifecycle callbacks intact.
    ensure!(
        class.instance_method(selector).is_none(),
        "Application already has a Dock reopen handler"
    );
    let _ = CONTEXT.set(ctx.clone());
    let encoding = CString::new(format!("{}@:@{}", Bool::ENCODING, Bool::ENCODING))?;
    // SAFETY: this is the NSApplicationDelegate selector's exact ABI. The
    // runtime copies the method encoding and retains the static function.
    let added = unsafe {
        let implementation = std::mem::transmute::<
            unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, Bool) -> Bool,
            Imp,
        >(reopen);
        objc2::ffi::class_addMethod(
            (class as *const objc2::runtime::AnyClass).cast_mut(),
            selector,
            implementation,
            encoding.as_ptr(),
        )
    };
    ensure!(added.as_bool(), "Cannot register the Dock reopen handler");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2::{
        ClassType,
        rc::Retained,
        runtime::{ClassBuilder, NSObject},
    };

    #[test]
    fn objc_dock_reopen_dispatch_restores_root_once() {
        let ctx = egui::Context::default();
        let class = ClassBuilder::new(c"OpenConnectEZDockTestDelegate", NSObject::class())
            .unwrap()
            .register();
        register_handler(class, &ctx).unwrap();
        // Never replace another component's existing lifecycle callback.
        assert!(register_handler(class, &ctx).is_err());
        // SAFETY: this is a plain NSObject subclass with the registered delegate
        // method. The sender is unused, and this test creates no windows or VPN.
        let handled: bool = unsafe {
            let instance: Retained<NSObject> = objc2::msg_send![class, new];
            objc2::msg_send![&*instance, applicationShouldHandleReopen: None::<&AnyObject>, hasVisibleWindows: false]
        };
        assert!(handled);
        assert!(take_reopen());
        assert!(!take_reopen());
        let output = ctx.run(egui::RawInput::default(), |_| {});
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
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
    }
}
