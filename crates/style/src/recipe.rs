//! Shared color inputs for component recipes. Renderers resolve the tokens
//! against their active theme and choose how to emit the resulting paint.

use crate::{ColorTokens, Oklch};

macro_rules! recipe_tokens {
    ($($name:ident => ($field:ident, $property:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Token { $($name),+ }

        impl Token {
            pub const fn property(self) -> &'static str {
                match self { $(Self::$name => $property),+ }
            }

            pub fn get(self, tokens: &ColorTokens) -> Oklch {
                match self { $(Self::$name => tokens.$field),+ }
            }
        }
    };
}

recipe_tokens! {
    Background => (background, "--background"),
    Foreground => (foreground, "--foreground"),
    Card => (card, "--card"),
    CardForeground => (card_foreground, "--card-foreground"),
    Primary => (primary, "--primary"),
    PrimaryForeground => (primary_foreground, "--primary-foreground"),
    Secondary => (secondary, "--secondary"),
    SecondaryForeground => (secondary_foreground, "--secondary-foreground"),
    Muted => (muted, "--muted"),
    MutedForeground => (muted_foreground, "--muted-foreground"),
    Border => (border, "--border"),
    Input => (input, "--input"),
    Destructive => (destructive, "--destructive"),
    Ring => (ring, "--ring"),
    Accent => (accent, "--accent"),
    AccentForeground => (accent_foreground, "--accent-foreground"),
    // The palette holds no popover pair of its own: the card's is the same.
    Popover => (card, "--popover"),
    PopoverForeground => (card_foreground, "--popover-foreground"),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    Transparent,
    Token(Token),
    /// Multiply a theme color's existing alpha by the given fraction.
    Tint(Token, f32),
    /// Mix in the second token at the given fraction.
    Mix(Token, Token, f32),
    Srgb([u8; 3]),
    /// A literal colour with an alpha, the same in every theme.
    Srgba([u8; 3], f32),
}

impl From<Token> for Color {
    fn from(token: Token) -> Self {
        Self::Token(token)
    }
}

#[cfg(test)]
mod tests {
    /// The popover tokens fall back on the card's: the pinned palette must
    /// keep the two pairs equal.
    #[test]
    fn the_popover_pair_is_the_card_pair_in_the_pinned_palette() {
        let css = include_str!("../../../examples/shadcn-parity/tokens.css");
        let values = |name: &str| {
            css.lines()
                .filter_map(|line| line.trim().strip_prefix(name))
                .collect::<Vec<_>>()
        };
        assert_eq!(values("--popover:").len(), 2);
        assert_eq!(values("--popover:"), values("--card:"));
        assert_eq!(
            values("--popover-foreground:"),
            values("--card-foreground:")
        );
    }
}
