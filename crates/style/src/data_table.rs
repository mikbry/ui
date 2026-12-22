//! Element utilities used by the table controls and the scrolling viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DataTableRecipe {
    pub root: &'static str,
    pub controls: &'static str,
    pub viewport: &'static str,
    pub table: &'static str,
    pub empty: &'static str,
    pub summary: &'static str,
}

pub const fn data_table() -> DataTableRecipe {
    DataTableRecipe {
        root: "w-full flex flex-col",
        controls: "w-full flex items-center gap-2 py-4",
        viewport: "w-full overflow-x-auto",
        table: "border rounded-lg",
        empty: "w-full text-center py-4 text-sm",
        summary: "flex-1 text-sm text-muted-foreground",
    }
}
