//! Presentation values for a multiline text editor.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextareaRecipe {
    pub min_autosized_height: u32,
}

pub fn textarea() -> TextareaRecipe {
    TextareaRecipe {
        min_autosized_height: 64,
    }
}
