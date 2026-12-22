//! Typography for standalone control labels.

pub struct LabelRecipe {
    pub class: &'static str,
}

pub fn label() -> LabelRecipe {
    LabelRecipe {
        class: "text-sm leading-none font-medium text-foreground",
    }
}
