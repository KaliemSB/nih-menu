//! A row of the menu, whatever mode it comes from.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{RenderImage, SharedString};

#[derive(Clone, Debug)]
pub struct Entry {
    /// The text shown and matched first.
    pub label: SharedString,
    /// Shown on the right, as shadcn/ui's `CommandShortcut`.
    pub detail: Option<SharedString>,
    /// More text that finds the entry, such as an application's generic name or keywords.
    pub keywords: String,
    pub icon: Option<Icon>,
    pub action: Action,
}

#[derive(Clone, Debug)]
pub enum Icon {
    /// An image file: PNG, SVG, ...
    File(PathBuf),
    /// Pixels, such as a window's own icon.
    Image(Arc<RenderImage>),
    /// One of the built-in line icons, by asset path.
    Builtin(&'static str),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// dmenu: print the text.
    Print(String),
    /// Start a desktop application.
    Launch {
        /// Desktop file id, which history is kept under.
        id: String,
        argv: Vec<String>,
        terminal: bool,
        directory: Option<PathBuf>,
    },
    /// Run a command line with the shell.
    Run(String),
    /// Focus an X11 window.
    Focus(u32),
}

impl Entry {
    pub fn text(label: impl Into<SharedString>, action: Action) -> Self {
        Self { label: label.into(), detail: None, keywords: String::new(), icon: None, action }
    }

    /// What history remembers this entry by, if anything.
    pub fn history_key(&self) -> Option<&str> {
        match &self.action {
            Action::Launch { id, .. } => Some(id),
            Action::Run(command) => Some(command),
            Action::Print(_) | Action::Focus(_) => None,
        }
    }
}
