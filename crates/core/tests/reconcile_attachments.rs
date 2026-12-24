//! Trial of the comparison: every type the other four components attach, so
//! that a type that holds ids cannot appear unnoticed.

mod common;

use std::collections::BTreeSet;

use common::*;
use mikui_core::components::trial::Trial;
use mikui_core::components::{
    Accordion, AccordionItem, Button, Collapsible, Component, DropdownMenu, MenuEntry, TextField,
};

fn types(view: impl Component) -> BTreeSet<&'static str> {
    let spare = Trial::default().build(view);
    below(&spare.0, spare.0.root())
        .into_iter()
        .flat_map(|id| spare.0.attachment_types(id))
        .map(|name| name.rsplit("::").next().unwrap())
        .collect()
}

#[test]
fn the_attached_types_are_the_reviewed_ones() {
    // Holds an action id and declares it: TextChange.
    assert_eq!(
        types(TextField::new("").accessible_name("A").on_change(|_| {})),
        BTreeSet::from(["ElementAttributes", "TextChange"])
    );
    // No ids.
    assert_eq!(
        types(Collapsible::new("A").text_preview("long text", 2, "Less")),
        BTreeSet::from(["HoverUnderline"])
    );
    // OpenItems holds no id; it moves with the handlers.
    assert_eq!(
        types(
            Accordion::new()
                .item(AccordionItem::new("A"))
                .on_toggle(|_| {})
        ),
        BTreeSet::from([
            "AccordionRecipe",
            "ContentInsets",
            "ElementAttributes",
            "HoverUnderline",
            "OpenItems",
        ])
    );
    // AnchorSpec, Binding, Control, Level and Route hold ids and declare them.
    let menu = DropdownMenu::new(Button::new("A")).entries([
        MenuEntry::new("A").checkbox(true),
        MenuEntry::new("B").submenu([MenuEntry::new("C")]),
    ]);
    assert_eq!(
        types(menu),
        BTreeSet::from([
            "AnchorSpec",
            "Binding",
            "Control",
            "ElementAttributes",
            "Elevation",
            "Frameless",
            "Level",
            "OutOfFlow",
            "Route",
            "Surface",
            "ViewGeometry",
        ])
    );
}
