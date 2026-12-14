//! Desktop applications, from the `.desktop` files of every XDG data directory.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use freedesktop_desktop_entry::{DesktopEntry, Iter, default_paths, get_languages_from_env};

use crate::entry::{Action, Entry, Icon};
use crate::icon;

/// Pixel size asked of the icon theme: twice the drawn size or more, so shrinking it has
/// detail to work with.
fn icon_size() -> u16 {
    (icon::pixels() * 2).max(48).min(512) as u16
}

/// Every application a launcher should offer, sorted by name.
pub fn load(icon_theme: Option<&str>) -> Vec<Entry> {
    let locales = get_languages_from_env();
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|name| !name.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let themes = themes(icon_theme);

    let mut seen = HashSet::new();
    let mut entries = Vec::new();
    // Directories come most important first, so a user's file hides the system's.
    for path in Iter::new(default_paths()) {
        let Ok(desktop) = DesktopEntry::from_path(&path, Some(&locales)) else {
            continue;
        };
        if !seen.insert(desktop.id().to_string()) || !shown(&desktop, &desktops) {
            continue;
        }
        if let Some(entry) = entry(&desktop, &locales, &themes) {
            entries.push(entry);
        }
    }
    entries.sort_by_cached_key(|entry| entry.label.to_lowercase());
    entries
}

/// Whether a launcher should list it, on this desktop.
fn shown(desktop: &DesktopEntry, desktops: &[String]) -> bool {
    let listed = |names: Option<Vec<&str>>| {
        names.map(|names| names.iter().any(|name| desktops.contains(&name.to_ascii_lowercase())))
    };
    desktop.type_() == Some("Application")
        && !desktop.no_display()
        && !desktop.hidden()
        && desktop.exec().is_some()
        && listed(desktop.only_show_in()).unwrap_or(true)
        && !listed(desktop.not_show_in()).unwrap_or(false)
        && desktop.try_exec().is_none_or(try_exec_found)
}

/// `TryExec`: the program must exist, or the application is not installed.
fn try_exec_found(program: &str) -> bool {
    if program.contains('/') {
        Path::new(program).is_file()
    } else {
        crate::launch::on_path(program)
    }
}

fn entry(desktop: &DesktopEntry, locales: &[String], themes: &[String]) -> Option<Entry> {
    let name = desktop.name(locales)?.to_string();
    let argv = desktop.parse_exec().ok().filter(|argv| !argv.is_empty())?;
    let mut keywords = Vec::new();
    keywords.extend(desktop.generic_name(locales).map(|name| name.to_string()));
    keywords.extend(desktop.keywords(locales).unwrap_or_default().iter().map(|word| word.to_string()));
    // The program's own name, so `code` finds Visual Studio Code.
    keywords.extend(Path::new(&argv[0]).file_name().map(|name| name.to_string_lossy().to_string()));
    Some(Entry {
        label: name.into(),
        detail: None,
        keywords: keywords.join(" "),
        icon: desktop
            .icon()
            .and_then(|icon| find_icon(icon, themes))
            .and_then(|path| icon::load(&path))
            .map(Icon::Image),
        action: Action::Launch {
            id: desktop.id().to_string(),
            argv,
            terminal: desktop.terminal(),
            directory: desktop.path().map(PathBuf::from),
        },
    })
}

/// Icon themes to search, in order: the configured one or GTK's, then the fallbacks.
pub fn themes(configured: Option<&str>) -> Vec<String> {
    configured
        .map(str::to_string)
        .or_else(freedesktop_icons::default_theme_gtk)
        .into_iter()
        .chain(["hicolor", "Adwaita", "AdwaitaLegacy"].map(String::from))
        .collect()
}

/// An icon by name in the given themes, or a path as is.
pub fn find_icon(name: &str, themes: &[String]) -> Option<PathBuf> {
    if name.starts_with('/') {
        return Path::new(name).is_file().then(|| PathBuf::from(name));
    }
    let size = icon_size();
    themes.iter().find_map(|theme| freedesktop_icons::lookup(name).with_size(size).with_theme(theme).with_cache().find())
        .or_else(|| {
            // Some applications install their icon straight into pixmaps.
            ["png", "svg", "xpm"]
                .iter()
                .map(|extension| PathBuf::from(format!("/usr/share/pixmaps/{name}.{extension}")))
                .find(|path| path.is_file())
        })
}

/// The application a window belongs to, by its WM_CLASS.
pub fn for_window_class<'a>(entries: &'a [Entry], class: &str, instance: &str) -> Option<&'a Entry> {
    let class = class.to_ascii_lowercase();
    let instance = instance.to_ascii_lowercase();
    entries.iter().find(|entry| {
        let Action::Launch { id, argv, .. } = &entry.action else {
            return false;
        };
        let id = id.to_ascii_lowercase();
        let program = Path::new(&argv[0]).file_name().map(|name| name.to_string_lossy().to_ascii_lowercase());
        id == class
            || id == instance
            || id.rsplit('.').next() == Some(class.as_str())
            || program.as_deref() == Some(class.as_str())
            || program.as_deref() == Some(instance.as_str())
    })
}
