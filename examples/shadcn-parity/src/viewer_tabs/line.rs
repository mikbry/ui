use mikui::{TabItem, Tabs, TabsVariant};

pub fn line() -> Tabs {
    ["Overview", "Analytics", "Reports"]
        .into_iter()
        .fold(Tabs::new().variant(TabsVariant::Line), |tabs, label| {
            tabs.item(TabItem::new(label))
        })
}
