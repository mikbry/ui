//! Layout and text styles for messages and their groups and threads.

pub struct MessageRecipe {
    pub row: &'static str,
    pub avatar_column: &'static str,
    pub avatar: &'static str,
    pub empty_avatar: &'static str,
    pub content: &'static str,
    pub caption_row: &'static str,
    pub caption: &'static str,
    pub detail: &'static str,
    pub failed: &'static str,
    pub gap: u32,
    pub content_gap: u32,
    pub caption_inset: u32,
    pub caption_gap: u32,
    pub failure_gap: u32,
    pub avatar_footer_offset: u32,
}

pub fn message() -> MessageRecipe {
    MessageRecipe {
        row: "flex min-w-0",
        avatar_column: "flex flex-col shrink-0 items-center",
        avatar: "flex shrink-0",
        empty_avatar: "w-8 shrink-0",
        content: "flex flex-col min-w-0",
        caption_row: "flex flex-wrap items-center min-w-0",
        caption: "text-xs font-medium text-muted-foreground",
        detail: "text-xs font-normal text-muted-foreground",
        failed: "text-xs font-normal text-destructive",
        gap: 8,
        content_gap: 10,
        caption_inset: 12,
        caption_gap: 3,
        failure_gap: 8,
        avatar_footer_offset: 32,
    }
}

pub struct MessageStackRecipe {
    pub class: &'static str,
    pub gap: u32,
    pub max_width: Option<u32>,
}

pub fn message_group() -> MessageStackRecipe {
    MessageStackRecipe {
        class: "flex flex-col min-w-0",
        gap: 8,
        max_width: None,
    }
}

pub fn message_thread(spacious: bool) -> MessageStackRecipe {
    MessageStackRecipe {
        class: "flex flex-col min-w-0",
        gap: if spacious { 32 } else { 24 },
        max_width: Some(384),
    }
}
