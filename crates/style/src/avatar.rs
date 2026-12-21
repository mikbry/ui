//! Stacked portrait presentation and responsive thresholds.

pub struct GroupRecipe {
    pub class: &'static str,
    pub expand_at: f32,
}

pub fn group() -> GroupRecipe {
    GroupRecipe {
        class: "avatar-group flex items-center -space-x-2",
        expand_at: 640.0,
    }
}
