//! Menu colors and corner radius, read from shadcn/ui's CSS variables.
//!
//! A theme is the CSS shadcn/ui themes are written in: `--popover: ...;` declarations, bare
//! or inside `:root { }` and `.dark { }`. The built-in dark and light themes are shadcn/ui's
//! own neutral theme, read the same way, so any shadcn/ui theme file can replace them.

use std::collections::HashMap;

use cssparser::{Delimiter, ParseError, Parser, Token};
use gpui::{Hsla, Rgba as GpuiRgba};

use crate::color::{Rgba, parse_color};

/// shadcn/ui's neutral theme (Tailwind 4), trimmed to the variables the menu uses.
const NEUTRAL: &str = "
:root {
  --radius: 0.625rem;
  --foreground: oklch(0.145 0 0);
  --popover: oklch(1 0 0);
  --popover-foreground: oklch(0.145 0 0);
  --muted: oklch(0.97 0 0);
  --muted-foreground: oklch(0.556 0 0);
  --border: oklch(0.922 0 0);
  --input: oklch(0.922 0 0);
}
.dark {
  --foreground: oklch(0.985 0 0);
  --popover: oklch(0.205 0 0);
  --popover-foreground: oklch(0.985 0 0);
  --muted: oklch(0.269 0 0);
  --muted-foreground: oklch(0.708 0 0);
  --border: oklch(1 0 0 / 10%);
  --input: oklch(1 0 0 / 15%);
}
";

/// The variables the menu uses, without their leading `--`. Others in a theme file
/// (`--chart-1`, `--sidebar`, ...) are ignored.
pub const VARIABLES: [&str; 8] = [
    "radius",
    "foreground",
    "popover",
    "popover-foreground",
    "muted",
    "muted-foreground",
    "border",
    "input",
];

/// The colors of shadcn/ui's command menu, as its classic style draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// The panel: `bg-popover text-popover-foreground`.
    pub popover: Hsla,
    pub popover_foreground: Hsla,
    /// The panel's outline: `ring-foreground/10`.
    pub ring: Hsla,
    /// The search field: `bg-input/30 border-input/30`.
    pub input_bg: Hsla,
    pub input_border: Hsla,
    /// Placeholder, group heading, shortcuts, icons.
    pub muted_foreground: Hsla,
    /// The chosen row: `bg-muted text-foreground`.
    pub selected_bg: Hsla,
    pub selected_fg: Hsla,
    /// Separators.
    pub border: Hsla,
    /// `--radius` in pixels: `rounded-lg`. The panel is `rounded-xl`, 4 pixels more.
    pub radius: f32,
}

/// One source of theme variables.
pub enum Layer<'a> {
    /// A theme file's CSS; mistakes read `{place}: line N: ...`.
    Css { css: &'a str, place: String },
    /// Single variables; mistakes read `{place}{variable}: ...`. `shared` colors come from
    /// the file all nih programs read: a variable the menu does not use is skipped there,
    /// its value still checked, instead of refused.
    Colors { colors: &'a [(String, String)], place: String, shared: bool },
}

impl Theme {
    /// [`Self::resolve_layers`] with a theme file, then single variables.
    pub fn resolve(dark: bool, file: Option<&str>, overrides: &[(String, String)]) -> Result<Self, String> {
        let mut layers = Vec::new();
        if let Some(css) = file {
            layers.push(Layer::Css { css, place: String::new() });
        }
        layers.push(Layer::Colors { colors: overrides, place: String::new(), shared: false });
        Self::resolve_layers(dark, &layers)
    }

    /// The theme for dark or light mode: shadcn/ui's neutral theme, then each layer in
    /// order, each overriding the ones before. A mistake is reported with its layer's place.
    pub fn resolve_layers(dark: bool, layers: &[Layer]) -> Result<Self, String> {
        let mut values: HashMap<&str, String> = HashMap::new();
        let apply = |values: &mut HashMap<&str, String>,
                     declarations: Vec<Declaration>,
                     place: &dyn Fn(&Declaration) -> String| {
            for declaration in declarations {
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
                check(name, &declaration.value).map_err(|error| format!("{}: {error}", place(&declaration)))?;
                values.insert(name, declaration.value);
            }
            Ok::<_, String>(())
        };

        apply(&mut values, declarations(NEUTRAL), &|_| "built-in theme".to_string())?;
        for layer in layers {
            match layer {
                Layer::Css { css, place } => apply(&mut values, declarations(css), &|declaration| {
                    if place.is_empty() {
                        format!("line {}", declaration.line)
                    } else {
                        format!("{place}: line {}", declaration.line)
                    }
                })?,
                Layer::Colors { colors, place, shared } => {
                    for (name, value) in colors.iter() {
                        let found = VARIABLES.iter().find(|known| *known == name);
                        if found.is_none() && *shared {
                            check(name, value).map_err(|error| format!("{place}{name}: {error}"))?;
                            continue;
                        }
                        let Some(&known) = found else {
                            return Err(format!(
                                "{place}{name}: not a variable the menu uses; expected one of {}",
                                VARIABLES.join(", ")
                            ));
                        };
                        check(known, value).map_err(|error| format!("{place}{name}: {error}"))?;
                        values.insert(known, value.clone());
                    }
                }
            }
        }

        // Every variable has a value: the built-in theme sets all of them.
        let color = |name: &str| to_hsla(parse_color(&values[name]).expect("checked"));
        let input = color("input");
        Ok(Self {
            popover: color("popover"),
            popover_foreground: color("popover-foreground"),
            ring: fade(color("foreground"), 0.1),
            input_bg: fade(input, 0.3),
            input_border: fade(input, 0.3),
            muted_foreground: color("muted-foreground"),
            selected_bg: color("muted"),
            selected_fg: color("foreground"),
            border: color("border"),
            radius: parse_length(&values["radius"]).expect("checked"),
        })
    }

    pub fn dark() -> Self {
        Self::resolve(true, None, &[]).expect("the built-in theme is valid")
    }
}

/// Whether `value` suits the variable `name`.
fn check(name: &str, value: &str) -> Result<(), String> {
    if name == "radius" {
        parse_length(value).map(|_| ()).ok_or_else(|| format!("{value:?} is not a length like 0.625rem or 10px"))
    } else {
        parse_color(value).map(|_| ()).ok_or_else(|| format!("{value:?} is not a CSS color"))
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

fn to_hsla([r, g, b, a]: Rgba) -> Hsla {
    let [r, g, b, a] = [r, g, b, a].map(|channel| f32::from(channel) / 255.);
    GpuiRgba { r, g, b, a }.into()
}

/// Tailwind's `color/30`: the color at a fraction of its own opacity.
pub fn fade(color: Hsla, amount: f32) -> Hsla {
    Hsla { a: color.a * amount, ..color }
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

    fn rgba(color: Hsla) -> [u8; 4] {
        let GpuiRgba { r, g, b, a } = color.to_rgb();
        [r, g, b, a].map(|channel| (channel * 255.).round() as u8)
    }

    fn close(color: Hsla, expected: u32) {
        let expected = expected.to_be_bytes();
        let actual = rgba(color);
        for (a, e) in actual.iter().zip(expected) {
            assert!(a.abs_diff(e) <= 1, "{actual:02x?} is not {expected:02x?}");
        }
    }

    #[test]
    fn built_in_themes_are_shadcn_neutral() {
        let dark = Theme::resolve(true, None, &[]).unwrap();
        close(dark.popover, 0x171717ff);
        close(dark.popover_foreground, 0xfafafaff);
        close(dark.selected_bg, 0x262626ff);
        close(dark.ring, 0xfafafa1a);
        close(dark.input_bg, 0xffffff0b);
        assert_eq!(dark.radius, 10.);

        let light = Theme::resolve(false, None, &[]).unwrap();
        close(light.popover, 0xffffffff);
        close(light.selected_fg, 0x0a0a0aff);
        close(light.selected_bg, 0xf5f5f5ff);
    }

    #[test]
    fn theme_files_and_overrides_apply_in_order() {
        // As shadcn/ui themes are often shared: no selector, Tailwind 3 HSL, comments.
        let file = "--radius: 0.5rem;\n--popover: 240 21.05% 14.90%; /* base */\n--chart-1: 329 21% 37%;";
        let theme = Theme::resolve(true, Some(file), &[]).unwrap();
        close(theme.popover, 0x1e1e2eff);
        assert_eq!(theme.radius, 8.);

        let blocks = ":root { --popover: #ffffff; --border: #111111; }\n.dark { --popover: oklch(0.205 0 0); }";
        let dark = Theme::resolve(true, Some(blocks), &[]).unwrap();
        close(dark.popover, 0x171717ff);
        close(dark.border, 0x111111ff);
        close(Theme::resolve(false, Some(blocks), &[]).unwrap().popover, 0xffffffff);

        let overrides = [("popover".to_string(), "hsl(0 100% 50%)".to_string())];
        close(Theme::resolve(true, Some(blocks), &overrides).unwrap().popover, 0xff0000ff);
    }

    #[test]
    fn mistakes_say_where_they_are() {
        let error = Theme::resolve(true, Some("\n\n--popover: nonsense;"), &[]).unwrap_err();
        assert_eq!(error, "line 3: \"nonsense\" is not a CSS color");
        let overrides = [("popover-bg".to_string(), "#000".to_string())];
        assert!(Theme::resolve(true, None, &overrides).unwrap_err().starts_with("popover-bg: not a variable"));
        assert!(Theme::resolve(true, Some("--font-sans: Geist, sans-serif;"), &[]).is_ok());
    }
}
