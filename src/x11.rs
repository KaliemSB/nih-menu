//! The bits of X11 GPUI does not do for an override-redirect window.

use std::sync::Mutex;
use std::time::Duration;

use gpui_kit::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{ConnectionExt, GrabMode, GrabStatus, InputFocus};

/// The X11 id of a GPUI window.
pub fn window_id(window: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        RawWindowHandle::Xlib(handle) => Some(handle.window as u32),
        _ => None,
    }
}

/// The focus of the open menu.
struct Focus {
    /// Counts menus, so a helper still waiting for an old menu gives up.
    generation: u64,
    /// The menu has the keyboard: from then on, a second request closes it.
    taken: bool,
    /// The window that had the focus before the menu, to give it back.
    previous: Option<u32>,
}

static FOCUS: Mutex<Focus> = Mutex::new(Focus { generation: 0, taken: false, previous: None });

/// Give the keyboard to `window`. The window manager never focuses an override-redirect
/// window, so the menu takes the focus itself; but when it opens from a key binding, the
/// window manager holds the keyboard until the keys are released, and a focus taken
/// before then is lost again when they are. So wait for that: a keyboard grab succeeds
/// only once nobody else holds one. The grab is let go at once; it cannot be kept, since
/// a grab sends the keys to the connection that made it, and that is not GPUI's.
pub fn take_keyboard(window: u32) {
    let generation = {
        let mut focus = FOCUS.lock().unwrap();
        focus.generation += 1;
        focus.taken = false;
        focus.generation
    };
    std::thread::spawn(move || {
        let Ok((connection, _)) = x11rb::connect(None) else {
            return;
        };
        let previous = connection
            .get_input_focus()
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| reply.focus)
            // 0 is no window and 1 the pointer's root: nothing to give back.
            .filter(|&focus| focus > 1 && focus != window);
        // Up to two seconds: longer than anyone holds a key binding down.
        for _ in 0..400 {
            if FOCUS.lock().unwrap().generation != generation {
                return;
            }
            let free = connection
                .grab_keyboard(false, window, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .is_some_and(|reply| reply.status == GrabStatus::SUCCESS);
            if free {
                connection.ungrab_keyboard(x11rb::CURRENT_TIME).ok();
                let focused = connection
                    .set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME)
                    .ok()
                    .and_then(|cookie| cookie.check().ok())
                    .is_some();
                connection.flush().ok();
                if focused {
                    let mut focus = FOCUS.lock().unwrap();
                    if focus.generation == generation {
                        focus.taken = true;
                        focus.previous = previous;
                    }
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        eprintln!("nih-menud: could not take the keyboard");
    });
}

/// Whether the open menu has the keyboard yet. Until it has, the key binding that opened
/// it may still be held down, and key repeat may run it again: that must not close it.
pub fn has_keyboard() -> bool {
    FOCUS.lock().unwrap().taken
}

/// Once the menu is gone, give the focus back to the window that had it. Without this X
/// would leave it on the root window.
pub fn release_keyboard() {
    let previous = {
        let mut focus = FOCUS.lock().unwrap();
        focus.generation += 1;
        focus.taken = false;
        focus.previous.take()
    };
    let Some(previous) = previous else {
        return;
    };
    if let Ok((connection, _)) = x11rb::connect(None) {
        // The window may be gone by now; then there is nothing to do.
        if let Ok(cookie) = connection.set_input_focus(InputFocus::PARENT, previous, x11rb::CURRENT_TIME) {
            cookie.check().ok();
        }
    }
}
