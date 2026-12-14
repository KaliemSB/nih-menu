//! The theme, from shadcn/ui's CSS variables, as gpuicn's components read it.
//!
//! A theme is the CSS shadcn/ui themes are written in: `--popover: ...;` declarations, bare
//! or inside `:root { }` and `.dark { }`. Without one, the theme is gpuicn's copy of
//! shadcn/ui's neutral theme. Each layer (a theme file, single colors) goes on top of the
//! ones before; the variables are checked here, so a mistake names its file and line, and
//! the result is handed to gpuicn as one `:root { }` block.

use std::collections::BTreeMap;

use cssparser::{Delimiter, ParseError, Parser, Token};
use gpuicn::theme::{ThemeMode, UiTheme};

use crate::color::parse_color;

/// The variables gpuicn's theme reads, without their leading `--`: shadcn/ui's own. Others
/// in a theme file (`--font-sans`, `--shadow-md`, ...) are ignored.
pub const VARIABLES: [&str; 39] = [
    "radius",
    "background",
    "foreground",
    "card",
    "card-foreground",
    "popover",
    "popover-foreground",
    "primary",
    "primary-foreground",
    "secondary",
    "secondary-foreground",
    "muted",
    "muted-foreground",
    "accent",
    "accent-foreground",
    "destructive",
    "destructive-foreground",
    "success",
    "success-foreground",
    "warning",
    "warning-foreground",
    "info",
    "info-foreground",
    "border",
    "input",
    "ring",
    "chart-1",
    "chart-2",
    "chart-3",
    "chart-4",
    "chart-5",
    "sidebar",
    "sidebar-foreground",
    "sidebar-primary",
    "sidebar-primary-foreground",
    "sidebar-accent",
    "sidebar-accent-foreground",
    "sidebar-border",
    "sidebar-ring",
];

/// One source of theme variables.
pub enum Layer<'a> {
    /// A theme file's CSS; mistakes read `{place}: line N: ...`.
    Css { css: &'a str, place: String },
    /// Single variables; mistakes read `{place}{variable}: ...`. `shared` colors come from
    /// the file all nih programs read: a variable that is not a theme variable is skipped
    /// there, its value still checked, instead of refused.
    Colors { colors: &'a [(String, String)], place: String, shared: bool },
}

/// [`resolve_layers`] with a theme file, then single variables.
#[cfg(test)]
pub fn resolve(dark: bool, file: Option<&str>, overrides: &[(String, String)]) -> Result<UiTheme, String> {
    let mut layers = Vec::new();
    if let Some(css) = file {
        layers.push(Layer::Css { css, place: String::new() });
    }
    layers.push(Layer::Colors { colors: overrides, place: String::new(), shared: false });
    resolve_layers(dark, &layers)
}

/// The theme for dark or light mode: shadcn/ui's neutral theme, then each layer in
/// order, each overriding the ones before. A mistake is reported with its layer's place.
pub fn resolve_layers(dark: bool, layers: &[Layer]) -> Result<UiTheme, String> {
    let mut values: BTreeMap<&'static str, String> = BTreeMap::new();
    for layer in layers {
        match layer {
            Layer::Css { css, place } => {
                for declaration in declarations(css) {
                    let applies = match declaration.block.as_str() {
                        "" | ":root" => true,
                        ".dark" => dark,
                        _ => false,
                    };
                    let Some(&name) = VARIABLES.iter().find(|name| **name == declaration.name) else {
                        continue;
                    };
                    if !applies {
                        continue;
                    }
                    let place = if place.is_empty() {
                        format!("line {}", declaration.line)
                    } else {
                        format!("{place}: line {}", declaration.line)
                    };
                    let value = normalize(name, &declaration.value).map_err(|error| format!("{place}: {error}"))?;
                    values.insert(name, value);
                }
            }
            Layer::Colors { colors, place, shared } => {
                for (name, value) in colors.iter() {
                    let found = VARIABLES.iter().find(|known| *known == name);
                    if found.is_none() && *shared {
                        normalize(name, value).map_err(|error| format!("{place}{name}: {error}"))?;
                        continue;
                    }
                    let Some(&known) = found else {
                        return Err(format!(
                            "{place}{name}: not a shadcn/ui theme variable; expected one of {}",
                            VARIABLES.join(", ")
                        ));
                    };
                    let value = normalize(known, value).map_err(|error| format!("{place}{name}: {error}"))?;
                    values.insert(known, value);
                }
            }
        }
    }

    // gpuicn starts from its neutral theme for the mode and applies `:root`, then `.dark`.
    let mut css = String::from(":root {\n");
    for (name, value) in &values {
        css.push_str(&format!("  --{name}: {value};\n"));
    }
    css.push_str("}\n.dark {}\n");
    let mode = if dark { ThemeMode::Dark } else { ThemeMode::Light };
    UiTheme::from_shadcn_css(&css, mode).map_err(|error| error.to_string())
}

/// The built-in dark theme: shadcn/ui's neutral one.
pub fn dark() -> UiTheme {
    UiTheme::neutral_dark()
}

/// The value of the variable `name` in a form gpuicn reads, or why it does not suit:
/// colors as `#rrggbbaa`, since theme files use formats gpuicn does not read (color names,
/// `hwb()`, `lab()`); the radius in pixels.
fn normalize(name: &str, value: &str) -> Result<String, String> {
    if name == "radius" {
        parse_length(value)
            .map(|pixels| format!("{pixels}px"))
            .ok_or_else(|| format!("{value:?} is not a length like 0.625rem or 10px"))
    } else {
        parse_color(value)
            .map(|[r, g, b, a]| format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
            .ok_or_else(|| format!("{value:?} is not a CSS color"))
    }
}

/// A length in pixels: `rem` (16 pixels), `px`, or a bare 0.
fn parse_length(value: &str) -> Option<f32> {
    let value = value.trim();
    let (number, unit) = if let Some(number) = value.strip_suffix("rem") {
        (number, 16.)
    } else if let Some(number) = value.strip_suffix("px") {
        (number, 1.)
    } else if value.parse::<f32>().ok() == Some(0.) {
        return Some(0.);
    } else {
        return None;
    };
    let number: f32 = number.trim().parse().ok()?;
    (number.is_finite() && number >= 0.).then_some(number * unit)
}

/// One `--name: value;` declaration.
#[derive(Debug, PartialEq)]
struct Declaration {
    /// Selector of the block it is in, such as `:root` or `.dark`; empty outside any block.
    block: String,
    /// Without the leading `--`.
    name: String,
    value: String,
    line: u32,
}

/// Every custom property declared in `css`, at the top level or one block deep.
fn declarations(css: &str) -> Vec<Declaration> {
    let mut parser = Parser::new(css);
    let mut found = Vec::new();
    collect(&mut parser, "", &mut found);
    found
}

fn collect(parser: &mut Parser<'_>, block: &str, found: &mut Vec<Declaration>) {
    // Tokens since the last declaration or block: the selector of the next block.
    let mut selector = String::new();
    loop {
        let Ok(token) = parser.next().cloned() else {
            return;
        };
        // Where the token ends, so blank lines and comments before it are counted.
        let line = parser.current_source_location().line + 1;
        match token {
            Token::Ident(name) if name.starts_with("--") => {
                selector.clear();
                if parser.expect_colon().is_err() {
                    continue;
                }
                let value = parser.parse_until_after(Delimiter::Semicolon, |parser| {
                    let start = parser.position();
                    while parser.next().is_ok() {}
                    Ok::<_, ParseError<()>>(parser.slice_from(start).trim().to_string())
                });
                if let Ok(value) = value {
                    found.push(Declaration {
                        block: block.to_string(),
                        name: name.trim_start_matches("--").to_string(),
                        value,
                        line,
                    });
                }
            }
            Token::CurlyBracketBlock => {
                let name = std::mem::take(&mut selector);
                // Only plain selectors such as `:root` and `.dark`; deeper nesting is not a theme.
                if block.is_empty() {
                    let _ = parser.parse_nested_block(|parser| {
                        collect(parser, name.trim(), found);
                        Ok::<_, ParseError<()>>(())
                    });
                }
            }
            Token::Semicolon => selector.clear(),
            Token::Colon => selector.push(':'),
            Token::Delim(character) => selector.push(character),
            Token::Ident(ident) => selector.push_str(&ident),
            Token::WhiteSpace(_) | Token::Comment(_) => {}
            _ => selector.push('?'),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Pixels, Rgba, px};

    fn close(color: Rgba, expected: u32) {
        let expected = expected.to_be_bytes();
        let Rgba { r, g, b, a } = color;
        let actual = [r, g, b, a].map(|channel| (channel * 255.).round() as u8);
        for (a, e) in actual.iter().zip(expected) {
            assert!(a.abs_diff(e) <= 1, "{actual:02x?} is not {expected:02x?}");
        }
    }

    fn radius(theme: &UiTheme) -> Pixels {
        theme.radius.base
    }

    #[test]
    fn built_in_themes_are_shadcn_neutral() {
        let dark = resolve(true, None, &[]).unwrap();
        assert_eq!(dark, UiTheme::neutral_dark());
        close(dark.colors.popover, 0x171717ff);
        close(dark.colors.popover_foreground, 0xfafafaff);
        close(dark.colors.muted, 0x262626ff);
        assert_eq!(radius(&dark), px(10.));

        let light = resolve(false, None, &[]).unwrap();
        assert_eq!(light, UiTheme::neutral_light());
        close(light.colors.popover, 0xffffffff);
        close(light.colors.foreground, 0x0a0a0aff);
        close(light.colors.muted, 0xf5f5f5ff);
    }

    #[test]
    fn theme_files_and_overrides_apply_in_order() {
        // As shadcn/ui themes are often shared: no selector, Tailwind 3 HSL, comments.
        let file = "--radius: 0.5rem;\n--popover: 240 21.05% 14.90%; /* base */\n--font-sans: Geist;";
        let theme = resolve(true, Some(file), &[]).unwrap();
        close(theme.colors.popover, 0x1e1e2eff);
        assert_eq!(radius(&theme), px(8.));

        let blocks = ":root { --popover: #ffffff; --border: #111111; }\n.dark { --popover: oklch(0.205 0 0); }";
        let dark = resolve(true, Some(blocks), &[]).unwrap();
        close(dark.colors.popover, 0x171717ff);
        close(dark.colors.border, 0x111111ff);
        close(resolve(false, Some(blocks), &[]).unwrap().colors.popover, 0xffffffff);

        let overrides = [("popover".to_string(), "hsl(0 100% 50%)".to_string())];
        close(resolve(true, Some(blocks), &overrides).unwrap().colors.popover, 0xff0000ff);
        // Formats gpuicn does not read itself, and alpha.
        let overrides = [("muted".to_string(), "rebeccapurple".to_string()), ("input".to_string(), "oklch(1 0 0 / 10%)".to_string())];
        let theme = resolve(true, None, &overrides).unwrap();
        close(theme.colors.muted, 0x663399ff);
        close(theme.colors.input, 0xffffff1a);
    }

    #[test]
    fn mistakes_say_where_they_are() {
        let error = resolve(true, Some("\n\n--popover: nonsense;"), &[]).unwrap_err();
        assert_eq!(error, "line 3: \"nonsense\" is not a CSS color");
        let overrides = [("popover-bg".to_string(), "#000".to_string())];
        assert!(resolve(true, None, &overrides).unwrap_err().starts_with("popover-bg: not a shadcn/ui theme variable"));
        assert!(resolve(true, Some("--font-sans: Geist, sans-serif;"), &[]).is_ok());
    }
}
