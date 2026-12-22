//! Layout tokens for grouped triggers and editable popover content.

pub const TRIGGER_STACK: &str = "flex flex-col items-center gap-4";
pub const TRIGGER_ROW: &str = "flex flex-wrap justify-center gap-2";
pub const SPACED_TRIGGERS: &str = "flex flex-wrap justify-center gap-6";
pub const SHORT_MESSAGE_WIDTH: u32 = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormRecipe {
    pub width: u32,
    pub group: &'static str,
    pub editor: &'static str,
    pub row: &'static str,
    pub label: &'static str,
}

/// A compact label column with a flexible editor in a narrow panel.
pub const NARROW: FormRecipe = FormRecipe {
    width: 256,
    group: "flex flex-col gap-4",
    editor: "h-8",
    row: "gap-2",
    label: "w-18 shrink-0",
};

/// A wider label column and gutter for densely stacked fields.
pub const WIDE: FormRecipe = FormRecipe {
    width: 320,
    group: "flex flex-col gap-2",
    editor: "h-8",
    row: "gap-4",
    label: "w-22 shrink-0",
};
