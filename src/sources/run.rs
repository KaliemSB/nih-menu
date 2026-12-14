//! Programs on PATH, as dmenu_run lists them.

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;

use gpui_icons::LucideIcon;

use crate::entry::{Action, Entry, Icon};

pub fn load() -> Vec<Entry> {
    let mut names = BTreeSet::new();
    let path = std::env::var_os("PATH").unwrap_or_default();
    for directory in std::env::split_paths(&path) {
        let Ok(listing) = std::fs::read_dir(&directory) else {
            continue;
        };
        for item in listing.flatten() {
            let Ok(metadata) = item.metadata() else {
                continue;
            };
            if metadata.is_file() && metadata.permissions().mode() & 0o111 != 0 {
                names.insert(item.file_name().to_string_lossy().to_string());
            }
        }
    }
    names
        .into_iter()
        .map(|name| Entry {
            icon: Some(Icon::Builtin(LucideIcon::SquareTerminal)),
            ..Entry::text(name.clone(), Action::Run(name))
        })
        .collect()
}
