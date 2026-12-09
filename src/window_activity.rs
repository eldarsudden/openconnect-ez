/// Keep network/IPC polling independent from building the visible interface.
pub fn should_draw(frame: &eframe::Frame, minimized: bool, prompt_pending: bool) -> bool {
    needs_ui(native_visible(frame), minimized, prompt_pending)
}

fn needs_ui(visible: Option<bool>, minimized: bool, prompt_pending: bool) -> bool {
    prompt_pending || visible.unwrap_or(!minimized)
}

#[cfg(target_os = "macos")]
fn native_visible(frame: &eframe::Frame) -> Option<bool> {
    use objc2_app_kit::NSView;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = frame.window_handle().ok()?;
    let RawWindowHandle::AppKit(raw) = handle.as_raw() else {
        return None;
    };
    // SAFETY: eframe lends the root window's NSView for the lifetime of the
    // borrowed handle. App::update runs on AppKit's main thread.
    let view = unsafe { raw.ns_view.cast::<NSView>().as_ref() };
    let window = view.window()?;
    Some(window.isVisible() && !window.isMiniaturized())
}

#[cfg(not(target_os = "macos"))]
fn native_visible(_: &eframe::Frame) -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_ui_sleeps_until_an_authentication_prompt() {
        assert!(!needs_ui(Some(false), false, false));
        assert!(!needs_ui(None, true, false));
        assert!(needs_ui(Some(true), false, false));
        assert!(needs_ui(None, false, false));
        for visible in [None, Some(false), Some(true)] {
            assert!(needs_ui(visible, true, true));
        }
    }
}
