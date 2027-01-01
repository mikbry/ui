use mikui::{TabItem, Tabs};

pub fn disabled() -> Tabs {
    Tabs::new()
        .item(TabItem::new("Home"))
        .item(TabItem::new("Disabled").disabled(true))
}
