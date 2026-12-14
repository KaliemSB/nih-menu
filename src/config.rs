//! The configuration file: `$XDG_CONFIG_HOME/nih-menu/config.toml`.
//!
//! Read each time a menu opens, so a change applies to the next one. A missing file means
//! defaults; a file with a mistake is refused, and the menu says what is wrong.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui::Hsla;
use serde::Deserialize;

use crate::color::parse_color;
use crate::theme::Theme;

#[derive(Clone, Debug)]
pub struct Config {
    pub theme: Theme,
    /// Font family; chosen automatically when unset.
    pub font: Option<String>,
    /// Width of the panel in pixels.
    pub width: f32,
    /// Rows the list shows before it scrolls.
    pub lines: usize,
    /// Color laid over the screen behind the panel.
    pub overlay: Hsla,
    /// Program and arguments that run a command in a terminal; the command is appended.
    pub terminal: Option<Vec<String>>,
    /// Icon theme for application icons; unset follows GTK's setting, then hicolor.
    pub icon_theme: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::dark(),
            font: None,
            // shadcn/ui's `max-w-lg`.
            width: 512.,
            // shadcn/ui's `max-h-72`: nine rows of 32 pixels.
            lines: 9,
            // The dialog overlay's `bg-black/10`.
            overlay: Hsla { h: 0., s: 0., l: 0., a: 0.1 },
            terminal: None,
            icon_theme: None,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct File {
    theme: Option<String>,
    theme_file: Option<String>,
    colors: BTreeMap<String, String>,
    font: Option<String>,
    width: Option<f32>,
    lines: Option<usize>,
    overlay: Option<String>,
    terminal: Option<String>,
    icon_theme: Option<String>,
}

impl Config {
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("nih-menu").join("config.toml")
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_toml(&text, path.parent()).map_err(|error| format!("{}: {error}", path.display())),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(format!("{}: {error}", path.display())),
        }
    }

    fn from_toml(text: &str, directory: Option<&Path>) -> Result<Self, String> {
        let file: File = toml::from_str(text).map_err(|error| error.message().to_string())?;
        let defaults = Self::default();

        let dark = match file.theme.as_deref() {
            None | Some("dark") => true,
            Some("light") => false,
            Some(other) => return Err(format!("theme: {other:?} is neither dark nor light")),
        };
        let theme_css = file
            .theme_file
            .as_deref()
            .map(|path| {
                let path = resolve_path(path, directory);
                std::fs::read_to_string(&path)
                    .map(|css| (path.clone(), css))
                    .map_err(|error| format!("theme_file: {}: {error}", path.display()))
            })
            .transpose()?;
        let overrides: Vec<(String, String)> = file.colors.into_iter().collect();
        let theme = Theme::resolve(dark, theme_css.as_ref().map(|(_, css)| css.as_str()), &overrides)
            .map_err(|error| match &theme_css {
                Some((path, _)) if error.starts_with("line ") => format!("theme_file: {}: {error}", path.display()),
                _ => format!("colors.{error}"),
            })?;

        let width = match file.width {
            None => defaults.width,
            Some(width) if (200. ..=4000.).contains(&width) => width,
            Some(_) => return Err("width: expected 200 to 4000 pixels".into()),
        };
        let lines = match file.lines {
            None => defaults.lines,
            Some(lines) if (1..=100).contains(&lines) => lines,
            Some(_) => return Err("lines: expected 1 to 100".into()),
        };
        let overlay = match file.overlay {
            None => defaults.overlay,
            Some(text) => {
                let [r, g, b, a] = parse_color(&text).ok_or_else(|| format!("overlay: {text:?} is not a CSS color"))?;
                let channel = |value: u8| f32::from(value) / 255.;
                gpui::Rgba { r: channel(r), g: channel(g), b: channel(b), a: channel(a) }.into()
            }
        };
        let terminal = file
            .terminal
            .map(|command| command.split_whitespace().map(str::to_string).collect::<Vec<_>>())
            .filter(|words| !words.is_empty());

        Ok(Self {
            theme,
            font: file.font.filter(|font| !font.is_empty()),
            width,
            lines,
            overlay,
            terminal,
            icon_theme: file.icon_theme.filter(|name| !name.is_empty()),
        })
    }
}

/// A path from the configuration: `~/` is the home directory, and a relative path starts
/// from the configuration file's directory.
fn resolve_path(path: &str, directory: Option<&Path>) -> PathBuf {
    let path = match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(path),
    };
    match directory {
        Some(directory) if path.is_relative() => directory.join(path),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> Config {
        Config::from_toml(text, None).unwrap()
    }

    fn error(text: &str) -> String {
        Config::from_toml(text, None).unwrap_err()
    }

    #[test]
    fn an_empty_file_means_defaults() {
        let config = config("");
        assert_eq!(config.theme, Theme::dark());
        assert_eq!((config.width, config.lines), (512., 9));
        assert!(config.terminal.is_none());
    }

    #[test]
    fn settings_are_read() {
        let config = config(
            "theme = \"light\"\nwidth = 640\nlines = 12\noverlay = \"transparent\"\n\
             terminal = \"alacritty -e\"\n[colors]\nradius = \"0\"",
        );
        assert_eq!(config.theme.radius, 0.);
        assert_eq!((config.width, config.lines), (640., 12));
        assert_eq!(config.overlay.a, 0.);
        assert_eq!(config.terminal, Some(vec!["alacritty".to_string(), "-e".to_string()]));
    }

    #[test]
    fn mistakes_are_refused() {
        assert!(error("theme = \"blue\"").starts_with("theme: "));
        assert!(error("lines = 0").starts_with("lines: "));
        assert!(error("overlay = \"nope\"").starts_with("overlay: "));
        assert!(error("[colors]\npopover = \"nope\"").starts_with("colors.popover: "));
        assert!(error("colour = 1").contains("unknown field"));
        assert!(error("theme_file = \"/nonexistent.css\"").starts_with("theme_file: "));
    }
}
