//! The bits of X11 GPUI does not do for an override-redirect window.

use std::sync::Mutex;
use std::time::Duration;

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, InputFocus};

/// The X11 id of a GPUI window.
pub fn window_id(window: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        RawWindowHandle::Xlib(handle) => Some(handle.window as u32),
        _ => None,
    }
}

/// The window that had the keyboard before the menu took it.
static PREVIOUS_FOCUS: Mutex<Option<u32>> = Mutex::new(None);

/// Give the keyboard to `window`: the window manager does not manage override-redirect
/// windows, so it never focuses them. Retries for a moment, because a window can only take
/// focus once the X server shows it. Remembers who had it, for [`restore_input_focus`].
pub fn take_input_focus(window: u32) {
    std::thread::spawn(move || {
        let Ok((connection, _)) = x11rb::connect(None) else {
            return;
        };
        let previous = connection.get_input_focus().ok().and_then(|cookie| cookie.reply().ok()).map(|reply| reply.focus);
        // 0 is no window and 1 the pointer's root: nothing to give back.
        *PREVIOUS_FOCUS.lock().unwrap() = previous.filter(|&focus| focus > 1 && focus != window);
        for _ in 0..60 {
            let focused = connection
                .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)
                .ok()
                .and_then(|cookie| cookie.check().ok())
                .is_some();
            if focused {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        connection.flush().ok();
    });
}

/// Once the menu is gone, give the keyboard back to the window that had it. Without this
/// X would leave it on the root window, and the window manager might not take it back.
pub fn restore_input_focus() {
    let Some(previous) = PREVIOUS_FOCUS.lock().unwrap().take() else {
        return;
    };
    std::thread::spawn(move || {
        if let Ok((connection, _)) = x11rb::connect(None) {
            // The window may be gone by now; then there is nothing to do.
            if let Ok(cookie) = connection.set_input_focus(InputFocus::PARENT, previous, x11rb::CURRENT_TIME) {
                cookie.check().ok();
            }
        }
    });
}
