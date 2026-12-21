//! The optional open-state highlight belongs to the collapsible recipe.

pub fn collapsible(highlight: bool, open: bool, class: &str) -> String {
    let appearance = match (highlight, open) {
        (true, true) => "collapsible-highlight bg-muted",
        (true, false) => "collapsible-highlight",
        _ => "",
    };
    ["collapsible-composed", appearance, class]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}
