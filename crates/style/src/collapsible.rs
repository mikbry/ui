//! The optional open-state highlight belongs to the collapsible recipe.

use crate::element::{Foreground, HoverFill, HoverForeground, HoverUnderline, Paint, Underline};
use crate::recipe::Color;

/// The preview's "Show more" trigger is the reference's link button:
/// `underline-offset-4 hover:underline`.
pub const PREVIEW_HOVER_UNDERLINE: HoverUnderline = HoverUnderline(Underline::offset(4.));

pub fn collapsible(highlight: bool, open: bool, class: &str) -> String {
    let appearance = if highlight {
        "collapsible-highlight"
    } else {
        ""
    };
    let base = ["collapsible-composed", appearance, class]
        .into_iter()
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if highlight && open {
        set_highlight(&base, true)
    } else {
        base
    }
}

/// Add or remove just the recipe's open-state token on the current element.
pub fn set_highlight(class: &str, open: bool) -> String {
    let mut tokens = class.split_whitespace().collect::<Vec<_>>();
    if open {
        // Caller-supplied background tokens retain precedence over the recipe.
        tokens.insert(0, "bg-muted");
    } else if let Some(i) = tokens.iter().position(|token| *token == "bg-muted") {
        tokens.remove(i);
    }
    tokens.join(" ")
}

/// A trigger that only brightens its text under the pointer:
/// `text-muted-foreground hover:text-foreground`, with no fill.
pub const QUIET_TRIGGER: (Foreground, HoverForeground, HoverFill) = (
    Foreground(Paint::MutedForeground),
    HoverForeground(Paint::Foreground),
    HoverFill(Paint::Themed {
        light: Color::Transparent,
        dark: Color::Transparent,
    }),
);
