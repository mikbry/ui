use mikui::{TabItem, Tabs, TabsOrientation};

pub fn vertical() -> Tabs {
    ["Account", "Password", "Notifications"].into_iter().fold(
        Tabs::new().orientation(TabsOrientation::Vertical),
        |tabs, label| tabs.item(TabItem::new(label)),
    )
}
