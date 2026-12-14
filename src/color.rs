//! CSS colors, in every format shadcn/ui themes use.

/// A color as red, green, blue and alpha.
pub type Rgba = [u8; 4];

/// Any CSS color: hex, `rgb()`, `hsl()`, `oklch()`, `oklab()`, `hwb()`, `lab()`, `lch()` or a
/// color name. Bare `H S% L%`, as shadcn/ui themes before Tailwind 4 write them, reads as
/// `hsl(H S% L%)`.
pub fn parse_color(text: &str) -> Option<Rgba> {
    let text = text.trim();
    let color = csscolorparser::parse(text).ok().or_else(|| {
        let bare = !text.is_empty() && !text.contains(['(', '#']);
        bare.then(|| csscolorparser::parse(&format!("hsl({text})")).ok()).flatten()
    })?;
    Some(color.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_in_every_shadcn_format() {
        assert_eq!(parse_color("240 21.05% 14.90%"), Some([0x1e, 0x1e, 0x2e, 0xff]));
        assert_eq!(parse_color("oklch(0.205 0 0)"), Some([0x17, 0x17, 0x17, 0xff]));
        assert_eq!(parse_color("oklch(1 0 0 / 10%)"), Some([0xff, 0xff, 0xff, 0x1a]));
        assert_eq!(parse_color("#ff000080"), Some([0xff, 0, 0, 0x80]));
        assert_eq!(parse_color("nonsense"), None);
        assert_eq!(parse_color(""), None);
    }
}
