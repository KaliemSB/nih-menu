//! Open windows, from the window manager's EWMH properties, and focusing one.

use std::error::Error;
use std::sync::Arc;

use gpui_icons::LucideIcon;
use gpui_kit::RenderImage;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

use crate::entry::{Action, Entry, Icon};
use crate::icon;
use crate::sources::apps;

struct Atoms {
    client_list_stacking: Atom,
    active_window: Atom,
    name: Atom,
    utf8: Atom,
    desktop: Atom,
    desktop_names: Atom,
    icon: Atom,
    window_type: Atom,
    dock: Atom,
    desktop_type: Atom,
}

impl Atoms {
    fn new(connection: &RustConnection) -> Result<Self, Box<dyn Error>> {
        let atom = |name: &str| -> Result<Atom, Box<dyn Error>> {
            Ok(connection.intern_atom(false, name.as_bytes())?.reply()?.atom)
        };
        Ok(Self {
            client_list_stacking: atom("_NET_CLIENT_LIST_STACKING")?,
            active_window: atom("_NET_ACTIVE_WINDOW")?,
            name: atom("_NET_WM_NAME")?,
            utf8: atom("UTF8_STRING")?,
            desktop: atom("_NET_WM_DESKTOP")?,
            desktop_names: atom("_NET_DESKTOP_NAMES")?,
            icon: atom("_NET_WM_ICON")?,
            window_type: atom("_NET_WM_WINDOW_TYPE")?,
            dock: atom("_NET_WM_WINDOW_TYPE_DOCK")?,
            desktop_type: atom("_NET_WM_WINDOW_TYPE_DESKTOP")?,
        })
    }
}

/// The open windows, most recently used first, except the focused one, which comes last:
/// the first row is then the window to switch to.
pub fn load(applications: &[Entry]) -> Result<Vec<Entry>, String> {
    list(applications).map_err(|error| format!("cannot list windows: {error}"))
}

fn list(applications: &[Entry]) -> Result<Vec<Entry>, Box<dyn Error>> {
    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let atoms = Atoms::new(&connection)?;

    let cardinals = |window: Window, property: Atom, kind: AtomEnum, length: u32| -> Vec<u32> {
        connection
            .get_property(false, window, property, kind, 0, length)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .and_then(|reply| reply.value32().map(Iterator::collect))
            .unwrap_or_default()
    };
    let text = |window: Window, property: Atom, kind: Atom| -> Option<Vec<u8>> {
        let reply = connection.get_property(false, window, property, kind, 0, 4096).ok()?.reply().ok()?;
        (!reply.value.is_empty()).then_some(reply.value)
    };

    let stacking = cardinals(root, atoms.client_list_stacking, AtomEnum::WINDOW, 4096);
    let active = cardinals(root, atoms.active_window, AtomEnum::WINDOW, 1).first().copied();
    let workspaces: Vec<String> = text(root, atoms.desktop_names, atoms.utf8)
        .map(|names| names.split(|&byte| byte == 0).map(|name| String::from_utf8_lossy(name).into_owned()).collect())
        .unwrap_or_default();

    let mut entries = Vec::new();
    let mut focused = None;
    // Bottom to top: the most recently used is last.
    for &window in stacking.iter().rev() {
        let types = cardinals(window, atoms.window_type, AtomEnum::ATOM, 16);
        if types.contains(&atoms.dock) || types.contains(&atoms.desktop_type) {
            continue;
        }
        let title = text(window, atoms.name, atoms.utf8)
            .or_else(|| text(window, AtomEnum::WM_NAME.into(), AtomEnum::STRING.into()))
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .unwrap_or_default();
        let class_bytes = text(window, AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into()).unwrap_or_default();
        let mut parts = class_bytes.split(|&byte| byte == 0).map(|part| String::from_utf8_lossy(part).into_owned());
        let instance = parts.next().unwrap_or_default();
        let class = parts.next().unwrap_or_default();
        let workspace = cardinals(window, atoms.desktop, AtomEnum::CARDINAL, 1)
            .first()
            .and_then(|&index| workspaces.get(index as usize).cloned());

        let application = apps::for_window_class(applications, &class, &instance);
        let icon = application
            .and_then(|application| application.icon.clone())
            .or_else(|| own_icon(&cardinals(window, atoms.icon, AtomEnum::CARDINAL, 1 << 20)).map(Icon::Image))
            .or(Some(Icon::Builtin(LucideIcon::AppWindow)));
        let label = if title.is_empty() { class.clone() } else { title };
        let application_name = application.map(|application| application.label.to_string()).unwrap_or_default();
        let entry = Entry {
            label: label.into(),
            detail: workspace.map(Into::into),
            keywords: format!("{class} {instance} {application_name}"),
            icon,
            action: Action::Focus(window),
        };
        if Some(window) == active {
            focused = Some(entry);
        } else {
            entries.push(entry);
        }
    }
    entries.extend(focused);
    Ok(entries)
}

/// The window's `_NET_WM_ICON`, resized to the drawn size.
fn own_icon(data: &[u32]) -> Option<Arc<RenderImage>> {
    let (width, height, pixels) = pick_icon(data, icon::pixels() * 2)?;
    // ARGB as a little-endian u32 is B, G, R, A in memory; the image wants R, G, B, A.
    let rgba: Vec<u8> = pixels
        .iter()
        .flat_map(|pixel| {
            let [b, g, r, a] = pixel.to_le_bytes();
            [r, g, b, a]
        })
        .collect();
    Some(icon::from_rgba(image::RgbaImage::from_raw(width, height, rgba)?))
}

/// Of the sizes in `_NET_WM_ICON`, one after another as width, height, then ARGB pixels:
/// the smallest at least `wanted` wide, or the largest there is.
fn pick_icon(data: &[u32], wanted: u32) -> Option<(u32, u32, &[u32])> {
    let mut best: Option<(u32, u32, &[u32])> = None;
    let mut rest = data;
    while let [width, height, pixels @ ..] = rest {
        let count = (*width as usize).checked_mul(*height as usize)?;
        if *width == 0 || pixels.len() < count {
            break;
        }
        let candidate = (*width, *height, &pixels[..count]);
        best = match best {
            None => Some(candidate),
            Some(current) => {
                let better = if current.0 >= wanted { *width >= wanted && *width < current.0 } else { *width > current.0 };
                Some(if better { candidate } else { current })
            }
        };
        rest = &pixels[count..];
    }
    best
}

/// Ask the window manager to focus `window`, switching to its workspace.
pub fn focus(window: Window) -> Result<(), String> {
    let send = || -> Result<(), Box<dyn Error>> {
        let (connection, screen) = x11rb::connect(None)?;
        let root = connection.setup().roots[screen].root;
        let active = connection.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
        // Source 2: a pager or similar acting for the user, which window managers obey.
        let message = ClientMessageEvent::new(32, window, active, [2, x11rb::CURRENT_TIME, 0, 0, 0]);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        connection.send_event(false, root, mask, message)?.check()?;
        Ok(())
    };
    send().map_err(|error| format!("cannot focus the window: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_closest_above_the_wanted_size_is_picked_and_resized() {
        let mut data = vec![16, 16];
        data.extend(std::iter::repeat_n(0xff00_00ff, 256));
        data.extend([48, 48]);
        data.extend(std::iter::repeat_n(0xffff_0000, 48 * 48));
        data.extend([128, 128]);
        data.extend(std::iter::repeat_n(0, 128 * 128));
        assert_eq!(pick_icon(&data, 40).unwrap().0, 48);
        assert_eq!(pick_icon(&data, 200).unwrap().0, 128);

        // Drawn at the icon size, opaque red (ARGB 0xffff0000) in GPUI's BGRA.
        let icon = own_icon(&data).unwrap();
        assert_eq!(icon.size(0).width.0 as u32, icon::pixels());
        assert_eq!(&icon.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn broken_icon_data_is_ignored() {
        assert!(own_icon(&[]).is_none());
        assert!(own_icon(&[64, 64, 1, 2, 3]).is_none());
    }
}
