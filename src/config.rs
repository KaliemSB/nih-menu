//! The configuration: two files in `$XDG_CONFIG_HOME/nih/`.
//!
//! - `nih/config.toml`, shared by the nih programs: theme, theme file, colors and font.
//! - `nih/menu/config.toml`, the menu's own: the same four, which override the shared
//!   ones, and the menu's settings.
//!
//! The theme is built in layers: the built-in theme, the shared theme file, the shared
//! colors, the menu's theme file, the menu's colors. Read each time a menu opens, so a
//! change applies to the next one. A missing file means defaults; a file with a mistake is
//! refused, and the menu says what is wrong.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::Hsla;
use gpuicn::theme::UiTheme;
use serde::Deserialize;

use crate::color::parse_color;
use crate::theme::{self, Layer};

#[derive(Clone, Debug)]
pub struct Config {
    pub theme: UiTheme,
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
            theme: theme::dark(),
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

/// The shared file: only what every nih program uses.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct SharedFile {
    theme: Option<String>,
    theme_file: Option<String>,
    colors: BTreeMap<String, String>,
    font: Option<String>,
}

/// A configuration file's text and where it came from.
struct Source<'a> {
    text: &'a str,
    /// For messages, and the directory relative paths start from.
    path: &'a Path,
}

/// The theme settings of one file, the shared one or the menu's.
struct Look<'a> {
    theme_file: Option<String>,
    colors: BTreeMap<String, String>,
    path: &'a Path,
    /// The shared file: colors other programs use are welcome there.
    shared: bool,
}

/// `$XDG_CONFIG_HOME/nih`, else `~/.config/nih`.
fn nih_directory() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("nih")
}

/// `path: ` in front of a message, or nothing for a file with no path (in tests).
fn place(path: &Path) -> String {
    if path.as_os_str().is_empty() { String::new() } else { format!("{}: ", path.display()) }
}

/// A file's text, or `None` when it does not exist.
fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

impl Config {
    /// The menu's own file: `$XDG_CONFIG_HOME/nih/menu/config.toml`.
    pub fn default_path() -> PathBuf {
        nih_directory().join("menu").join("config.toml")
    }

    /// The file shared by the nih programs: `$XDG_CONFIG_HOME/nih/config.toml`.
    pub fn shared_path() -> PathBuf {
        nih_directory().join("config.toml")
    }

    /// Read the shared file and the menu's file at `path`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let shared_path = Self::shared_path();
        let shared = read(&shared_path)?;
        let own = read(path)?;
        Self::from_sources(
            shared.as_deref().map(|text| Source { text, path: &shared_path }),
            own.as_deref().map(|text| Source { text, path }),
        )
    }

    fn from_sources(shared: Option<Source>, own: Option<Source>) -> Result<Self, String> {
        let parse_error = |path: &Path, error: toml::de::Error| format!("{}{}", place(path), error.message());
        let shared_file: SharedFile = match &shared {
            Some(source) => toml::from_str(source.text).map_err(|error| parse_error(source.path, error))?,
            None => SharedFile::default(),
        };
        let file: File = match &own {
            Some(source) => toml::from_str(source.text).map_err(|error| parse_error(source.path, error))?,
            None => File::default(),
        };
        let no_path = Path::new("");
        let shared_path = shared.as_ref().map_or(no_path, |source| source.path);
        let own_path = own.as_ref().map_or(no_path, |source| source.path);
        let own_place = place(own_path);
        let defaults = Self::default();

        let (theme_name, theme_path) = match (&file.theme, &shared_file.theme) {
            (Some(theme), _) => (Some(theme.as_str()), own_path),
            (None, Some(theme)) => (Some(theme.as_str()), shared_path),
            (None, None) => (None, own_path),
        };
        let dark = match theme_name {
            None | Some("dark") => true,
            Some("light") => false,
            Some(other) => return Err(format!("{}theme: {other:?} is neither dark nor light", place(theme_path))),
        };
        let looks = [
            Look { theme_file: shared_file.theme_file, colors: shared_file.colors, path: shared_path, shared: true },
            Look { theme_file: file.theme_file, colors: file.colors, path: own_path, shared: false },
        ];
        let theme = theme_from(dark, &looks)?;

        let width = match file.width {
            None => defaults.width,
            Some(width) if (200. ..=4000.).contains(&width) => width,
            Some(_) => return Err(format!("{own_place}width: expected 200 to 4000 pixels")),
        };
        let lines = match file.lines {
            None => defaults.lines,
            Some(lines) if (1..=100).contains(&lines) => lines,
            Some(_) => return Err(format!("{own_place}lines: expected 1 to 100")),
        };
        let overlay = match file.overlay {
            None => defaults.overlay,
            Some(text) => {
                let [r, g, b, a] = parse_color(&text)
                    .ok_or_else(|| format!("{own_place}overlay: {text:?} is not a CSS color"))?;
                let channel = |value: u8| f32::from(value) / 255.;
                gpui_kit::Rgba { r: channel(r), g: channel(g), b: channel(b), a: channel(a) }.into()
            }
        };
        let terminal = file
            .terminal
            .map(|command| command.split_whitespace().map(str::to_string).collect::<Vec<_>>())
            .filter(|words| !words.is_empty());

        Ok(Self {
            theme,
            font: file.font.or(shared_file.font).filter(|font| !font.is_empty()),
            width,
            lines,
            overlay,
            terminal,
            icon_theme: file.icon_theme.filter(|name| !name.is_empty()),
        })
    }
}

/// The theme from each file's theme file and colors, in order.
fn theme_from(dark: bool, looks: &[Look]) -> Result<UiTheme, String> {
    let mut sheets = Vec::new();
    for look in looks {
        let sheet = match &look.theme_file {
            Some(theme_file) => {
                let css_path = resolve_path(theme_file, look.path.parent());
                let css = std::fs::read_to_string(&css_path)
                    .map_err(|error| format!("{}theme_file: {}: {error}", place(look.path), css_path.display()))?;
                Some((css_path, css))
            }
            None => None,
        };
        sheets.push((sheet, look.colors.clone().into_iter().collect::<Vec<_>>()));
    }
    let mut layers = Vec::new();
    for ((sheet, colors), look) in sheets.iter().zip(looks) {
        if let Some((css_path, css)) = sheet {
            layers.push(Layer::Css { css, place: format!("{}theme_file: {}", place(look.path), css_path.display()) });
        }
        let colors_place = format!("{}colors.", place(look.path));
        layers.push(Layer::Colors { colors, place: colors_place, shared: look.shared });
    }
    theme::resolve_layers(dark, &layers)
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

    fn own(text: &str) -> Option<Source<'_>> {
        Some(Source { text, path: Path::new("") })
    }

    fn config(text: &str) -> Config {
        Config::from_sources(None, own(text)).unwrap()
    }

    fn error(text: &str) -> String {
        Config::from_sources(None, own(text)).unwrap_err()
    }

    fn both(shared: &str, menu: &str) -> Result<Config, String> {
        Config::from_sources(
            Some(Source { text: shared, path: Path::new("nih/config.toml") }),
            Some(Source { text: menu, path: Path::new("nih/menu/config.toml") }),
        )
    }

    #[test]
    fn the_menus_file_overrides_the_shared_one() {
        let shared = "theme = \"light\"\nfont = \"Inter\"\n[colors]\npopover = \"#ff0000\"\nradius = \"4px\"";
        let config = both(shared, "").unwrap();
        assert_eq!(config.theme, theme::resolve(false, None, &[
            ("popover".into(), "#ff0000".into()),
            ("radius".into(), "4px".into()),
        ]).unwrap());
        assert_eq!(config.font.as_deref(), Some("Inter"));

        // Its own theme, font and colors win; the shared colors it does not set stay.
        let config = both(shared, "theme = \"dark\"\nfont = \"Geist\"\n[colors]\nradius = \"0\"").unwrap();
        assert_eq!(config.theme, theme::resolve(true, None, &[
            ("popover".into(), "#ff0000".into()),
            ("radius".into(), "0".into()),
        ]).unwrap());
        assert_eq!(config.font.as_deref(), Some("Geist"));
    }

    #[test]
    fn mistakes_name_their_file() {
        assert_eq!(both("width = 600", "").unwrap_err().split(':').next(), Some("nih/config.toml"));
        assert!(both("theme = \"blue\"", "").unwrap_err().starts_with("nih/config.toml: theme: "));
        assert!(both("[colors]\nmuted = \"x\"", "").unwrap_err().starts_with("nih/config.toml: colors.muted: "));
        // Colors only other programs use are fine in the shared file, if they are colors.
        assert!(both("[colors]\nurgent = \"#f5c2e7\"", "").is_ok());
        assert!(both("[colors]\nurgent = \"x\"", "").unwrap_err().starts_with("nih/config.toml: colors.urgent: "));
        assert!(both("", "[colors]\nurgent = \"#f5c2e7\"").unwrap_err().contains("not a shadcn/ui theme variable"));
        // Every shadcn/ui variable goes to the components.
        assert!(both("", "[colors]\nprimary = \"#f5c2e7\"").is_ok());
        assert!(both("", "lines = 0").unwrap_err().starts_with("nih/menu/config.toml: lines: "));
        assert!(both("", "theme_file = \"missing.css\"").unwrap_err().starts_with(
            "nih/menu/config.toml: theme_file: nih/menu/missing.css: "
        ));
    }

    #[test]
    fn an_empty_file_means_defaults() {
        let config = config("");
        assert_eq!(config.theme, theme::dark());
        assert_eq!((config.width, config.lines), (512., 9));
        assert!(config.terminal.is_none());
    }

    #[test]
    fn settings_are_read() {
        let config = config(
            "theme = \"light\"\nwidth = 640\nlines = 12\noverlay = \"transparent\"\n\
             terminal = \"alacritty -e\"\n[colors]\nradius = \"0\"",
        );
        assert_eq!(config.theme.radius.base, gpui_kit::px(0.));
        assert_eq!(config.theme.mode, gpuicn::theme::ThemeMode::Light);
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
