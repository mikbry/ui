//! Semantic sRGB bytes from the shipped opt-in DOM contrast recipe (#204).
//! Backends own conversion, compositing and component-state policy.

/// The optional application palette. Values match `mikui-web/high-contrast.css`;
/// ordinary light/dark catalogs and application defaults are unchanged.
pub const HIGH_CONTRAST_COLORS: &[(&str, [u8; 3])] = &[
    ("background", [0, 0, 0]),
    ("foreground", [255, 255, 255]),
    ("card", [0, 0, 0]),
    ("card-foreground", [255, 255, 255]),
    ("popover", [0, 0, 0]),
    ("popover-foreground", [255, 255, 255]),
    ("primary", [255, 255, 0]),
    ("primary-foreground", [0, 0, 0]),
    ("secondary", [32, 32, 32]),
    ("secondary-foreground", [255, 255, 255]),
    ("muted", [32, 32, 32]),
    ("muted-foreground", [221, 221, 221]),
    ("accent", [255, 255, 0]),
    ("accent-foreground", [0, 0, 0]),
    ("destructive", [255, 154, 154]),
    ("destructive-foreground", [0, 0, 0]),
    ("border", [170, 170, 170]),
    ("input", [170, 170, 170]),
    ("ring", [255, 255, 0]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_matches_every_shipped_dom_semantic_color() {
        let css = include_str!("../../web/high-contrast.css");
        let block = css
            .split("body.mikui-high-contrast {")
            .nth(1)
            .unwrap()
            .split('}')
            .next()
            .unwrap();
        let vars: Vec<_> = block
            .lines()
            .filter_map(|line| {
                let (name, value) = line.trim().strip_prefix("--")?.split_once(": #")?;
                let value = value.trim_end_matches(';');
                let hex = if value.len() == 3 {
                    value.chars().flat_map(|c| [c, c]).collect::<String>()
                } else {
                    value.to_owned()
                };
                let bytes = std::array::from_fn(|i| {
                    u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap()
                });
                Some((name, bytes))
            })
            .collect();
        assert_eq!(HIGH_CONTRAST_COLORS, vars);
    }
}
