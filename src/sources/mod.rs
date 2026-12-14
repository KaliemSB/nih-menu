//! Where each mode's entries come from.

pub mod apps;
pub mod run;
pub mod windows;

use crate::entry::{Action, Entry};

/// dmenu: the lines given, as they are.
pub fn dmenu(items: Vec<String>) -> Vec<Entry> {
    items.into_iter().map(|item| Entry::text(item.clone(), Action::Print(item))).collect()
}
